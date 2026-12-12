"""Reconcile the original 41 command IDs with the actual M1.40 and M1.41 Windows runs."""
import json
from pathlib import Path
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
# Only report a route when the corresponding runtime checks are present.
paths = {
    1: ("Сценарий", "Enter на MIDI, кнопка на старой партии, Enter на TXT. Нет автозапуска.",
        {"Library six original notes": 6, "Library legacy attacks": 2,
         "Library independent text": 1, "Library no implicit playback": 0}),
    2: ("Сценарий", "Новое название найдено после перезапуска. Имя исходного файла сохранено.",
        {"Library rename committed": 0, "Library alias survived restart single match": 1}),
    3: ("Часть", "Повторное добавление позволяет обновить путь. Отдельный поиск пропавшего файла не проверен.",
        {"Library Missing refuses stale open": 1, "Library Changed refuses stale open": 1}),
    4: ("Сценарий", "После второго нажатия из трёх строк осталась одна. Источники на месте.",
        {"Library removal requires confirmation": 3, "Library removed exactly two": 1}),
    5: ("Сценарий", "После перезапуска восстановлена группа и совпали все байты индекса.",
        {"Library undo after restart": 1, "Library both rows restored": 3}),
    7: ("Часть", "Из истории открыта копия. Перед запуском очереди студия создала защитную версию. Полный сеанс не восстанавливался.",
        {"History newer text brought back": 0, "History return to original six notes": 6,
         "Queue studio protected before playback": 1, "Queue Build no audition": 0}),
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
    18: ("Часть", f"Очередь открылась на той же песне у отсчёта {queue['paused_frame']}. "
         "Продолжение вручную. Весь сеанс студии не проверялся.",
         {"Queue Resume opens without playback": 0, "Queue persisted current": 3,
          "Queue persisted exact source frame": queue["paused_frame"], "Queue explicit resume": 2,
          "Queue Escape saved same track": 3, "Queue Escape saved exact frame": queue["escape_frame"]}),
    20: ("Сценарий", "Отметка сохранилась после повторного открытия, фильтр оставил одну строку.",
         {"Library favorites filter": 1, "Library favorite persisted": 1}),
    26: ("Сценарий", "Группа сохраняется при сортировке. Скрытые записи исключены.",
         {"Library select all visible songs": 3, "Library second select all clears group": 0,
          "Library group survives return to insertion order": 3,
          "Library recheck visible only for архив": 0, "Library recheck visible only for янтарный": 1}),
    27: ("Сценарий", "Общий сброс очищает оба фильтра даже при отсутствии результатов.",
         {"Library inactive reset retains selected group": 3, "Library Esc retains favorites": 1,
          "Library one click clears both filters for янтарный": 3,
          "Library one click clears both filters for архив": 3, "Library one selection after clearing архив": 1}),
    39: ("Часть", "При ошибке отклонена вся группа. Ручной выбор файлов в Проводнике не проверен.",
         {"Library import error shown in Russian without technical English": 1,
          "Library invalid batch reports error": 1, "Library valid prefix not searchable": 0}),
    40: ("Часть", "Из папки приняты три уникальные записи. Путь передан стендом.",
         {"Library three distinct inputs": 3, "Library no duplicate rows": 3}),
}
limits = {
    6: "Групповое удаление проверено для части списка. Отдельная очистка не проверена.",
    12: "Перестановка строк библиотеки вручную не проверена.",
    13: "Сортировка списка не проверяет перемещение одной строки.",
    19: "Отсеивание точных копий при импорте не проверяет совпадение клавиатурных партий.",
    24: "Добавление в очередь не проверяет перенос в подборку.",
    41: "Сохранение текущей партии из студии в библиотеку не проверено.",
}
scenarios = sum(status == "Сценарий" for status, _, _ in paths.values())
partial = sum(status == "Часть" for status, _, _ in paths.values())
lines = [
    "# M1.41 · Сверка действий «Моей музыки»",
    "",
    "[Исходные ID](../../baseline/commands.json) · [Библиотека и история](../M1-selection/checkpoint.json) · "
    "[Очередь](../M1-queue/checkpoint.json) · [Масштабирование](scale/README.md)",
    "",
    f"Всего 41 команда. «Сценарий» — {scenarios}, «Часть» — {partial}, «Открыто» — {41 - scenarios - partial}.",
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
    status, summary, required = paths.get(i, ("Открыто", limits.get(i, "—"), {}))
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
