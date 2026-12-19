"""Render K documentation from the final readback; default prints a diff.

--apply writes five documents only after all inputs and preservation checks.
This renderer does not generate evidence, run tests, alter statuses or publish.
"""
import argparse
import difflib
import json
from pathlib import Path
import re


BASE = "https://github.com/joker1228550/Pianino-Autoplay"
DOCUMENT = "Studio-3187-20261219-K.md"
REPORT = "Studio-3187-20261219-K-READBACK.json"
PREVIOUS_REPORT = "Studio-3187-20261219-J-READBACK.json"
NEXT = "studio-3187-20261219-k/next-gap-review.md"
TARGETS = {"T02", "T04", "T05", "T07", "T14", "T21", "T23", "T32", "T33"}
PATHS = ("PIANINO_GOAL_RU.md", "RUST_PROGRESS_RU.md", "rust/README.md",
         "rust/progress/ACCEPTANCE_RU.md", "rust/progress/" + DOCUMENT)
PROFILE_LABELS = (("linux_debug", "Linux Debug"), ("linux_release", "Linux Release"),
                  ("windows_debug", "Windows Debug"), ("windows_release", "Windows Release"))


def positive(value):
    return type(value) is int and value > 0


def valid_hash(value, length):
    return isinstance(value, str) and re.fullmatch(f"[0-9a-f]{{{length}}}", value)


def validate(r, previous):
    assert r["schema"] == "pianino.studio3187.block-k-readback.v1" and r["passed"] is True
    assert previous["schema"] == "pianino.studio3187.block-j-readback.v1" and previous["passed"] is True
    assert all(valid_hash(r[key], 40) for key in ("application_source", "setup_source", "rust_ci_source"))
    assert r["application_source"] == r["rust_ci_source"], "Rust CI must cover the exact K application"
    runs = r["workflow_runs"]
    for kind in ("native_portable", "rust_workspace", "focused", "setup"):
        run = runs[kind]
        expected = r["setup_source"] if kind == "setup" else r["application_source"]
        assert run["source_commit"] == expected, "final workflow source differs: " + kind
        assert run["conclusion"] == "success" and positive(run["attempt"])
        assert positive(run["run_id"]) and run["url"] == f"{BASE}/actions/runs/{run['run_id']}"
        assert run["jobs"] and all(job["status"] == "completed" and job["conclusion"] == "success"
                                   for job in run["jobs"]), "workflow jobs are not successful: " + kind
        assert all(job["run_id"] == run["run_id"] and job["head_sha"] == expected
                   and job["run_attempt"] == run["attempt"] for job in run["jobs"]), "workflow job identity differs"
    assert len({runs[kind]["run_id"] for kind in ("native_portable", "rust_workspace", "focused", "setup")}) == 4
    profiles = r["rust_workspace_profiles"]
    assert set(profiles) == {key for key, _ in PROFILE_LABELS}
    for profile in profiles.values():
        assert all(type(profile[key]) is int and profile[key] >= 0
                   for key in ("groups", "passed", "failed", "ignored", "measured", "filtered_out"))
        assert profile["groups"] > 0 and profile["passed"] > 0
        assert profile["failed"] == profile["measured"] == profile["filtered_out"] == 0
    assert r["focused_test_summaries_added_to_workspace_totals"] is False
    native, bridge, visual = r["native_transfer"], r["draft_bridge_v2"], r["visual_review"]
    assert native["schema"] == "pianino.draft-transfer.native.v1"
    assert native["native_passed"] is True and native["commit"] == r["application_source"]
    assert all(positive(native[key]) for key in ("observations", "commands", "clean_exits", "archives", "screenshots", "retained_files"))
    assert all(valid_hash(native[key], 64) for key in ("exe_sha256", "worker_sha256", "bank_sha256", "receipt_sha256"))
    assert all(native[key] is False for key in ("physical_input", "physical_sound", "physical_game", "production_acceptance"))
    assert bridge["passed"] is True and bridge["source_commit"] == r["application_source"] and bridge["native_gui"] is False
    assert positive(bridge["calls"]) and positive(bridge["retained_files"])
    assert visual["passed"] is True
    assert type(visual["root_reviewed"]) is int and type(visual["independently_reviewed"]) is int
    assert visual["root_reviewed"] == visual["independently_reviewed"] == native["screenshots"] == 6, "both reviews of all K frames are required"
    portable = r["portable"]
    assert positive(portable["bytes"]) and valid_hash(portable["sha256"], 64)
    assert portable["checked_internal_sha256"] == 7 and portable["rebuilt_identical_members"] == 8
    stock = r["stock_transfer"]
    assert stock["passed"] is True and stock["source_commit"] == r["application_source"]
    assert stock["portable_sha256"] == portable["sha256"]
    assert all(positive(stock[key]) for key in ("commands", "observations", "keyboard_events", "clean_exits"))
    assert stock["checked_zip"] == stock["checked_folder"] == stock["checked_rust_folder"] == 128
    assert stock["state_and_transcript_readback"] is True and stock["ci_helper_exact_byte_assertions"] is True
    assert stock["temporary_stock_and_history_bytes_retained"] is False and stock["local_original_score_rehash"] is False
    assert stock["physical_input"] is False and stock["physical_playback_verified"] is False and stock["release_accepted"] is False
    pins, setup, kit = r["setup_application_pins"], r["setup"], r["setup_ordinary_kit"]
    assert set(pins) == {"A", "B"}
    assert pins["A"] == previous["setup_application_pins"]["B"], "setup A must retain the verified J pin"
    assert pins["B"] == dict(commit=r["application_source"], portable_sha256=portable["sha256"],
                             run_id=runs["native_portable"]["run_id"], run_attempt=runs["native_portable"]["attempt"],
                             sequence=pins["A"]["sequence"] + 1), "setup B differs from the verified K Portable"
    assert setup["passed"] is True and setup["setup_commit"] == r["setup_source"]
    assert setup["application_commits"] == {slot: pins[slot]["commit"] for slot in "AB"}
    assert positive(setup["profile_files"]) and positive(setup["profile_snapshots"])
    assert all(setup[key] is True for key in ("explicit_confirmation", "playback_setting_preserved", "legacy_timing_setting_preserved"))
    assert len(kit["files"]) == 4 and {row["file"] for row in kit["files"]} == {
        "Pianino_Studio_Setup.exe", "README_RU.md", "build.json", "SHA256SUMS.txt"}
    assert kit["checked_internal_sha256"] == len(kit["files"]) - 1 and kit["ordinary_helper_identical"] is True
    assert kit["metadata"]["setup_commit"] == r["setup_source"]
    assert all(kit["metadata"][key] is False for key in ("channel_configured", "publisher_signature_verified",
        "public_release", "payload_included", "runtime_trust_override"))
    for key, expected in dict(engineering_estimate_percent=93, formal_main_rows=43,
                              formal_active_routes=42, formally_accepted_rows=0).items():
        assert type(r["scope"][key]) is int and r["scope"][key] == expected
    assert all(r["scope"][key] is False for key in ("ordinary_channel_configured", "release_accepted"))
    for key in ("new_gui_path_exercised", "new_manual_screenshot_review"):
        if key in r["scope"]:
            assert r["scope"][key] is True, "K must describe its new, reviewed native GUI"
    assert r["next_block_review"] == NEXT


