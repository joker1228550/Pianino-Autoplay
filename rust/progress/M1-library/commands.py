"""Reconcile the original 41 command IDs with the M1.40–M1.51 Windows runs."""
import json
from pathlib import Path
import runpy
import sys

root = Path(__file__).resolve().parent
source = json.loads((root / "../../baseline/commands.json").read_text(encoding="utf-8"))
proof = json.loads((root / "../M1-selection/checkpoint.json").read_text(encoding="utf-8"))
checks = {c["step"]: c["value"] for key in ["library_checks", "workspace_checks"]
          for c in proof[key]}
assert [x["id"] for x in source["items"]] == list(range(1, 42))
assert proof["library"]["before_removal_sha256"] == proof["library"]["after_undo_sha256"]
assert proof["library"]["before_removal_sha256"] == proof["library"]["after_rejection_sha256"]
assert proof["workspace"]["source_sha256"] == proof["workspace"]["exported_midi_sha256"]
queue_proof = json.loads((root / "../M1-queue/checkpoint.json").read_text(encoding="utf-8"))
queue = queue_proof["queue"]
checks.update({c["step"]: c["value"] for c in queue_proof["queue_checks"]})
assert queue["checks"] == len(queue_proof["queue_checks"]) and queue["clean_exits"] == 4
assert queue["resumed_frame"] > queue["paused_frame"] > 0 and queue["escape_frame"] > 0
assert queue["duration_ms_Resume"] > queue["duration_ms_normal"] > queue["duration_ms_Build"] > 7000
assert queue["natural_transition_ms"] > 0
meta_proof = json.loads((root / "../M1-metadata/checkpoint.json").read_text(encoding="utf-8"))
meta = meta_proof["metadata"]
checks.update({c["step"]: c["value"] for c in meta_proof["metadata_checks"]})
assert meta["checks"] == len(meta_proof["metadata_checks"]) and meta["clean_exits"] == 3
assert meta["before_removal_sha256"] == meta["after_undo_sha256"] != meta["removed_sha256"]
sets_proof = json.loads((root / "../M1-sets/checkpoint.json").read_text(encoding="utf-8"))
sets = sets_proof["sets"]
observed = sets_proof["sets_checks"]
assert sets["checks"] == len(observed) and sets["clean_exits"] == 3
assert sets["before_transfer_sha256"] == sets["after_undo_sha256"]
assert sets["source_sha256"] == meta["source_sha256"] == queue["source_sha256"]
# A closed panel or unsupported metric can also return -1. Only accept the
# no-focus sentinel in the context of a live, empty picker that starts editing.
empty_picker = [
    ("Sets cancel panel", 240, 1),
    ("Sets cancel selected songs", 248, 2),
    ("Sets cancel visible songs", 249, 3),
    ("Sets no collections", 242, 0),
    ("Sets empty panel no focus", 243, -1),
    ("Sets create input", 241, 1),
]
events = [(c["step"], c["metric"], c["value"]) for c in observed]
negative = [i for i, (_, metric, value) in enumerate(events) if 240 <= metric <= 249 and value < 0]
if len(negative) != 1 or events[negative[0] - 4:negative[0] + 2] != empty_picker:
    raise ValueError("Unexpected negative collection metric or missing live empty picker")
checks.update({step: value for step, _, value in events})
bundle_proof = json.loads((root / "../M1-bundle/checkpoint.json").read_text(encoding="utf-8"))
bundle = bundle_proof["bundle"]
archive_checks = bundle_proof["bundle_checks"]
assert [c["original"] for c in source["items"][34:38]] == ["c[9]", "c[10]", "c[11]", "c[12]"]
assert bundle["checks"] == len(archive_checks) and bundle["clean_exits"] == 5
assert bundle["source_sha256"] == queue["source_sha256"] and not bundle["native_picker"]
outputs = {bundle[k] for k in ("shown_sha256", "full_sha256", "report_sha256")}
assert len(outputs) == 3 and all(len(bytes.fromhex(h)) == 32 for h in outputs)
for event in archive_checks:
    label = event["step"]
    if not label.startswith("Bundle ") or label in checks:
        raise ValueError(("Unexpected or duplicate ZIP observation", label))
    checks[label] = event["value"]
order_proof = json.loads((root / "../M1-order/checkpoint.json").read_text(encoding="utf-8"))
order = order_proof["order"]
assert order["checks"] == len(order_proof["order_checks"]) and order["clean_exits"] == 3
assert order["source_sha256"] == queue["source_sha256"]
assert order["before_clear_sha256"] == order["restored_library_sha256"] == order["restored_set_sha256"]
assert len({order[k + "_sha256"] for k in ("original", "set_only", "before_clear", "cleared_library", "cleared_set")}) == 5
for event in order_proof["order_checks"]:
    label = event["step"]
    if not label.startswith("Order ") or label in checks:
        raise ValueError(("Unexpected or duplicate order observation", label))
    checks[label] = event["value"]


def rows(step, values, selected):
    return {**{f"Order {step} row {n}": value for n, value in enumerate(values, 1)},
            f"Order {step} selected ID": selected}


