"""Render five J documents from the final readback; default prints a diff.

--apply writes the documents. No evidence generation, tests, Git, or status edits.
"""
import argparse
import difflib
import json
from pathlib import Path
import re

APPLICATION = "2e48f6d96146f41fd4c9d7435051c623a3ed5b9b"
PREVIOUS = "9a5e6316158607cd95200c7d0a14501c996e3bf2"
BASE = "https://github.com/joker1228550/Pianino-Autoplay"
DOCUMENT = "Studio-3187-20261219-J.md"
REPORT = "Studio-3187-20261219-J-READBACK.json"
NEXT = "studio-3187-20261219-j/next-gap-review.md"
TARGETS = {"T02", "T04", "T05", "T07", "T16", "T21", "T23", "T32", "T33"}


def validate(r):
    assert r["schema"] == "pianino.studio3187.block-j-readback.v1" and r["passed"] is True
    assert r["application_source"] == r["rust_ci_source"] == APPLICATION
    assert re.fullmatch("[0-9a-f]{40}", r["setup_source"]) and r["setup_source"] != APPLICATION
    for kind in ("native_portable", "rust_workspace", "setup"):
        w = r["workflow_runs"][kind]
        assert w["source_commit"] == (r["setup_source"] if kind == "setup" else APPLICATION)
        assert w["conclusion"] == "success" and w["attempt"] == 1
        assert type(w["run_id"]) is int and w["run_id"] > 0 and w["url"] == f"{BASE}/actions/runs/{w['run_id']}"
        assert w["jobs"] and all(j["status"] == "completed" and j["conclusion"] == "success" for j in w["jobs"])
    assert set(r["rust_workspace_profiles"]) == {"linux_debug", "linux_release", "windows_debug", "windows_release"}
    for p in r["rust_workspace_profiles"].values():
        assert all(type(p[k]) is int and p[k] >= 0 for k in ("groups", "passed", "failed", "ignored", "measured", "filtered_out"))
        assert p["groups"] > 0 and p["passed"] > 0 and p["failed"] == p["measured"] == p["filtered_out"] == 0
    assert r.get("focused_test_summaries_added_to_workspace_totals", False) is False
    b = r["draft_bridge_v2"]
    assert b["passed"] is True and b["calls"] == 47 and b["retained_files"] == 130
    assert b["native_gui"] is False and b["source_commit"] == APPLICATION
    local = r["local_checks"]
    for key, expected in dict(core=10, integration=4, cli_calls=47, reader_negative_controls=4,
                              v1_golden_files=6, v1_golden_bytes=4809).items():
        assert type(local[key]) is int and local[key] == expected
    assert local["v1_byte_equivalent"] is True
    p = r["portable"]
    assert type(p["bytes"]) is int and p["bytes"] > 0 and re.fullmatch("[0-9a-f]{64}", p["sha256"])
    assert p["checked_internal_sha256"] == 7 and p["rebuilt_identical_members"] == 8
    pins, s, kit = r["setup_application_pins"], r["setup"], r["setup_ordinary_kit"]
    assert pins["A"]["commit"] == PREVIOUS and pins["A"]["sequence"] == 11
    assert pins["A"]["portable_sha256"] == "fb1e86329844f8935fb6f1b23a820d2ee251375016ed227088a792bc0b51e97f"
    assert pins["B"]["commit"] == APPLICATION and pins["B"]["sequence"] == 12 and pins["B"]["portable_sha256"] == p["sha256"]
    assert pins["B"]["run_id"] == r["workflow_runs"]["native_portable"]["run_id"]
    assert s["passed"] is True and s["setup_commit"] == r["setup_source"]
    assert s["application_commits"] == {slot: pins[slot]["commit"] for slot in "AB"}
    assert s["profile_files"] == 7 and s["profile_snapshots"] == 8 and s["explicit_confirmation"] is True
    assert s["playback_setting_preserved"] is True and s["legacy_timing_setting_preserved"] is True
    assert len(kit["files"]) == 4 and {f["file"] for f in kit["files"]} == {
        "Pianino_Studio_Setup.exe", "README_RU.md", "build.json", "SHA256SUMS.txt"}
    assert kit["checked_internal_sha256"] == 3 and kit["ordinary_helper_identical"] is True
    assert kit["metadata"]["setup_commit"] == r["setup_source"]
    assert all(kit["metadata"][key] is False for key in ("channel_configured", "publisher_signature_verified",
        "public_release", "payload_included", "runtime_trust_override"))
    for key, expected in dict(engineering_estimate_percent=93, formal_main_rows=43,
                              formal_active_routes=42, formally_accepted_rows=0).items():
        assert type(r["scope"][key]) is int and r["scope"][key] == expected
    assert all(r["scope"][key] is False for key in ("ordinary_channel_configured", "new_gui_path_exercised", "release_accepted"))
    assert r["next_block_review"] == NEXT