def number(value):
    return f"{value:,}".replace(",", " ")


def commit(value):
    return f"[`{value[:7]}`]({BASE}/commit/{value})"


def workflow(value, label):
    return f"[{label} {value['run_id']}]({value['url']})"


def scope(r, prefix):
    values = r["scope"]
    return (f"Инженерная оценка — **около {values['engineering_estimate_percent']}%**; "
            f"**{values['formal_main_rows']} основные строки / {values['formal_active_routes']} действующих маршрута / "
            f"{values['formally_accepted_rows']} полностью принятых**. Статусы сохранены. Следующий "
            f"[блок L]({prefix}{NEXT}) — просмотр прежнего индекса истории и перенос одной явно выбранной версии. "
            "Физические Windows 10/11, звук, игровой ввод, полный пользовательский набор и производственный выпуск остаются открытыми.")


def overview(r, prefix, kind):
    runs, native = r["workflow_runs"], r["native_transfer"]
    lead = f"Подтверждён ограниченный программный [блок K: старые черновики в нативном мастере]({prefix}{DOCUMENT})."
    evidence = f"[Итоговый readback K]({prefix}{REPORT}) связывает точные исходники, успешные Actions, Portable, setup и два просмотра новых кадров."
    if kind == "readme":
        body = """На главном экране откройте **«Перенос данных» → «Профиль 3.x» → «Черновики прежней версии»**.

1. Выберите папку прежнего черновика и папку для нового архива.
2. Проверьте отдельные результаты основной и резервной копий. Подтвердите создание архива; причина недоступности проекта остаётся видимой.
3. Выберите нужный доступный проект и откройте его в новой рабочей копии вне источника и архива. Дальнейшее сохранение изменяет эту рабочую копию.

Сырой текст остаётся черновиком, корректная партия и отдельный MIDI сохраняют своё назначение. Открытие выполняется по явному выбору; воспроизведение начинается отдельной командой."""
        verified = f"Проверенный исходник — {commit(r['application_source'])}. {evidence} Обычный канал установщика остаётся **UNCONFIGURED**."
    elif kind == "progress":
        totals, portable, setup = r["rust_workspace_profiles"], r["portable"], r["setup"]
        body = (f"Приложение и Portable — {commit(r['application_source'])}. "
                f"{workflow(runs['native_portable'], 'Native/Portable')}, {workflow(runs['rust_workspace'], 'Rust CI')} "
                f"и {workflow(runs['focused'], 'focused K')} — **SUCCESS** на этом исходнике. "
                f"Полные Debug/Release: Linux **{number(totals['linux_debug']['passed'])}/{number(totals['linux_release']['passed'])} passed**, "
                f"Windows **{number(totals['windows_debug']['passed'])}/{number(totals['windows_release']['passed'])} passed**. "
                "Локальные и focused-повторы к workspace totals не прибавлены.\n\n"
                f"Новый маршрут: **наблюдения — {native['observations']}; команды UIA — {native['commands']}; "
                f"штатные завершения — {native['clean_exits']}; архивы — {native['archives']}**. "
                f"Все **{native['screenshots']} PNG** просмотрены основным и независимым проверяющими. "
                "Перенос проходит от раздельного предложения primary/backup до явного открытия рабочей копии; "
                "отмена, устаревший источник, подмена архива и Save/restart проверены.")
        verified = (f"Portable: **{number(portable['bytes'])} байт**, SHA-256 **`{portable['sha256']}`**, "
                    f"**{portable['checked_internal_sha256']} внутренних SHA-256 / {portable['rebuilt_identical_members']} совпавших членов**. "
                    f"Setup {commit(r['setup_source'])}, {workflow(runs['setup'], 'run')} — **SUCCESS**: "
                    f"J → K → J сохранил **{setup['profile_files']} файлов в {setup['profile_snapshots']} снимках** синтетического профиля. "
                    f"Канал **UNCONFIGURED**. {evidence}")
    elif kind == "acceptance":
        body = (f"Нативный перенос текущих primary/backup проверен на {commit(r['application_source'])}: "
                f"**наблюдения — {native['observations']}; команды UIA — {native['commands']}; просмотренные PNG — {native['screenshots']}**. "
                "Добавлены доказательства T02/T04/T05/T07/T14/T21/T23/T32/T33; имена и статусы всех основных строк сохранены.")
        verified = evidence + " Успех программного маршрута не закрывает аппаратные и пользовательские ворота приёмки."
    else:
        assert kind == "goal"
        body = ("В существующем окне «Перенос данных» пользователь выбирает прежнюю папку, видит состояние основной и резервной копий, "
                "подтверждает отдельный архив и явно открывает нужный проект в новой рабочей копии. "
                "Сохранение не меняет исходный черновик и архив; сырой текст не применяется автоматически.")
        verified = (f"Приложение {commit(r['application_source'])}, Rust CI, native/Portable, focused K и setup прошли проверку. "
                    f"Новые кадры просмотрены обоими проверяющими. {evidence} Обычный канал установщика — **UNCONFIGURED**.")
    return "\n\n".join((lead, body, verified, scope(r, prefix))) + "\n"