audit = order_proof["audit"]
assert audit["clean_exits"] == 1 and audit["checks"] == len(order_proof["audit_checks"])
assert audit["source_sha256"] == audit["final_source_sha256"] and len(set(audit["source_sha256"].values())) == 4
assert audit["index_sha256"] == audit["final_index_sha256"] == audit["complete"]["index_sha256"] == audit["missing"]["index_sha256"]
for event in order_proof["audit_checks"]:
    label = event["step"]
    if not label.startswith("Audit ") or label in checks:
        raise ValueError(("Unexpected or duplicate audit observation", label))
    checks[label] = event["value"]

studio_proof = json.loads((root / "../M1-studio-library/checkpoint.json").read_text(encoding="utf-8"))
studio = studio_proof["studio_save"]
studio_events = studio_proof["studio_save_checks"]
assert [source["items"][i - 1]["original"] for i in (3, 41)] == ["p[2]", "SaveToPlaylistButton_Click"]
assert studio["checks"] == len(studio_events) and studio["clean_exits"] == 3
assert studio["native_picker"] is False and studio["repeat_unchanged"] is True
for field, name in (("score", "03 Архив.autoplay"), ("midi", "01 Этюд.mid"), ("wrong", "02 Закат.mid")):
    assert studio[field + "_sha256"] == queue["source_sha256"][name]
snapshots = {studio[k + "_sha256"] for k in ("score", "midi", "wrong", "first_project", "second_project",
                                             "first_index", "before_move", "moved_index", "final_index")}
assert len(snapshots) == 9 and all(len(bytes.fromhex(h)) == 32 for h in snapshots)
studio_metrics = {}
for event in studio_events:
    label = event["step"]
    if not label.startswith("StudioSave ") or label in checks:
        raise ValueError(("Unexpected or duplicate studio observation", label))
    checks[label] = event["value"]
    studio_metrics[label] = event["metric"]


def studio_steps(*steps):
    required = {}
    for name, metric, value in steps:
        label = "StudioSave " + name
        if studio_metrics.get(label) != metric:
            raise ValueError(("Missing or incorrect studio metric", label, metric))
        required[label] = value
    return required


def studio_session(step, linked):
    return studio_steps(
        (f"{step} library", 190, 1), (f"{step} bound ID", 278, linked),
        (f"{step} fresh session", 280, 0), (f"{step} idle", 198, 0), (f"{step} no prompt", 277, 0))


def studio_saved(step, song, count, collection):
    return studio_steps(
        (f"{step} confirmation", 277, 1), (f"{step} no early save", 280, count - 1),
        (f"{step} prompt consumed", 277, 0), (f"{step} applied", 280, count),
        (f"{step} finished", 198, 0), (f"{step} no error", 197, 0),
        (f"{step} order controls", 261, 1), (f"{step} current set", 267, collection),
        (f"{step} selected ID", 263, song), (f"{step} bound ID", 278, song),
        (f"{step} one marked", 193, 1), (f"{step} catalog size", 191, song),
        (f"{step} visible rows", 192, song), (f"{step} project count", 279, song))


def studio_opened(step, song, notes, events):
    # -1 means a MIDI project without an archived sheet. It is meaningful only
    # after opening the selected row and checking both note counts.
    return studio_steps(
        (f"{step} selected", 263, song), (f"{step} opened", 190, 0),
        (f"{step} notes", 70, notes), (f"{step} archive events", 46, events),
        (f"{step} playback chart", 178, notes), (f"{step} no audition", 43, 0))


session_proof = json.loads((root / "../M1-session/checkpoint.json").read_text(encoding="utf-8"))
session = session_proof["session"]
session_events = session_proof["session_checks"]
assert [source["items"][i - 1]["original"] for i in (7, 18)] == ["restoreStudioDraftItem", "playlistRestoreSessionItem"]
assert session["clean_exits"] == 4 and session["checks"] == len(session_events)
assert session["native_picker"] is False
for field, name in (("first", "01 Этюд.mid"), ("second", "03 Архив.autoplay"), ("startup", "02 Закат.mid")):
    assert session[field + "_sha256"] == queue["source_sha256"][name]
assert session["index_sha256"] == session["final_index_sha256"]
assert session["pin_sha256"] == session["copy_sha256"]
assert session["after_stale_close_sha256"] == session["newer_sha256"]
digests = {session[k + "_sha256"] for k in ("first", "second", "startup", "index", "pin", "latest_version",
                                            "paused", "newer", "substitution")}
assert len(digests) == 9 and all(len(bytes.fromhex(h)) == 32 for h in digests)
cue = session["paused_frame"]
assert 13_230 <= cue <= 220_500
assert cue <= session["first_playing_frame"] <= session["continued_frame"] < 7 * 44_100
assert session["continued_frame"] >= cue + 4_410


def session_start(stage):
    return [(f"{stage} no automatic position", 0, 0), (f"{stage} no automatic link", 286, 0),
            (f"{stage} library", 190, 1), (f"{stage} binding", 278, 0)]