def number(value):
    return f"{value:,}".replace(",", " ")


def commit(value):
    return f"[`{value[:7]}`]({BASE}/commit/{value})"


def workflow(value, name):
    return f"[{name} {value['run_id']}]({value['url']})"


def summary(r, prefix):
    runs, p, totals = r["workflow_runs"], r["portable"], r["rust_workspace_profiles"]
    return f"""Подтверждён ограниченный программный [блок J: версионируемый перенос .NET-черновиков]({prefix}{DOCUMENT}). Явный архив `PIANINO-LEGACY-DRAFT-2` сохраняет `LegacyTextV1`, темп, паузы, подстановки и документные ручные пометки только для подтверждённого текстового Document. Raw-текст остаётся отдельным черновиком; неоднозначные данные получают review. Прежний v1 воспроизведён побайтно.

Приложение и Portable — {commit(r['application_source'])}. {workflow(runs['rust_workspace'], 'Rust CI')} и {workflow(runs['native_portable'], 'native/Portable')} — **SUCCESS** на этом точном исходнике. Полные Debug/Release: **{number(totals['linux_debug']['passed'])}/{number(totals['linux_release']['passed'])} passed на Linux**, **{number(totals['windows_debug']['passed'])}/{number(totals['windows_release']['passed'])} passed на Windows**. Локальные 10 core + 4 integration и focused-повторы к этим totals не прибавлены.

Отдельный CLI/readback подтвердил **47 вызовов / 130 сохранённых файлов** и точное воспроизведение **6 файлов / 4 809 байт** эталона v1. Локально прошли **4 негативных контроля reader**. Native workflow повторил существующие Windows-проверки; новый GUI-маршрут переноса v2 в этом блоке не добавлен.

[Точный readback J]({prefix}{REPORT}) связывает Portable **{number(p['bytes'])} байт**, SHA-256 **`{p['sha256']}`**, **7 внутренних SHA-256** и **8/8 членов** повторной упаковки. Setup {commit(r['setup_source'])}, {workflow(runs['setup'], 'run')} — **SUCCESS**: A=`{PREVIOUS[:7]}` / sequence 11 → B=`{APPLICATION[:7]}` / sequence 12 → A; сохранены **7 файлов во всех 8 снимках** существующего синтетического профиля. Ordinary kit содержит **4 файла / 3 SHA-256**; обычный канал остаётся **UNCONFIGURED**.

Инженерная оценка остаётся **около 93%**; **43 основные строки / 42 действующих маршрута / 0 полностью принятых**. Статусы не повышены. Следующий [блок K]({prefix}{NEXT}) — явный маршрут v2 в существующем окне «Перенос данных»: план, primary/backup и причины review, отдельный архив и явное открытие проверенной копии. Физические Windows 10/11, игровой ввод, слышимый звук, полный пользовательский набор и производственный выпуск остаются открытыми.
"""


def current_intro(text, replacement):
    marker = "Реализован [блок J:"
    assert text.count(marker) == 1
    start = text.index(marker)
    end = text.index("\n\n", start)
    assert "GitHub Actions для J ещё ожидаются" in text[start:end], "J introduction already changed"
    return text[:start] + replacement.rstrip() + text[end:]


def main_rows(text):
    rows = {}
    for line in text.splitlines():
        match = re.match(r"^\| (T\d{2}) \| ([^|]+) \| ([^|]+) \|", line)
        if match:
            key, name, status = match.groups()
            assert key not in rows
            rows[key] = (name, status, line)
    assert set(rows) == {f"T{i:02}" for i in range(1, 44)}
    return rows