def before_j(text, replacement):
    marker = "Подтверждён ограниченный программный [блок J:"
    assert text.count(marker) == 1 and "[блок K: старые черновики" not in text, "document already updated or J anchor differs"
    start = text.index(marker)
    changed = text[:start] + replacement.rstrip() + "\n\n### Подтверждённый предшественник · блок J\n\n" + text[start:]
    assert changed.endswith(text[start:]), "historical J body changed"
    return changed


def main_rows(text):
    rows = {}
    for line in text.splitlines():
        match = re.match(r"^\| (T\d{2}) \| ([^|]+) \| ([^|]+) \|", line)
        if match:
            key, name, status = match.groups()
            assert key not in rows, "duplicate acceptance row"
            rows[key] = (name, status, line)
    assert set(rows) == {f"T{i:02}" for i in range(1, 44)}, "43 main acceptance rows required"
    return rows


def acceptance(text, r):
    old = main_rows(text)
    native, setup, pins = r["native_transfer"], r["setup"], r["setup_application_pins"]
    label = f"[K · проверенный нативный перенос]({DOCUMENT})"
    additions = {
        "T02": "В существующем мастере доступны раздельные результаты primary/backup, подтверждение отдельного архива и явный выбор рабочей копии. Полный перенос реального пользовательского профиля остаётся открытым.",
        "T04": "Native проверил cancel/reset без записи, отказ устаревшему источнику и подменённому архиву; старый UIA-элемент отклонён. Исходные JSON и созданные архивы сохранены после открытия и Save.",
        "T05": "Проверенные PN07/LRT1-проекты открыты через общий загрузчик: редактор, отдельная партия и независимый MIDI. Неподтверждённые ручные паузы дают объяснение и оставляют редактор недоступным.",
        "T07": "Явно открытые основной и резервный черновики сохраняют raw-текст, legacy rules и документные ручные паузы. Native Save/restart подтвердил рабочую копию; исходный архив не становится целью сохранения.",
        "T14": f"Производственные UIA Invoke/Toggle/Selection и клавиатура проверены в новом мастере: команды — {native['commands']}; наблюдения — {native['observations']}. Недоступные и устаревшие действия не исполняются; полные причины доступны для чтения. Физический Narrator/IME остаётся открытым.",
        "T21": f"Setup J→K→J сохранил playback-settings.v1 и legacy-timing-settings.v1 вместе с {setup['profile_files']} файлами в {setup['profile_snapshots']} снимках синтетического профиля. Обычный канал остаётся UNCONFIGURED.",
        "T23": f"Проверены точные pins A sequence {pins['A']['sequence']}→B sequence {pins['B']['sequence']}→A, Portable и обычный комплект setup. Возврат сохраняет профиль; производственный канал, доверие издателю и приёмка выпуска остаются открытыми.",
        "T32": "Загрузчик принимает проверенные неизменяемые байты только после явного выбора проекта и нового пути; занятое назначение и подмена отклоняются. Raw не применяется автоматически, последнее корректное исполнение и отдельный MIDI сохраняются, autoplay отсутствует.",
        "T33": f"Новый мастер имеет общую геометрию и UIA-семантику; все {native['screenshots']} PNG просмотрены основным и независимым проверяющими. Найденная на промежуточном кадре служебная приставка ошибки убрана до финального прогона. Формальная приёмка всей Neon остаётся открытой.",
    }
    assert set(additions) == TARGETS
    lines = []
    for line in text.splitlines(keepends=True):
        match = re.match(r"^\| (T\d{2}) \|", line)
        if match and match[1] in additions:
            assert label not in line, "K evidence already present"
            ending = "\n" if line.endswith("\n") else ""
            body = line.rstrip("\n")
            assert body.endswith(" |")
            line = body[:-2] + " " + label + ": " + additions[match[1]] + " |" + ending
        lines.append(line)
    changed = "".join(lines)
    new = main_rows(changed)
    assert {key for key in old if old[key] != new[key]} == TARGETS, "unexpected evidence rows changed"
    assert all(old[key][:2] == new[key][:2] for key in old), "acceptance status/name changed"
    marker = "## Текущая точка · блок J\n\n"
    assert changed.count(marker) == 1
    return changed.replace(marker, "## Текущая точка · блок K\n\n" + overview(r, "", "acceptance")
                           + "\n### Подтверждённый предшественник · блок J\n\n", 1)