def displayed(stage, song=2, frame=cue):
    return [(f"{stage} pane", 281, 1), (f"{stage} displayed ID", 282, song),
            (f"{stage} displayed cue", 283, frame), (f"{stage} draft present", 284, 1),
            (f"{stage} no error", 285, 0)]


def restored(stage, song, notes, frame=0):
    return [(f"{stage} back in studio", 190, 0), (f"{stage} bound ID", 286, song),
            (f"{stage} notes", 70, notes), (f"{stage} chart", 178, notes),
            (f"{stage} no audition", 43, 0), (f"{stage} position", 0, frame)]


# Enforce the event order too. In particular, the old session must be
# restored without refreshing first, and Store must precede either restore.
# A = six notes, B = two notes with four archived events, startup = 30 notes.
draft_steps = [
    *session_start("Store"), ("isolated library", 191, 0), ("import both", 191, 2),
    ("import finished", 198, 0), ("selected first row", 263, 1), *restored("first song", 1, 6),
    ("switch library", 190, 1), ("switch binding", 278, 1), ("selected second row", 263, 2),
    *restored("second song", 2, 2), ("active archive", 46, 4),
    *session_start("Draft"), *displayed("Draft"), ("corrupt pin refused", 285, 1),
    ("corrupt pin retained source", 70, 30), ("corrupt pin no new link", 286, 0),
    *displayed("retry"), ("occupied target refused", 285, 1), ("occupied target retained source", 70, 30),
    *restored("guarded first", 1, 6),
]
position_steps = [
    *session_start("Continue"), *displayed("Continue"), ("substituted file refused", 285, 1),
    ("substituted file retained source", 70, 30), ("substituted file kept cue", 283, cue),
    ("substituted file kept binding", 286, 0), ("substituted file no audition", 43, 0),
    ("displayed song survives newer record", 282, 2), ("displayed cue survives newer record", 283, cue),
    *restored("Continue second", 2, 2, cue), ("Continue second archive", 46, 4), ("F4 reset position", 0, 0),
    *session_start("Reset"), *displayed("Reset"), *displayed("newer", 1, 0), *displayed("earlier"),
    *restored("Reset second", 2, 2, cue), ("Reset second archive", 46, 4),
    ("F4 before playback cleared cue", 0, 0),
]


def ordered_checks(prefix, observations, steps):
    for event, (step, metric, value) in zip(observations, steps, strict=True):
        expected = (prefix + step, metric, value)
        actual = (event["step"], event["metric"], event["value"])
        if actual != expected or actual[0] in checks:
            raise ValueError(("Unexpected or duplicate observation", actual, expected))
        checks[actual[0]] = actual[2]


ordered_checks("Session ", session_events, draft_steps + position_steps)

retry_proof = json.loads((root / "../M1-bundle/report/checkpoint.json").read_text(encoding="utf-8"))
retry = retry_proof["retry"]
retry_events = retry_proof["retry_checks"]
assert retry["clean_exits"] == 1 and retry["checks"] == len(retry_events)
assert retry["injected_info_failure"] is True
assert retry["initial_info"] == 2 and retry["untouched_files"] == 6
assert retry["archive_sha256"] == bundle["full_sha256"]
assert retry["repaired_sha256"] == retry["recovered_sha256"]
assert retry["preserved_conflict_sha256"] == "740c8f06b0198cff300f106443b7a20ca8f481936a5827e09b2521f63bcc968f"
# The first .info by digest belongs to 02 Закат.mid. Its complete contents
# are the v2 manifest with only that song and an empty Collections array.
assert retry["recovered_sha256"] == "1bfce7af4ae5fdb975e61e83d5fe6ab39eb763d2c6e635bcef6152269c3695af"
# Original CRLF report for Повтор.zip, with one failed file and two deferred sets.
assert retry["first_report_sha256"] == "867594d0387707cfbbb690d4f59e8f0adaa4050655e43615c5567fdfa6c80273"
retry_hashes = {retry[k + "_sha256"] for k in ("before", "after", "archive", "recovered", "first_report")}
assert len(retry_hashes) == 5 and all(len(bytes.fromhex(h)) == 32 for h in retry_hashes)
retry_steps = [
    ("fresh profile", 191, 0), ("panel", 250, 1), ("original plan", 251, 2),
    ("two planned sets", 257, 2), ("no failed files yet", 287, 0),
    ("music committed", 251, 4), ("music kept", 191, 3), ("no partial sets", 242, 0),
    ("two sets deferred", 257, 0), ("incomplete result", 287, 1),
    ("incomplete report", 251, 6), ("action available", 287, 1), ("first TXT saved", 259, 1),
    ("changed archive rejected", 251, 5), ("clear archive error", 260, 1),
    ("prior report retained", 258, 1), ("reopen after error", 251, 6), ("pending after error", 287, 1),
    ("index busy report", 251, 6), ("sets still pending", 287, 1), ("index busy no sets", 242, 0),
    ("replaced sidecar report", 251, 6), ("replaced sidecar still pending", 287, 1),
    ("replaced sidecar no new sets", 257, 0), ("replaced sidecar no published sets", 242, 0),
    ("missing sidecar repaired report", 251, 6), ("repaired sidecar index still pending", 287, 1),
    ("repaired sidecar no partial sets", 242, 0),
    ("final report", 251, 6), ("no remaining work", 287, 0), ("both sets in result", 257, 2),
    ("both sets in library", 242, 2), ("no duplicate songs", 191, 3), ("new report unsaved", 259, 0),
    ("completed report retained without ZIP", 251, 6), ("no redundant action", 287, 0),
    ("back to music", 250, 0), ("full collection", 244, 3), ("empty collection", 244, 0),
    ("back to studio", 190, 0), ("no playback", 43, 0),
]
ordered_checks("Retry ", retry_events, retry_steps)