def acceptance(text, r):
    old = main_rows(text)
    final_label = f"[J · проверенные Actions]({DOCUMENT})"
    additions = {
        "T02": "Явные plan/stage v2 создают отдельный проверяемый архив primary/backup; живой профиль не активируется. Нативный маршрут этого переноса остаётся следующим K.",
        "T04": "Изменённый источник/план, повторная запись каталога, неизвестный header и пересчитанная подмена manual-битов отвергнуты; readback заново строит архив из исходных JSON. Проверены 47 CLI-вызовов.",
        "T05": "V1 эталон 6 файлов/4 809 байт принят и воспроизведён побайтно. V2 PNPROJ07 сохраняет исходный Document и raw отдельно; timed/неоднозначные данные остаются с явным review.",
        "T07": "Перенесены точные CRLF/Unicode/raw, resume=false и документные rules/manual-биты. Внутрипроцессная проверка J→I подтверждает единый Undo/Redo текста и правил, Save/reopen и прежний last-good; отдельный native GUI v2 пока открыт.",
        "T16": "Внутри процесса перенесённый v2-черновик проходит существующий VP preview/Replace: ручная пауза сохранена, автоматическая обновлена. Это связь J→I, без нового сетевого или GUI-сценария каталога.",
        "T21": "Setup I→J→I сохранил playback-settings.v1 и legacy-timing-settings.v1 вместе с 7 файлами во всех 8 снимках прежнего синтетического профиля; обычный канал UNCONFIGURED.",
        "T23": "Точные pins I sequence 11→J sequence 12→I проверены setup/readback на отдельном setup commit; Portable 8/8 членов и 7 SHA, ordinary kit 4 файла/3 SHA. Производственный выпуск и доверие издателю остаются открытыми.",
        "T32": "PNPROJ07 удерживает исходную корректную партию отдельно от сырого текста, active=None; staging/readback не применяют черновик и не запускают музыку. ManualMidiBackup сохранён самостоятельным проектом.",
        "T33": "Существующие Windows/setup квитанции повторно проверены на J; новый GUI-маршрут v2 и новый ручной обзор кадров не заявлены. Явная подготовка и открытие копии в Neon — следующий K.",
    }
    lines = []
    for line in text.splitlines(keepends=True):
        match = re.match(r"^\| (T\d{2}) \|", line)
        if match and match[1] in additions:
            assert final_label not in line, "final J Actions evidence already present"
            ending = "\n" if line.endswith("\n") else ""
            body = line.rstrip("\n")
            assert body.endswith(" |")
            line = body[:-2] + " " + final_label + ": " + additions[match[1]] + " |" + ending
        lines.append(line)
    changed = "".join(lines)
    new = main_rows(changed)
    assert {key for key in old if old[key] != new[key]} == TARGETS
    assert all(old[key][:2] == new[key][:2] for key in old), "acceptance status/name changed"
    title, separator, body = changed.partition("\n\n")
    assert separator and "### Подтверждённый предшественник · блок I" not in changed
    return title + "\n\n## Текущая точка · блок J\n\n" + summary(r, "") + \
        "\n### Подтверждённый предшественник · блок I\n\n" + body