def replace_once(text, old, new):
    assert text.count(old) == 1, "K document anchor differs: " + old[:90]
    return text.replace(old, new, 1)


def facts(r):
    runs, native, portable = r["workflow_runs"], r["native_transfer"], r["portable"]
    stock = r["stock_transfer"]
    table = "| Проверка | Точный исходник | Запуск | Результат |\n| --- | --- | --- | --- |\n"
    for key, label in (("rust_workspace", "Полные Rust Debug/Release"), ("native_portable", "Основной native / Portable"),
                       ("focused", "Дополнительный focused K"), ("setup", "Setup J → K → J")):
        run = runs[key]
        table += f"| {label} | {commit(run['source_commit'])} | {workflow(run, 'run')} | **SUCCESS** |\n"
    profiles = "| Профиль | Группы | Passed | Failed | Ignored | Measured | Filtered |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: |\n"
    for key, label in PROFILE_LABELS:
        p = r["rust_workspace_profiles"][key]
        profiles += f"| {label} | {p['groups']} | {p['passed']} | {p['failed']} | {p['ignored']} | {p['measured']} | {p['filtered_out']} |\n"
    bridge, setup, pins, kit, visual = (r[key] for key in ("draft_bridge_v2", "setup", "setup_application_pins", "setup_ordinary_kit", "visual_review"))
    return f"""## Подтверждённые Actions, Portable и setup

{table}
Финальный основной native workflow проверил маршрут на точных EXE и worker из Portable. Дополнительный focused подтверждён отдельно; его результат не подменяет основной workflow. Все три проверки приложения относятся к `{r['application_source']}`; setup имеет собственный исходник.

{profiles}
Это отдельный пересчёт полных workspace-профилей. Локальные проверки и focused-повторы к totals не прибавлены.

Native K: **штатные завершения — {native['clean_exits']}; наблюдения — {native['observations']}; команды UIA — {native['commands']}; архивы — {native['archives']}; сохранённые файлы — {native['retained_files']}; PNG — {native['screenshots']}**. Квитанция связывает предложение, выбор, фактические ответы UIA, рабочие копии и исходные байты. Основной просмотр охватил **{visual['root_reviewed']} кадров**, независимый — **{visual['independently_reviewed']}**; итоговая визуальная проверка пройдена.

Portable: **{number(portable['bytes'])} байт**, SHA-256 **`{portable['sha256']}`**. Проверены **{portable['checked_internal_sha256']} внутренних SHA-256** и побайтное равенство **{portable['rebuilt_identical_members']}/{portable['rebuilt_identical_members']} членов** повторной упаковки. Тождество внешнего ZIP после перепаковки не заявляется. При локальном чтении скачанные EXE и DLL не запускались.

Маршруты комплектных нот и результатов из этого же Portable: **{stock['clean_exits']} штатных завершения, {stock['commands']} UIA-команды, {stock['observations']} наблюдения и {stock['keyboard_events']} события Enter/Tab/Esc**. Сохранённые ответы UIA, фокус, отмена, отказ перезаписи и отсутствие активации проверены отдельным reader. Сравнения **{stock['checked_rust_folder']} комплектных партий** и временных файлов истории выполнил успешный CI helper на точном исходнике; эти временные музыкальные файлы не включены в доказательства и локально повторно не импортировались.

Прежний CLI bridge повторно подтвердил **{bridge['calls']} вызовов / {bridge['retained_files']} сохранённых файлов** на том же worker. Его отметка `native_gui=false` относится к отдельному CLI-сценарию; новый GUI-маршрут K подтверждён нативной квитанцией выше.

Setup проверил **A={commit(pins['A']['commit'])} / sequence {pins['A']['sequence']} → B={commit(pins['B']['commit'])} / sequence {pins['B']['sequence']} → A** с явным подтверждением. Сохранены **{setup['profile_files']} файлов во всех {setup['profile_snapshots']} снимках** существующего синтетического профиля, включая настройки воспроизведения и старого текста. Возврат сохраняет файлы, но не добавляет старому приложению декодеры новой версии.

Обычный комплект setup содержит **{len(kit['files'])} файла / {kit['checked_internal_sha256']} SHA-256** и тот же обычный helper, что проверен setup-квитанцией. Канал остаётся **UNCONFIGURED**; производственная подпись, доверие издателю и выпуск не объявляются принятыми.

[Финальный readback K]({REPORT}) содержит точные идентификаторы, размеры, контрольные суммы и ссылки на сохранённые доказательства. Новые доказательства добавлены для **T02/T04/T05/T07/T14/T21/T23/T32/T33**; имена и статусы всех основных строк сохранены.

"""