folders = runpy.run_path(str(root / "folders/windows.py"))
folder_proof = json.loads((root / "folders/checkpoint.json").read_bytes())
folders["verify"](folder_proof)
folder_steps = folders["expected"]()
for name, steps in folder_steps.items():
    ordered_checks(name + " ", folder_proof[name.lower() + "_checks"], steps)


# Only report a route when the corresponding runtime checks are present.
paths = {
    1: ("Сценарий", "Enter на MIDI, кнопка на старой партии, Enter на TXT. Нет автозапуска.",
        {"Library six original notes": 6, "Library legacy attacks": 2,
         "Library independent text": 1, "Library no implicit playback": 0}),
    2: ("Сценарий", "Новое название найдено после перезапуска. Имя исходного файла сохранено.",
        {"Library rename committed": 0, "Library alias survived restart single match": 1}),
    3: ("Сценарий", "Команда «Найти файл…» отклонила другой MIDI и приняла точную копию по новому пути. "
        "После перезапуска открылись все шесть нот. Путь передал стенд. Ручной выбор файла не проверялся.",
        {**studio_steps(
            ("MIDI imported", 191, 2), ("scan complete", 198, 0), ("moved song selected", 263, 2),
            ("favorite before move", 195, 1), ("missing source refused", 197, 1),
            ("missing source retains studio", 278, 1), ("locate controls", 261, 1),
            ("previous error cleared", 197, 0), ("different valid MIDI refused", 197, 1),
            ("rejected lookup done", 198, 0), ("rejected lookup retains selection", 263, 2),
            ("rejected lookup retains binding", 278, 1), ("rejected lookup retains events", 46, 4),
            ("exact lookup done", 198, 0), ("relocated exact bytes", 197, 0),
            ("moved ID retained", 263, 2), ("locate did not switch studio", 278, 1),
            ("moved favorite", 195, 1), ("no new row", 191, 2), ("no new project", 279, 1),
            ("leave locate", 261, 0), ("leave catalog", 190, 0),
            ("restart two entries", 191, 2), ("restart one project", 279, 1)),
         **studio_session("Reopen", 0), **studio_opened("relocated MIDI", 2, 6, -1),
         **studio_session("after MIDI", 2)}),
    4: ("Сценарий", "После второго нажатия из трёх строк осталась одна. Источники на месте.",
        {"Library removal requires confirmation": 3, "Library removed exactly two": 1,
         "Meta must confirm removal": 3, "Meta removed tagged group only": 1}),
    5: ("Сценарий", "После перезапуска восстановлена группа и совпали все байты индекса.",
        {"Library undo after restart": 1, "Library both rows restored": 3,
         "Meta undo survived restart": 1, "Meta restored both entries": 3,
         "Meta restored reviews": 2, "Meta restored favorite": 1, "Meta both restored tags results": 2,
         "Sets library undo persisted": 1, "Sets library restored three songs": 3,
         "Sets concert recovered hidden members members": 3, "Sets exclusion undo survived restart": 1}),
    6: ("Сценарий", "Проверены очистка по фильтру, очистка всей библиотеки и всей подборки, отказ при потере фокуса и возврат исходного индекса.",
        {"Order first clear requests confirmation": 1, "Order two visible despite one mark": 2,
         "Order loss of focus cancels clear": 0, "Order selecting another row cancels clear": 0,
         "Order hidden track still in library": 1, "Order library undo after launch": 1,
         **rows("library undo", [2, 1, 3], 2), "Order all members even under search": 3,
         "Order clear membership only": 3, "Order empty set after clear": 0,
         "Order set undo after launch": 1, **rows("set undo", [1, 3, 2], 1),
         "Order clear all requires confirmation": 3, "Order all removed": 0,
         "Order clear all reversible": 1, **rows("undo all", [2, 1, 3], 2)}),
    7: ("Сценарий", "После перезапуска команда «Вернуть черновик» открыла защитную копию первой партии "
        "с прежним ID и шестью нотами, хотя в истории уже была вторая партия. Хеш копии совпал. "
        "Повреждённая версия и занятое имя отклонены.",
        {"History newer text brought back": 0, "History return to original six notes": 6,
         "Queue studio protected before playback": 1, "Queue Build no audition": 0,
         **{"Session " + step: value for step, _, value in draft_steps}}),
    8: ("Часть", "После запуска очередь сама переходит к следующему файлу. Воспроизведение локальное, без отправки клавиш.",
        {"Queue F2 plays": 2, "Queue F3 pauses": 3, "Queue remapped F6 plays": 2,
         "Queue short study playing": 2, "Queue natural advance to next MIDI": 2,
         "Queue following MIDI playing": 2}),
    9: ("Сценарий", "«Предыдущая» пропустила отсутствующий этюд и вернула проигрыватель к «Архиву».",
        {"Queue previous skips missing middle": 3, "Queue previous plays legacy": 2,
         "Queue previous selects legacy": 3}),
    10: ("Сценарий", "«Далее» пропускает отсутствующий файл. При недоступности всех трёх повтор останавливается с ошибкой.",
         {"Queue next skips missing middle": 2, "Queue next plays available MIDI": 2,
          "Queue next selects MIDI": 2, "Queue repeat all while offline": 2,
          "Queue all missing reports failure": 1, "Queue all missing stops in error": 6}),
    11: ("Сценарий", "Кнопка и F4 сбросили позицию. Проверены переназначение на F3 и остановка во время чтения.",
         {"Queue F4 stops": 4, "Queue F4 resets frame": 0, "Queue stop button stops": 4,
          "Queue stop button resets frame": 0, "Queue late read cannot restart after Stop": 4,
          "Queue remapped F3 stops": 4, "Queue remapped stop resets position": 0}),
    12: ("Сценарий", "Вторая строка стала первой в библиотеке. Подборка сохранила свой порядок. Проверены сортировка и перезапуск.",
         {**rows("library up", [2, 1, 3], 2), **rows("set up", [1, 2, 3], 2),
          **rows("first manual ID after launch", [2, 1, 3], 2),
          **rows("collection independent", [1, 3, 2], 2), "Order sorted movement refused": 1}),
    13: ("Сценарий", "В подборке вторая строка стала третьей, курсор остался на той же партии. Групповой сдвиг и сдвиг при фильтре отклонены.",
         {**rows("set down", [1, 3, 2], 2), **rows("library down", [1, 2, 3], 2),
          **rows("other set preserved", [1, 2, 3], 2), "Order selected moved to last": 2,
          "Order ambiguous group move rejected": 1, "Order filtered movement refused": 1}),
    14: ("Сценарий", "Вставка после текущей изменила порядок с 3, 2 на 3, 1, 2. Позиция сохранилась.",
         {"Queue play next stays in library": 0, "Queue insert after current row 1": 3,
          "Queue insert after current row 2": 1, "Queue insert after current row 3": 2,
          "Queue insert preserves current": 3, "Queue insert preserves frame": queue["paused_frame"]}),
    15: ("Сценарий", "Два добавления сохранили порядок. Повторное добавление второй записи не создало дубль.",
         {"Queue first append stays in library": 0, "Queue first append": 1,
          "Queue second append": 2, "Queue duplicate skipped": 2,
          "Queue append row 1": 3, "Queue append row 2": 2}),
    16: ("Сценарий", "После удаления средней записи и перезапуска в очереди остались две композиции, в библиотеке три.",
         {"Queue select for removal": 1, "Queue remove only selected length": 2,
          "Queue removal survives restart row 1": 3, "Queue removal survives restart row 2": 2,
          "Queue Remap library still complete": 3}),
    17: ("Сценарий", f"При смене темпа одной записи с 95 до 100 % время очереди сократилось с "
         f"{queue['duration_ms_Resume']} до {queue['duration_ms_normal']} мс. После перезапуска результат совпал.",
         {"Queue Resume view": 1, "Queue Resume duration scan done": 1,
          "Queue Resume durations available": 3, "Queue persisted speed": 95, "Queue faster legacy": 100,
          "Queue duration recalculated": 1, "Queue total after restart": queue["duration_ms_normal"],
          "Queue all missing clears stale availability": 0}),
    18: ("Сценарий", "После перезапуска команда «Продолжить» открыла выбранную партию №2 без автозапуска. "
         f"Позиция совпала до кадра ({cue} при 44,1 кГц). Студия отклонила подмену партии. "
         "Закрытие окна не затёрло более свежую запись сеанса. Кнопка «Обновить» показала новую запись. "
         "F2 возобновила воспроизведение. F4 сбросила позицию и до запуска, и во время воспроизведения.",
         {"Queue Resume opens without playback": 0, "Queue persisted current": 3,
          "Queue persisted exact source frame": queue["paused_frame"], "Queue explicit resume": 2,
          "Queue Escape saved same track": 3, "Queue Escape saved exact frame": queue["escape_frame"],
          **{"Session " + step: value for step, _, value in position_steps}}),
    19: ("Сценарий", "Четыре разных файла дали две пары. При одном недоступном файле остались три прочитанных, одна пара и одно предупреждение.",
         {"Audit before scan one search result": 1, "Audit four distinct byte hashes accepted": 4,
          "Audit complete entire library": 4, "Audit complete successfully checked": 4,
          "Audit complete groups": 2, "Audit complete members": 4, "Audit complete unavailable": 0,
          "Audit missing successfully checked": 3, "Audit missing groups": 1, "Audit missing members": 2,
          "Audit missing unavailable": 1, "Audit search preserved": 1, "Audit selection preserved": 2,
          "Audit no audition": 0}),
    20: ("Сценарий", "Отметка сохранилась после повторного открытия, фильтр оставил одну строку.",
         {"Library favorites filter": 1, "Library favorite persisted": 1}),
    21: ("Сценарий", "Теги добавлены, удалены и заменены у группы. Проверены очистка, поиск без учёта регистра и отказ при превышении лимитов.",
         {"Meta group add applied": 0, "Meta additive tags retain individual tag": 3,
          "Meta unselected song has no tags": 0, "Meta second selected song has both tags": 2,
          "Meta case insensitive Cyrillic tag results": 2, "Meta removed from both results": 0,
          "Meta blank replacement clears tags": 0, "Meta old tag gone results": 0,
          "Meta tag persisted results": 2, "Meta reject oversized tags length 33": 1,
          "Meta reject oversized tags length 41": 1}),
    22: ("Сценарий", "Проверена смена отметки для одной песни и группы. После перезапуска фильтр «На проверку» оставил одну песню.",
         {"Meta reviewed two": 2, "Meta both unreviewed again": 0, "Meta one reviewed": 1,
          "Meta both reviewed after mixed action": 2, "Meta review survived restart": 2,
          "Meta one song still pending": 1}),
    23: ("Сценарий", "Открыты «Сведения» для двух несоседних строк. Esc отменил ввод, повторное нажатие вернуло список.",
         {"Meta cancel details": 1, "Meta cancel whole selection captured": 2,
          "Meta Escape cancels just input": 0, "Meta Escape keeps details": 1,
          "Meta second Escape leaves details": 0, "Meta back button leaves details": 0}),
    24: ("Сценарий", "Две песни перенесены из «Репетиции» в «Сцену». После перезапуска отмена вернула их в исходную подборку.",
         {"Sets transfer selected songs": 2, "Sets transfer target members": 0,
          "Sets target received both": 2, "Sets transfer source empty members": 0,
          "Sets unrelated concert unchanged members": 3, "Sets transfer undo persisted": 1,
          "Sets persisted transfer members": 2, "Sets transfer undo consumed": 0,
          "Sets undo emptied destination members": 0, "Sets undo restored rehearsal members": 2}),
    25: ("Сценарий", "Первая и третья строки получили названия «Сюита 01» и «Сюита 02». Оба найдены после перезапуска.",
         {"Meta empty group name rejected": 1, "Meta numbered group whole selection captured": 2,
          "Meta numbered group applied": 0, "Meta first numbered title results": 1,
          "Meta second numbered title results": 1, "Meta first name matches first input": 0,
          "Meta second name matches third input": 2, "Meta restored title and tag results": 1}),
    26: ("Сценарий", "Группа сохраняется при сортировке. Скрытые записи исключены.",
         {"Library select all visible songs": 3, "Library second select all clears group": 0,
          "Library group survives return to insertion order": 3,
          "Library recheck visible only for архив": 0, "Library recheck visible only for янтарный": 1,
          "Meta tag for removal results": 2, "Meta select shown group": 2}),
    27: ("Сценарий", "Проверен сброс поиска с фильтрами «Избранное» и «На проверку», а также с открытой подборкой. В обоих случаях вернулись три строки.",
         {"Library inactive reset retains selected group": 3, "Library Esc retains favorites": 1,
          "Library one click clears both filters for янтарный": 3,
          "Library one click clears both filters for архив": 3, "Library one selection after clearing архив": 1,
          "Meta starred subset of tag": 1, "Meta review filter active": 1, "Meta reviewed favorite hidden": 0,
          "Meta all three filters pending filter cleared": 0, "Meta all three filters all rows visible": 3,
          "Meta all three filters one visible selection": 1, "Sets concert filter active": 1,
          "Sets search intersects collection": 0, "Sets reset empty intersection collection cleared": 0,
          "Sets reset empty intersection full list": 3, "Sets reset empty intersection one selected": 1}),
    28: ("Сценарий", "После отмены ввода сохранилось выделение двух песен. Новая пустая подборка создана без них.",
         {"Sets cancel panel": 1, "Sets no collections": 0, "Sets canceled name not stored": 0,
          "Sets cancellation retains both marks": 2, "Sets create selected songs": 2,
          "Sets new empty applied": 0, "Sets created one": 1, "Sets new empty members": 0}),
    29: ("Сценарий", "Поиск оставил «Закат». Открытая после сохранения подборка содержала одну песню.",
         {"Sets single search result": 1, "Sets save search visible songs": 1,
          "Sets save visible applied": 0, "Sets save visible members": 1,
          "Sets two collections": 2, "Sets concert result size": 1}),
    30: ("Сценарий", "«Черновик» переименован в «Репетицию». При создании новой подборки то же имя в другом регистре отклонено.",
         {"Sets rename naming": 1, "Sets rename applied": 0, "Sets rename focused": 0,
          "Sets duplicate rejected ignoring case": 1, "Sets duplicate stays editable": 1,
          "Sets duplicate not added": 1}),
    31: ("Сценарий", "«Концерт» удалён после подтверждения. Две другие подборки и все три песни остались.",
         {"Sets delete concert members": 3, "Sets deletion needs confirmation": 3,
          "Sets deleted one collection": 2, "Sets first collection preserved members": 2,
          "Sets last collection preserved members": 0, "Sets collection deletion kept all songs": 3}),
    32: ("Сценарий", "Из трёх показанных песен в «Репетицию» добавлены две отмеченные.",
         {"Sets add group visible songs": 3, "Sets add group selected songs": 2,
          "Sets add only two selected": 2, "Sets rehearsal result size": 2}),
    33: ("Сценарий", "В «Концерт» добавлены обе показанные избранные песни при одной отмеченной строке.",
         {"Sets add favorites visible songs": 2, "Sets add favorites selected songs": 1,
          "Sets concert before add members": 1, "Sets add all shown despite one mark": 3,
          "Sets concert clears favorites result size": 3}),
    34: ("Сценарий", "Из «Репетиции» исключены две песни. После перезапуска отдельно отменены удаление из библиотеки и исключение. Байты индекса совпали.",
         {"Sets exclude selected songs": 2, "Sets exclude both from rehearsal": 0,
          "Sets exclusion preserved all songs": 3, "Sets exclusion did not delete songs": 0,
          "Sets exclusion undo survives library removal": 1, "Sets library undo consumed": 0,
          "Sets rehearsal still empty members": 0, "Sets exclusion undo consumed": 0,
          "Sets rehearsal restored both members": 2}),
    35: ("Сценарий", "В ZIP вошли обе видимые песни и одна подборка при одной отмеченной строке. Отмена не создала файл. Повторная запись по занятому пути отклонена.",
         {"Bundle visible pair": 2, "Bundle only one marked": 1, "Bundle shown preview": 2,
          "Bundle both visible songs": 2, "Bundle projected membership": 1,
          "Bundle cancel returns to choices": 0, "Bundle second preview": 2,
          "Bundle Enter publishes shown": 4, "Bundle occupied export refused": 5,
          "Bundle occupied export message": 1}),
    36: ("Сценарий", "При включённом фильтре полная копия сохранила все три песни и обе подборки, включая пустую. При восстановлении вернулись теги, избранное и отметка проверки.",
         {"Bundle source tags": 2, "Bundle source reviewed": 1, "Bundle two favorites": 2,
          "Bundle full preview": 2, "Bundle full ignores filter": 3, "Bundle full includes empty set": 2,
          "Bundle full export committed": 4, "Bundle Import both tags retained": 2,
          "Bundle Import favorite flags": 2, "Bundle Import checked flag": 1,
          "Bundle Import concert restored": 3, "Bundle Import empty collection restored": 0}),
    37: ("Сценарий", "Импорт добавил три песни и две подборки. Повтор сохранил местное название без дублей. Изменённый после проверки и повреждённый ZIP отклонены до записи.",
         {"Bundle recipient initially empty": 0, "Bundle Import preview": 2, "Bundle Import additions": 3,
          "Bundle Import existing": 0, "Bundle Import new collections": 2, "Bundle Import committed": 4,
          "Bundle restored library persists": 3, "Bundle manual title saved": 0,
          "Bundle Repeat additions": 0, "Bundle Repeat existing": 3, "Bundle Repeat conflicts": 1,
          "Bundle Repeat new collections": 0, "Bundle Repeat committed": 4,
          "Bundle Repeat no duplicate songs": 3, "Bundle manual title retained": 1,
          "Bundle intact temporary archive preview": 2, "Bundle Changed rejected": 5,
          "Bundle Changed no partial import": 0, "Bundle Damaged rejected": 5,
          "Bundle Damaged no partial import": 0}),
    38: ("Сценарий", "После отказа из-за подмены ZIP прежний отчёт о трёх песнях снова открылся. "
         "При заблокированном индексе команда «Повторить» восстановила сведения о партии «02 Закат». "
         "При подмене сведений файл остался без изменений. После освобождения имени обе подборки добавились без дублей песен. "
         "Итоговый отчёт без ошибок открылся и после удаления ZIP. Первый TXT остался без изменений.",
         {"Bundle Import no old report": 0, "Bundle Import no report before confirmation": 0,
          "Bundle Import report available": 1, "Bundle last report open": 6,
          "Bundle report has all songs": 3, "Bundle report saved explicitly": 1,
          "Bundle Changed no report": 0, "Bundle Damaged no report": 0,
          **{"Retry " + step: value for step, _, value in retry_steps}}),
    39: ("Сценарий", "Через «Файлы…» выбраны две партии из трёх. После отмены фокус вернулся к кнопке. "
         "При ошибке отклонена вся группа.",
         {"Library import error shown in Russian without technical English": 1,
          "Library invalid batch reports error": 1, "Library valid prefix not searchable": 0,
          **{"Choice " + step: value for step, _, value in folder_steps["Choice"]}}),
    40: ("Сценарий", "Через «Папка…» добавлена третья партия без дублей. При передаче папки и отдельного MIDI "
         "приняты четыре уникальные записи. После [отмены проверки](folders/README.md) и перезапуска "
         "сохранились все четыре записи и ручное название.",
         {"Library three distinct inputs": 3, "Library no duplicate rows": 3,
          **{"Intake " + step: value for step, _, value in folder_steps["Intake"]}}),
    41: ("Сценарий", "В пустой подборке сохранён проект с двумя нотами и четырьмя событиями MIDI. "
         "Повтор не изменил файлы. Второй проект открылся без исходного MIDI с прежним ID и отметкой «Избранное».",
         {**studio_steps(
             ("source notes", 70, 2), ("source events", 46, 4), ("private library empty", 191, 0),
             ("picker", 240, 1), ("create empty set", 241, 1), ("name accepted", 241, 0),
             ("set starts empty", 244, 0), ("set active", 267, 1), ("order open", 261, 1),
             ("leave order", 261, 0), ("all songs", 267, 0),
             ("persisted set", 244, 1), ("persisted set open", 267, 1),
             ("set contains only project", 192, 1), ("original first pitch", 71, 60),
             ("different row highlighted", 263, 1), ("converted favorite retained", 195, 1),
             ("leave conversion", 261, 0), ("leave converted catalog", 190, 0), ("both projects on disk", 279, 2),
             ("two stable IDs", 191, 2), ("persisted favorite", 195, 1)),
          **studio_session("Store", 0), **studio_session("after score", 1), **studio_session("Standalone", 0),
          **studio_saved("first", 1, 1, 1), **studio_saved("repeat", 1, 2, 1),
          **studio_opened("saved score", 1, 2, 4), **studio_saved("convert", 2, 1, 0),
          **studio_opened("self-contained MIDI project", 2, 6, -1)}),
}
scenarios = sum(status == "Сценарий" for status, _, _ in paths.values())
partial = sum(status == "Часть" for status, _, _ in paths.values())
lines = [
    "# M1.51 · Сверка действий «Моей музыки»",
    "",
    "[Исходные ID](../../baseline/commands.json) · [Библиотека и история](../M1-selection/checkpoint.json) · "
    "[Очередь](../M1-queue/checkpoint.json) · [Сведения](../M1-metadata/checkpoint.json) · "
    "[Подборки](../M1-sets/checkpoint.json) · [ZIP](../M1-bundle/checkpoint.json) · "
    "[Порядок и совпадения](../M1-order/checkpoint.json) · "
    "[Сохранение и поиск файла](../M1-studio-library/checkpoint.json) · "
    "[Возврат к работе](../M1-session/checkpoint.json) · [Повтор из отчёта](../M1-bundle/report/checkpoint.json) · "
    "[Выбор файлов и папки](folders/checkpoint.json) · [Масштабирование](scale/README.md)",
    "",
    f"Всего 41 команда. «Сценарий» — {scenarios}, «Часть» — {partial}, «Открыто» — {41 - scenarios - partial}.",
    "",
    "В окне проверен ZIP версии 2 с MIDI и .autoplay. Пути переданы стендом. "
    "[Отдельный прогон на 128 партиях](../M1-bundle/corpus/README.md) выполнен без окна. "
    "[Проверка с сервисом 3.18.7](../M1-bundle/interop/README.md) охватывает две партии, обложку и оригинал MIDI.",
    "",
    "Для команд 7 и 18 проверены четыре запуска студии с тестовым выводом звука. "
    "Смену записи сеанса воспроизвели заменой файла между показом и подтверждением. "
    "Путь для восстановления передан стендом. Одновременная работа двух окон и ручной выбор в Проводнике не проверялись.",
    "",
    "Для команды 38 стенд вызвал сбой записи одного файла `.info` и передал пути ZIP и TXT. "
    "Выборочный повтор проверен в одном запуске студии. Диалоги выбора ZIP и сохранения TXT здесь не проверялись.",
    "",
    "Для команд 39 и 40 стенд программно подтвердил и отменил выбор в системных диалогах Windows "
    "для файлов и папки. В отдельном запуске окно получило папку и MIDI через `WM_DROPFILES`. "
    "После чтения первого из трёх файлов новой группы стенд отправил Esc. Индекс не изменился. "
    "Ручной выбор и перетаскивание мышью из Проводника не проверялись.",
    "",
    "Статус относится только к описанному действию. Физический звук, ввод с реальной клавиатуры и полное совпадение "
    "меню и назначений требуют отдельных проверок. Для сверки запустите "
    "`python3 -B progress/M1-library/commands.py` из каталога rust.",
    "",
    "| ID | Действие | Проверка | Наблюдение |",
    "|---:|---|---|---|",
]
for item in source["items"]:
    i = item["id"]
    status, summary, required = paths[i]
    for step, expected in required.items():
        if checks.get(step) != expected:
            raise ValueError((i, step, checks.get(step), expected))
    lines.append(f"| {i} | {item['action_ru']} | {status} | {summary} |")
out = root / "commands.md"
result = "\n".join(lines) + "\n"
if sys.argv[1:] == ["--write"]:
    out.write_text(result, encoding="utf-8")
elif out.read_text(encoding="utf-8") != result:
    raise ValueError("Command coverage table differs")
print("Verified 41 command IDs and", sum(len(a[2]) for a in paths.values()), "runtime observations")