def detailed(text, r):
    old = "Новый reader должен принимать этот сохранённый архив, а прежняя команда\nсоздания — воспроизводить каждый его файл побайтно."
    assert text.count(old) == 1
    text = text.replace(old, "Новый reader принимает этот сохранённый архив, а прежняя команда создания\nвоспроизвела каждый из его файлов побайтно. Результат подтверждён readback J.")
    old = "GitHub Actions J ещё ожидаются. Новая Windows-сборка и Portable до получения\nфактических квитанций не объявляются проверенными. Проверенный кандидат I и\nего установщик описаны в [отчёте I](Studio-3187-20261219-I.md)."
    assert text.count(old) == 1
    table = "| Профиль | Группы | Passed | Failed | Ignored | Filtered |\n| --- | --- | --- | --- | --- | --- |\n"
    for key, label in (("linux_debug", "Linux Debug"), ("linux_release", "Linux Release"),
                       ("windows_debug", "Windows Debug"), ("windows_release", "Windows Release")):
        p = r["rust_workspace_profiles"][key]
        table += f"| {label} | {p['groups']} | {p['passed']} | {p['failed']} | {p['ignored']} | {p['filtered_out']} |\n"
    extra = """Точные исходники и успешные запуски указаны выше; full Debug/Release приведены раздельно:

""" + table + """
Windows CLI/readback выполнен на том же worker, который включён в Portable. Скачанные PE при локальной проверке не запускались. Проверка связи J→H/I внутри процесса проводит результат v2 через `Book::read`, VP preview/Replace и единый Undo/Redo: ручная `;` сохраняется, автоматическая `:` обновляется, прежний last-good не меняется, Save/reopen сохраняет текст и правила. Это не новый GUI-сценарий.

Setup повторяет существующий синтетический fixture I→J→I с явным подтверждением и возвратом. Сохранены `playback-settings.v1` и `legacy-timing-settings.v1`; пользовательские файлы этим fixture не представлены. Ordinary kit связан с обычным helper из setup receipt; `channel_configured`, `publisher_signature_verified`, `public_release`, `payload_included` и `runtime_trust_override` остаются false. Новое ручное визуальное заключение не заявляется. Откат сохраняет файлы, но не добавляет декодеры новой сборки прежнему приложению.

Тождество внешнего Portable ZIP после перепаковки не заявляется: проверены точные исходные bytes/digest и побайтное равенство его восьми членов. Локальный индекс сохраняет историческую пометку проверки до публикации; Windows receipt и финальный readback связывают уже опубликованный точный J commit.
"""
    text = text.replace(old, "## Подтверждённые Actions, Portable и setup\n\n" + summary(r, "") + "\n" + extra)
    text = text.replace("Следующий отдельный блок — явный маршрут v2 в существующем мастере Neon:",
        f"Следующий отдельный [блок K]({NEXT}) — явный маршрут v2 в существующем мастере Neon:")
    text = text.replace("отдельного архива с повторной проверкой подтверждения. Автоматическое",
        "отдельного архива с повторной проверкой подтверждения и явное открытие\nвыбранной проверенной копии. Автоматическое")
    title, body = text.split("\n\n", 1)
    lead = f"Подтверждён ограниченный программный блок J: приложение {commit(APPLICATION)}, setup {commit(r['setup_source'])}. [Readback]({REPORT}) связывает исходники, Actions и точные артефакты; служебный перенос готов, его явный нативный маршрут остаётся следующим K."
    return title + "\n\n" + lead + "\n\n" + body + \
        "\nДоказательства дополнены только для T02/T04/T05/T07/T16/T32 и setup T21/T23/T33. Статусы всех 43 строк прежние.\n"


def main(args):
    repo = args.repo.resolve()
    report = json.loads((args.report or repo / "rust/progress" / REPORT).read_bytes())
    validate(report)
    assert (repo / "rust/progress" / NEXT).is_file()
    paths = ["PIANINO_GOAL_RU.md", "RUST_PROGRESS_RU.md", "rust/README.md",
             "rust/progress/ACCEPTANCE_RU.md", "rust/progress/" + DOCUMENT]
    originals = {name: (repo / name).read_text(encoding="utf-8") for name in paths}
    changes = {name: current_intro(originals[name], summary(report, prefix))
        for name, prefix in ((paths[0], "rust/progress/"), (paths[1], "rust/progress/"), (paths[2], "progress/"))}
    changes[paths[3]], changes[paths[4]] = acceptance(originals[paths[3]], report), detailed(originals[paths[4]], report)
    assert "GitHub Actions J ещё ожидаются" not in changes[paths[4]]
    assert "GitHub Actions для J ещё ожидаются" not in "\n".join(changes.values())
    assert all((repo / name).read_text(encoding="utf-8") == originals[name] for name in paths)
    if args.apply:
        for name in paths:
            (repo / name).write_text(changes[name], encoding="utf-8")
        print(json.dumps(dict(updated=paths, main_rows=43, changed_statuses=0, evidence_rows=sorted(TARGETS)), ensure_ascii=False))
    else:
        for name in paths:
            print("".join(difflib.unified_diff(originals[name].splitlines(keepends=True),
                changes[name].splitlines(keepends=True), fromfile="a/" + name, tofile="b/" + name)), end="")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--apply", action="store_true")
    main(parser.parse_args())