def detailed(text, r):
    title, body = text.split("\n\n", 1)
    marker = "## Задача и пользовательский маршрут\n"
    assert body.count(marker) == 1
    start = body.index(marker)
    assert "Реализация опубликована; итоговые Actions, Portable и setup ещё проверяются." in body[:start]
    intro = (f"Подтверждён ограниченный программный блок K на приложении {commit(r['application_source'])}; "
             f"setup — {commit(r['setup_source'])}. [Финальный readback]({REPORT}) связывает успешные Actions, "
             "точные артефакты и основной/независимый просмотр новых кадров. "
             "Промежуточные проверки и найденные исправления сохранены в истории ниже.")
    text = title + "\n\n" + intro + "\n\n" + body[start:]
    text = replace_once(text,
        "Эти сценарии описывают состав проверки. Их успешное выполнение и визуальное\nзаключение будут подтверждены только финальными квитанциями и просмотром\nфактических кадров.",
        f"Прохождение этих сценариев и просмотр фактических кадров подтверждены\n[финальным readback]({REPORT}); точные количества и исходники приведены ниже.")
    text = replace_once(text,
        "Они вошли в успешную\nWindows-проверку типов; нативное выполнение ожидается в CI.",
        "Локально они вошли в успешную Windows-проверку типов.\nВыполнение Windows-тестов учитывается в итоговых workspace-профилях ниже.")
    text = replace_once(text, "к будущим\nполным Debug/Release totals", "к полным\nDebug/Release totals")
    text = replace_once(text,
        "Поэтому основной Portable и дополнительный focused имеют\nразные source SHA; каждый readback должен использовать точный исходник своего\nзапуска, включая workflow, без ослабления проверки связанных файлов.",
        "Эти `0982ec8` и `d3548ee` относятся к промежуточным\nзапускам, а не к финальному Portable K. Их readback требует собственного\nточного исходника, включая workflow. Финальные исходники и запуски приведены\nниже; результаты разных коммитов не объединяются в одну квитанцию.")
    text = replace_once(text,
        "Для исходника `1e92eae8ba8ac8b7eebcc9f2a1f04304388fc68c` ожидается повторная\nосновная нативная проверка. Portable и setup до её завершения не подтверждены.",
        f"Последующий успешный основной запуск на {commit(r['application_source'])}\n"
        "и отдельный цикл setup подтверждены финальными квитанциями ниже.\n"
        "Промежуточный ZIP из неуспешного запуска ими не подменяется.")
    history = ("При просмотре фактических кадров промежуточного focused найдена служебная\n"
               "приставка «Стенд переключения:» в пользовательском сообщении об отказе.\n"
               "До финального прогона в [обработчике ошибки](../crates/neon/src/win/import.rs)\n"
               "убрана только эта известная приставка. Сама причина отказа и защитные\n"
               "проверки сохранены. Итоговые кадры после исправления просмотрены заново.\n\n")
    old_heading = "## Actions, Portable и setup: ожидаемые результаты\n"
    next_heading = "## Остаток и следующий блок\n"
    assert text.count(old_heading) == text.count(next_heading) == 1
    start, end = text.index(old_heading), text.index(next_heading)
    assert start < end
    text = text[:start] + history + facts(r) + text[end:]
    text = replace_once(text, "этот промежуточный отчёт статусы\nне повышает.", "эти подтверждения статусы\nне повышают.")
    assert all(marker not in text for marker in ("CI pending", "ожидаемые результаты", "ещё проверяются", "нативное выполнение ожидается"))
    return text


def render(originals, report):
    changes = {
        PATHS[0]: before_j(originals[PATHS[0]], overview(report, "rust/progress/", "goal")),
        PATHS[1]: before_j(originals[PATHS[1]], overview(report, "rust/progress/", "progress")),
        PATHS[2]: before_j(originals[PATHS[2]], overview(report, "progress/", "readme")),
        PATHS[3]: acceptance(originals[PATHS[3]], report),
        PATHS[4]: detailed(originals[PATHS[4]], report),
    }
    old, new = main_rows(originals[PATHS[3]]), main_rows(changes[PATHS[3]])
    assert all(old[key][:2] == new[key][:2] for key in old)
    assert set(changes) == set(PATHS)
    return changes


def main(args):
    repo = args.repo.resolve(strict=True)
    progress = repo / "rust/progress"
    report = json.loads((args.report or progress / REPORT).read_bytes())
    previous = json.loads((progress / PREVIOUS_REPORT).read_bytes())
    validate(report, previous)
    assert (progress / NEXT).is_file(), "next-block review missing"
    raw = {name: (repo / name).read_bytes() for name in PATHS}
    originals = {name: value.decode("utf-8") for name, value in raw.items()}
    changes = render(originals, report)
    assert all((repo / name).read_bytes() == raw[name] for name in PATHS), "document changed during rendering"
    if args.apply:
        for name in PATHS:
            (repo / name).write_bytes(changes[name].encode("utf-8"))
        print(json.dumps(dict(updated=list(PATHS), main_rows=len(main_rows(changes[PATHS[3]])),
                              changed_names=0, changed_statuses=0, evidence_rows=sorted(TARGETS)), ensure_ascii=False))
    else:
        for name in PATHS:
            print("".join(difflib.unified_diff(originals[name].splitlines(keepends=True),
                changes[name].splitlines(keepends=True), fromfile="a/" + name, tofile="b/" + name)), end="")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--apply", action="store_true")
    main(parser.parse_args())
