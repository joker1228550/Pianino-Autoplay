#!/usr/bin/env python3
"""Update only the four entry documents after exact block-I evidence is ready.

Preparation of this script does not update the repository. A later invocation
validates evidence and prints the proposed file list; --write performs the four
writes. It does not run CI, execute artifact programs, commit, or grant release
acceptance. Run after i_finalize_evidence.py has retained the linked evidence.
"""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re


DEFAULT_ROOT = Path("/workspace/scratch/a6f351180446")
GITHUB = "https://github.com/joker1228550/Pianino-Autoplay"
EVIDENCE = "studio-3187-20261219-i"
JOURNAL = "Studio-3187-20261219-I.md"
READBACK = "Studio-3187-20261219-I-READBACK.json"
VISUAL_SCHEMA = "pianino.studio3187.block-i-visual-review.v1"
H_COMMIT = "bcb7f61cd9cde776f33062e0f567e02b490e537b"
INITIAL_I_COMMIT = "8eeefa43727607adec65411cc19b424454f18f70"
SECOND_I_COMMIT = "061570f6fe552cd10af2456e54ddd5d0995307e8"
SUPERSEDED_I_COMMIT = "68a1e534645d7f55368d0326ce34837457855e3e"
FOURTH_I_COMMIT = "ef4bb52aff0e5ea9441c6d6eb7117bb0f3b1c903"
PARTIAL_REVIEWS = ("second-native-root-visual-review.json", "second-native-visual-review.json",
                   "fourth-native-root-visual-review.json", "fourth-native-visual-review.json",
                   "fourth-native-contract-review.json")
PROFILE_KEYS = ("windows_debug", "windows_release", "linux_debug", "linux_release")
DOCUMENTS = ("rust/README.md", "PIANINO_GOAL_RU.md", "RUST_PROGRESS_RU.md",
             "rust/progress/ACCEPTANCE_RU.md")
T_ROWS = ("T05", "T07", "T14", "T16", "T21", "T23", "T32", "T33")


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def load(path):
    require(path.is_file() and not path.is_symlink(), "Missing regular evidence: " + str(path))
    return json.loads(path.read_bytes())


def positive(value, name):
    require(type(value) is int and value > 0, "Missing positive actual count: " + name)
    return value


def exact_file(root, row):
    relative = PurePosixPath(row["file"])
    require(not relative.is_absolute() and ".." not in relative.parts, "Unsafe evidence path")
    path = root.joinpath(*relative.parts)
    require(path.is_file() and not path.is_symlink(), "Missing evidence file: " + str(path))
    raw = path.read_bytes()
    require(type(row["bytes"]) is int and len(raw) == row["bytes"]
            and hashlib.sha256(raw).hexdigest() == row["sha256"], "Evidence bytes differ: " + str(path))
    return path


def completed(root, prefix, commit):
    run = load(root / (prefix + "-run.json"))
    jobs = load(root / (prefix + "-jobs.json"))
    jobs = jobs["jobs"] if isinstance(jobs, dict) else jobs
    require(run["head_sha"] == commit and run["status"] == "completed"
            and run["conclusion"] == "success", "Run is not complete/successful: " + prefix)
    require(jobs and all(j["status"] == "completed" and j["conclusion"] == "success"
                        and j["head_sha"] == commit for j in jobs), "Incomplete jobs: " + prefix)
    positive(run["id"], prefix + " run")
    require(run["html_url"] == GITHUB + "/actions/runs/" + str(run["id"]), "Run URL differs")
    return run


def recount_for(root, commit):
    matches = [(p, load(p)) for p in (root / "i-ci").rglob("rust-ci-recount.json")]
    matches = [(p, r) for p, r in matches if r.get("source_commit") == commit]
    require(len(matches) == 1, "Need one Rust recount for the exact application commit")
    path, report = matches[0]
    require(report["schema"] == "pianino.studio3187.independent-ci-recount.v2"
            and report["block"] == "I" and report["passed"] is True, "Rust recount did not pass")
    require(report["focused_summaries_not_added"] is True and report["profiles_not_summed"] is True,
            "Rust recount mixes focused tests or profiles")
    require(set(report["workspace_profiles"]) == set(PROFILE_KEYS), "Need exactly four Rust profiles")
    for key, value in report["workspace_profiles"].items():
        positive(value["passed"], key)
        positive(value["groups"], key + " groups")
        require(value["failed"] == 0 and value["filtered_out"] == 0
                and type(value["ignored"]) is int and value["ignored"] >= 0, "Rust profile is incomplete")
        summaries = value["test_summaries"]
        require(len(summaries) == value["groups"] and all(s["status"] == "ok" and s["failed"] == 0
                                                       for s in summaries), "Rust group coverage differs")
        for field in ("passed", "failed", "ignored", "measured", "filtered_out"):
            require(sum(s[field] for s in summaries) == value[field], "Rust summary sum differs: " + field)
    require(report["jobs"] and all(j["status"] == "completed" and j["conclusion"] == "success"
                                   and j["head_sha"] == commit for j in report["jobs"]), "Rust jobs did not all pass")
    for row in report["raw_logs"] + report["raw_metadata"]:
        exact_file(path.parent, row)
    # The recount producer records its own basename from the shared i-ci root.
    exact_file(root / "i-ci", report["recount_tool"])
    require(report["source_run_url"] == GITHUB + "/actions/runs/" + str(report["source_run_id"]),
            "Rust run URL differs")
    return report


def visual(root, report, scope, commit):
    require(report["visual_review_complete"] is True, scope + " visual review is incomplete")
    captures = report["captures"]
    positive(len(captures), scope + " captures")
    require(len({c["file"] for c in captures}) == len(captures), "Duplicate captures")
    folder = root / ("i-native" if scope == "application" else "i-setup")
    for capture in captures:
        exact_file(folder, capture)
        require(capture["root_reviewed"] is True and capture["independently_reviewed"] is True,
                "Unreviewed actual PNG: " + capture["file"])
    expected = {c["file"]: (c["bytes"], c["sha256"]) for c in captures}
    names = (("i-root-ui-review.json", "i-ui-review.json") if scope == "application"
             else ("i-setup-root-ui-review.json", "i-setup-ui-review.json"))
    comments = []
    for name, reviewer in zip(names, ("root", "independent")):
        review = load(root / name)
        require(review["schema"] == VISUAL_SCHEMA and review["source_commit"] == commit
                and review["scope"] == scope and review["reviewer"] == reviewer
                and review["passed"] is True and review["blocking_findings"] == [],
                "Visual report is not a matching pass: " + name)
        rows = review["captures"]
        require(len(rows) == len(expected)
                and {c["file"]: (c["bytes"], c["sha256"]) for c in rows} == expected
                and all(c["reviewed"] is True for c in rows), "Visual report does not cover exact PNGs: " + name)
        for row in rows:
            notes = row["notes"]
            require(isinstance(notes, str) or isinstance(notes, list) and all(isinstance(n, str) for n in notes),
                    "Visual notes are missing: " + name)
        # Never turn a missing observation field into an invented zero finding.
        notes = review.get("non_blocking_observations", [])
        require(isinstance(notes, list) and all(isinstance(n, str) for n in notes), "Malformed visual observations")
        comments.extend((name, note) for note in notes if note.strip())
    return names, comments


def prior_failures(root):
    """Keep partial attempts separate from final native acceptance."""
    failures = []
    for prefix, run_id, commit, directory in (
            ("i1-native", 50519203545, INITIAL_I_COMMIT, "initial-failure"),
            ("i2-native", 50521786693, SECOND_I_COMMIT, "second-failure"),
            ("i4-native", 50524906859, FOURTH_I_COMMIT, "fourth-run-failure")):
        run = load(root / (prefix + "-run.json"))
        folder = root / prefix / "window/catalog-transfer"
        receipt = load(folder / "check.json")
        require(run["id"] == run_id and run["head_sha"] == commit == receipt["commit"]
                and run["status"] == "completed" and run["conclusion"] == "failure"
                and run["html_url"] == GITHUB + "/actions/runs/" + str(run_id)
                and receipt["passed"] is False, "Historical FAIL identity differs: " + prefix)
        lines = exact_file(folder, receipt["transcript"]).read_bytes().splitlines(keepends=True)
        replies = [json.loads(line) for line in lines]
        require(replies[0] == receipt["client"] and len(lines) == len(receipt["commands"]) + 1,
                "Historical UIA transcript coverage differs: " + prefix)
        for ordinal, command in enumerate(receipt["commands"], 1):
            require(command["ordinal"] == ordinal and command["response_bytes"] == len(lines[ordinal])
                    and command["response_sha256"] == hashlib.sha256(lines[ordinal]).hexdigest()
                    and type(replies[ordinal].get("ok")) is bool,
                    "Historical UIA response binding differs: " + prefix)
        for item in receipt["files"] + receipt["captures"]:
            exact_file(folder, item)
        counts = dict(observations=len(receipt["observations"]), commands=len(receipt["commands"]),
                      successful_commands=sum(r["ok"] is True for r in replies[1:]),
                      failed_commands=sum(r["ok"] is False for r in replies[1:]),
                      files=len(receipt["files"]),
                      saved_projects=sum(f["file"].endswith(".pianino") for f in receipt["files"]),
                      clean_exits=receipt["clean_exits"], captures=len(receipt["captures"]))
        failed = receipt["failure"]
        if prefix == "i1-native":
            require(failed["step"] == "cancel_catalog_tab" and failed["catalog"]["6"] == 0
                    and failed["error"] == "ValueError: new catalog source should be Online Sequencer",
                    "Initial failure reason changed; review the wording")
        elif prefix == "i2-native":
            require(failed["step"] == "midi_catalog_open" and failed["values"]["30"] == 0
                    and "Expected one live UIA element: studio.catalog / 0" in failed["error"]
                    and receipt["commands"][-1]["request"]["id"] == "studio.catalog"
                    and not any(c["request"].get("id") == "studio.controls" for c in receipt["commands"]),
                    "Second failure reason changed; review the wording")
            require(counts == dict(observations=28, commands=125, successful_commands=124,
                                   failed_commands=1, files=15, saved_projects=10, clean_exits=3, captures=6),
                    "Historical second FAIL coverage changed; review the wording")
        else:
            require(failed["error"] == "ValueError: transfer native UIA pattern binding"
                    and failed["step"] == "midi_refused" and receipt["client_exit"] == 0,
                    "Fourth run receipt-readback failure reason changed")
            require(counts == dict(observations=30, commands=134, successful_commands=134,
                                   failed_commands=0, files=17, saved_projects=10, clean_exits=4, captures=6),
                    "Historical fourth run runtime coverage changed")
        retained = dict(run_id=run_id, source_commit=commit, attempt=run["run_attempt"],
                        url=run["html_url"], conclusion="failure", failed_step=failed["step"],
                        error=failed["error"], phase="receipt_readback" if prefix == "i4-native" else "producer",
                        observations=counts["observations"],
                        commands=counts["commands"], clean_exits=counts["clean_exits"], native_acceptance=False)
        failures.append(dict(prefix=prefix, run=run, receipt=receipt, counts=counts,
                             directory=directory, retained=retained))
    for failure, names, passed in ((failures[1], PARTIAL_REVIEWS[:2], False),
                                    (failures[2], PARTIAL_REVIEWS[2:4], True)):
        expected = {"window/catalog-transfer/" + row["file"]: (row["bytes"], row["sha256"])
                    for row in failure["receipt"]["captures"]}
        for name in names:
            review = load(root / "i-local" / name)
            require(review["source_commit"] == failure["run"]["head_sha"] and review["passed"] is passed
                    and bool(review["blocking_findings"]) is not passed
                    and all(c["reviewed"] is True for c in review["captures"])
                    and {c["file"]: (c["bytes"], c["sha256"]) for c in review["captures"]} == expected,
                    "Historical footer finding/fix is not tied to the partial PNGs: " + name)
            if passed:
                require(review["native_acceptance"] is False, "Partial visual review grants native acceptance")
    contract = load(root / "i-local/fourth-native-contract-review.json")
    require(contract["source_commit"] == FOURTH_I_COMMIT and contract["run_id"] == 50524906859
            and contract["commands"] == failures[2]["counts"]["commands"]
            and contract["all_command_replies_ok"] is True and contract["client_exit"] == 0
            and contract["native_acceptance"] is False and len(contract["preview_node_replies"]) == 14,
            "Fourth run native-control diagnosis is incomplete")
    return failures


def superseded_native(root):
    run = load(root / "i3-native-run.json")
    jobs = load(root / "i3-native-jobs.json")["jobs"]
    require(run["id"] == 50524532664 and run["head_sha"] == SUPERSEDED_I_COMMIT
            and run["status"] == "completed" and run["conclusion"] == "cancelled"
            and run["html_url"] == GITHUB + "/actions/runs/" + str(run["id"])
            and len(jobs) == 1 and jobs[0]["run_id"] == run["id"], "Superseded native identity differs")
    transfer = [s for s in jobs[0]["steps"]
                if s["name"] == "Check reviewed Virtual Piano transfer into the existing legacy editor"]
    require(len(transfer) == 1 and transfer[0]["conclusion"] == "skipped",
            "Superseded run unexpectedly executed the transfer proof")
    retained = dict(run_id=run["id"], source_commit=run["head_sha"], attempt=run["run_attempt"],
                    url=run["html_url"], conclusion="cancelled", transfer_step_executed=False,
                    native_acceptance=False,
                    reason="Superseded after independent review found that final MIDI catalog observations must require Source closed.")
    return dict(run=run, retained=retained)


def evidence(root, repo):
    app = load(root / "i-application-readback.json")
    setup = load(root / "i-setup-readback.json")
    require(app["schema"] == "pianino.studio3187.block-i-application-readback.v1"
            and setup["schema"] == "pianino.studio3187.block-i-setup-readback.v1"
            and app["passed"] is True and setup["passed"] is True, "Readbacks must pass")
    commit, setup_commit = app["source_commit"], setup["setup_commit"]
    require(re.fullmatch("[0-9a-f]{40}", commit) and re.fullmatch("[0-9a-f]{40}", setup_commit), "Invalid commits")
    require(app["build"]["commit"] == commit and app["build"]["release_accepted"] is False,
            "Portable source/acceptance differs")
    settings, text, versions = (app["build"][key] for key in
                                ("settings_search", "accessibility_text", "accessibility_versions"))
    require(settings["passed"] is True and settings["commit"] == commit
            and settings["native_acceptance"] is True and settings["diagnostic_only"] is False
            and text["native_passed"] is True and text["scenario_completed"] is True
            and text["diagnostic_only"] is False and versions["passed"] is True
            and versions["commit"] == commit, "Final full-native settings/text/versions gates are incomplete")
    for key in ("artifact_programs_executed", "extra_local_inference", "full_corpus_replayed"):
        require(app[key] is False, "Application evidence exceeds scope: " + key)
    for key in ("artifact_programs_executed", "ordinary_channel_configured", "publisher_trust", "release_accepted"):
        require(setup[key] is False, "Setup evidence exceeds scope: " + key)
    native_run = completed(root, "i-native", commit)
    setup_run = completed(root, "i-setup", setup_commit)
    recount = recount_for(root, commit)
    section = app["sections"]["catalog_transfer"]
    summary = section["summary"]
    require(summary == app["build"]["catalog_transfer"] and summary["passed"] is True
            and summary["commit"] == commit, "Catalog summary differs from verified build")
    receipt_path = exact_file(root / "i-native", section["receipt"])
    receipt = load(receipt_path)
    require(receipt["passed"] is True and receipt["commit"] == commit, "Catalog receipt did not pass")
    for key, actual in (("observations", len(receipt["observations"])), ("commands", len(receipt["commands"])),
                       ("source_files", len(receipt["source_files"])), ("clean_exits", receipt["clean_exits"])):
        require(positive(summary[key], key) == section[key] == actual, "Catalog count differs: " + key)
    require(section["processes"] == len(receipt["processes"]) == summary["clean_exits"]
            and section["forced_exits"] == 0, "Catalog exits are incomplete")
    require(summary["captures"] == len(app["captures"]) == len(receipt["captures"]), "Catalog PNG count differs")
    require(summary["saved_projects"] == len([f for f in receipt["files"] if f["file"].endswith(".pianino")]),
            "Saved project count differs")
    for key in ("preview_cancel", "manual_pause_preserved", "automatic_pauses_updated", "removed_pause_recreated",
                "one_undo_redo_text_and_rules", "append_existing_music_preserves_rules", "no_timing_preserves_rules",
                "stale_preview_refused", "last_good_preserved", "restart_no_autoplay", "midi_excluded"):
        require(summary[key] is True, "Missing successful scenario: " + key)
    for key in ("physical_input", "physical_sound", "physical_game", "production_acceptance",
                "live_network", "user_playlist", "full_corpus", "rules_only_stale_native"):
        require(summary[key] is False, "Catalog summary exceeds scope: " + key)
    oracle = app["sections"]["legacy_timing_oracle"]["summary"]
    require(oracle["passed"] is True and oracle["commit"] == commit, "Legacy regression oracle did not pass")
    positive(oracle["cases"], "oracle cases")
    portable = app["portable"]
    positive(portable["bytes"], "Portable bytes")
    require(re.fullmatch("[0-9a-f]{64}", portable["sha256"])
            and portable["checked_internal_sha256"] == 7 and portable["rebuilt_identical_members"] == 8
            and len(portable["files"]) == 8, "Portable readback is incomplete")
    pins, setup_summary = setup["application_pins"], setup["summary"]
    require(pins["A"]["commit"] == H_COMMIT and pins["A"]["sequence"] == 10
            and pins["B"]["commit"] == commit and pins["B"]["sequence"] == 11
            and pins["B"]["portable_sha256"] == portable["sha256"]
            and pins["B"]["run_id"] == native_run["id"] and pins["B"]["run_attempt"] == native_run["run_attempt"],
            "Setup A10/B11 pins do not match the exact native Portable")
    require(setup_summary["passed"] is True and setup_summary["setup_commit"] == setup_commit
            and setup_summary["application_commits"] == {s: pins[s]["commit"] for s in "AB"},
            "Setup summary source differs")
    for key in ("explicit_confirmation", "rollback_preserves_high_water", "legacy_timing_setting_preserved"):
        require(setup_summary[key] is True, "Setup scenario is incomplete: " + key)
    require(setup_summary["profile_files"] == 7 and setup_summary["profile_snapshots"] == 8
            and setup_summary["native_pngs"] == len(setup["captures"]), "Setup actual coverage differs")
    exact_file(root / "i-setup", setup["receipt"])
    app_visual, app_notes = visual(root, app, "application", commit)
    setup_visual, setup_notes = visual(root, setup, "setup", setup_commit)
    failures = prior_failures(root)
    superseded = superseded_native(root)
    # Entry links must resolve to the retained exact evidence, not future files.
    retained = repo / "rust/progress"
    final = load(retained / READBACK)
    require(final["passed"] is True and final["application_source"] == commit
            and final["setup_source"] == setup_commit and final["rust_ci_source"] == commit,
            "Final retained readback is not ready")
    require(final["portable"] == portable and final["catalog_transfer"] == summary
            and final["setup_application_pins"] == pins, "Final readback differs from workspace evidence")
    require(final["prior_native_failures"] == [f["retained"] for f in failures],
            "All three historical FAILs must be retained separately from successful native coverage")
    require(final["superseded_native_run"] == superseded["retained"],
            "Cancelled third run must be retained without transfer acceptance")
    focused = final["focused_source_scope"]
    require(focused["historical_diagnostics_only"] is True
            and focused["application_and_focused_sources_unchanged"] is False
            and focused["focused_source"] == INITIAL_I_COMMIT and focused["native_source"] == commit,
            "Focused evidence must remain historical, without whole-application equivalence")
    for failure in failures:
        folder = retained / EVIDENCE / "ci" / failure["directory"]
        for suffix in ("run.json", "jobs.json", "job.log", "artifact.json", "inventory.json"):
            name = failure["prefix"] + "-" + suffix
            require((folder / name).read_bytes() == (root / name).read_bytes(),
                    "Retained failed-run metadata/log differs: " + name)
        for name in ("check.json", failure["receipt"]["transcript"]["file"]):
            require((folder / "catalog-transfer" / name).read_bytes()
                    == (root / failure["prefix"] / "window/catalog-transfer" / name).read_bytes(),
                    "Retained partial receipt or transcript differs")
    for suffix in ("run.json", "jobs.json", "job.log", "artifact.json", "inventory.json"):
        name = "i3-native-" + suffix
        require((retained / EVIDENCE / "ci/superseded" / name).read_bytes() == (root / name).read_bytes(),
                "Retained cancelled-run evidence differs: " + name)
    for name in PARTIAL_REVIEWS:
        require((retained / EVIDENCE / "local" / name).read_bytes() == (root / "i-local" / name).read_bytes(),
                "Retained partial visual finding differs: " + name)
    for relative in (JOURNAL, EVIDENCE + "/local/next-gap-review.md"):
        require((retained / relative).is_file(), "Linked evidence not retained: " + relative)
    for name in app_visual + setup_visual:
        require((retained / EVIDENCE / "visual" / name).read_bytes() == (root / name).read_bytes(),
                "Retained visual report differs: " + name)
    return dict(app=app, setup=setup, commit=commit, setup_commit=setup_commit, native_run=native_run,
                setup_run=setup_run, recount=recount, transfer=summary, oracle=oracle, portable=portable,
                prior_failures=failures, superseded=superseded, focused_source=focused["focused_source"],
                visual_names=app_visual + setup_visual, visual_notes=app_notes + setup_notes)


def number(value):
    return f"{value:,}".replace(",", " ")


def commit_link(commit):
    return f"[`{commit[:7]}`]({GITHUB}/commit/{commit})"


def run_link(label, run):
    return f"[{label} {run['id']}]({run['html_url']})"


def paragraphs(e, prefix):
    t, p, s, r = e["transfer"], e["portable"], e["setup"]["summary"], e["recount"]
    link = lambda title, path: f"[{title}]({prefix}{path})"
    journal = link("блок I: VP-карточка в открытый старый текст", JOURNAL)
    readback = link("Точный readback I", READBACK)
    rust = f"[Rust CI {r['source_run_id']}]({r['source_run_url']})"
    native, setup_run = run_link("native/Portable", e["native_run"]), run_link("setup", e["setup_run"])
    initial, second, fourth = e["prior_failures"]
    partial = second["counts"]
    last_partial = fourth["counts"]
    cancelled = e["superseded"]["run"]
    visuals = ", ".join(link(name, EVIDENCE + "/visual/" + name) for name in e["visual_names"])
    note_lines = [f"{link(name, EVIDENCE + '/visual/' + name)}: {note.replace(chr(10), ' ')}"
                  for name, note in e["visual_notes"]]
    visual_text = (
        f"Два рецензента просмотрели **{len(e['app']['captures'])} PNG приложения и "
        f"{len(e['setup']['captures'])} PNG setup**. Каждый кадр связан с фактическими байтами и SHA-256; "
        f"оба обзора для каждой области завершены без блокирующих замечаний. Покадровые выводы и ограничения: {visuals}."
    )
    if note_lines:
        visual_text += " Дополнительные неблокирующие замечания: " + "; ".join(note_lines) + "."
    return {
        "lead": f"19.12.2026 подтверждён ограниченный программный {journal}. Приложение и Portable — "
                f"{commit_link(e['commit'])}; {rust} и {native} — **SUCCESS** на этом точном исходнике. "
                "Полные Debug/Release пересчитаны отдельно; focused-повторы к ним не прибавлены. "
                f"Focused-запуски `{e['focused_source'][:7]}` сохранены как историческая диагностика. "
                "Полный финальный native workflow заново проверяет settings, text и versions на текущем исходнике.",
        "function": "Подготовленная карточка Virtual Piano входит в уже открытый LegacyTextV1 через явный preview: "
                    "«Заменить текст» или «Добавить к тексту». Preview показывает результирующий текст и предлагаемые "
                    "правила. При добавлении к существующей музыке сохраняются её шаги и паузы; отсутствие timing metadata "
                    "не подставляет defaults. Ручные пометки защищают паузы. Явный перенос создаёт одну составную text+rules "
                    "правку Undo/Redo; Cancel оставляет документ прежним. Команда «Перенести в черновик» повторно проверяет исходный материал, "
                    "его digest/generation, редактор и исходную партию. Перенос не запускает музыку и не заменяет "
                    "последнее корректное исполнение; применение текста к партии остаётся отдельной командой.",
        "native": f"I native: **{t['observations']} наблюдений, {t['commands']} UIA-команд, "
                  f"{t['clean_exits']} штатно завершённых процессов, {t['saved_projects']} сохранённых проектов, "
                  f"{t['captures']} PNG и {t['source_files']} связанных исходников**. Проверены Cancel, Replace/Append, "
                  "manual/current и отсутствие timing metadata, единый Undo/Redo, stale refusal, Save/restart, invalid draft "
                  "с прежним last-good и отсутствие входа для exact MIDI. Native stale-сценарий объединяет потерю material "
                  "owner и изменение правил; изолированный rules-only guard проверен в core. "
                  f"Повторён oracle H: **{e['oracle']['cases']} CLR-векторов**. "
                  "Использованы два собственных HTML fixture и программный вывод CI.",
        "portable": f"{readback} связывает Portable **{number(p['bytes'])} байт**, SHA-256 "
                    f"**`{p['sha256']}`**, **{p['checked_internal_sha256']} внутренних SHA-256** и "
                    f"**{p['rebuilt_identical_members']}/{len(p['files'])} членов** повторной упаковки. "
                    "Тождество внешнего ZIP после перепаковки не заявляется.",
        "setup": f"{setup_run}, исходник {commit_link(e['setup_commit'])}, — **SUCCESS**. "
                 f"A=`{e['setup']['application_pins']['A']['commit'][:7]}` / sequence 10 → "
                 f"B=`{e['commit'][:7]}` / sequence 11 → A; сохранены **{s['profile_files']} файлов во всех "
                 f"{s['profile_snapshots']} снимках** синтетического профиля, включая legacy-timing-settings.v1. "
                 "Явное подтверждение и возврат проверены программно. Откат сохраняет файлы, "
                 "но не добавляет декодирование новых форматов прежнему приложению.",
        "visual": visual_text,
        "failure": f"Первоначальный {run_link('native', initial['run'])} завершился **FAIL** на "
                   f"`{initial['run']['head_sha'][:7]}`: proof ожидал индекс Online Sequencer 5, "
                   "хотя фактический SourceId равен 0. После исправления маршрут явно ждёт переход 0 → 6 "
                   "и точную карточку; сохранение ждёт фактические text/rules/resume в PNPROJ07. "
                   + link("Первый FAIL сохранён", EVIDENCE + "/ci/initial-failure/i1-native-run.json") + ". "
                   f"Второй {run_link('native', second['run'])} завершился **FAIL** на "
                   f"`{second['run']['head_sha'][:7]}` в конце MIDI-проверки: proof искал `studio.catalog` "
                   "сразу после выхода из исходника, пропустив доступный вход `studio.controls`. "
                   f"Частичный receipt сохраняет {partial['observations']} наблюдений, {partial['commands']} UIA-команд "
                   f"({partial['successful_commands']} успешных / {partial['failed_commands']} с отказом), "
                   f"{partial['saved_projects']} проектов, {partial['clean_exits']} штатных завершения и "
                   f"{partial['captures']} PNG. "
                   + link("Второй FAIL сохранён", EVIDENCE + "/ci/second-failure/i2-native-run.json") + ". "
                   "При независимом просмотре его PNG оба рецензента обнаружили скрытую последнюю строку правил. "
                   "Поле увеличено со 116 до 148 px за счёт предпросмотра текста. "
                   + link("Первоначальный визуальный вывод", EVIDENCE + "/local/second-native-root-visual-review.json")
                   + "; " + link("независимый вывод", EVIDENCE + "/local/second-native-visual-review.json")
                   + ". "
                   f"Третий {run_link('native', cancelled)} на `{cancelled['head_sha'][:7]}` отменён "
                   "после независимого обнаружения ещё одной ошибки ожидания: в последних MIDI-наблюдениях "
                   "Source уже закрыт, поэтому metric30 должен быть 0. Его transfer-шаг пропущен; "
                   + link("отменённый прогон сохранён", EVIDENCE + "/ci/superseded/i3-native-run.json") + ". "
                   f"Четвёртый {run_link('native', fourth['run'])} на `{fourth['run']['head_sha'][:7]}` "
                   "завершился третьим **FAIL**, уже на этапе строгого чтения receipt после выполнения runtime: "
                   f"{last_partial['observations']} наблюдений, все {last_partial['successful_commands']} из "
                   f"{last_partial['commands']} UIA-команд успешны, {last_partial['clean_exits']} штатных завершения, "
                   f"{last_partial['files']} файлов, включая {last_partial['saved_projects']} проектов, "
                   f"и {last_partial['captures']} PNG. Reader ошибочно ожидал Edit50004/Value10002; "
                   "реальный Win32 multiline-контрол — Document50030 с Scroll10004/Text10014. "
                   + link("Третий FAIL — четвёртый прогон", EVIDENCE + "/ci/fourth-run-failure/i4-native-run.json")
                   + "; " + link("контрактный обзор", EVIDENCE + "/local/fourth-native-contract-review.json") + ". "
                   "В его частичных кадрах оба рецензента подтвердили видимость последней строки правил: "
                   + link("root-обзор", EVIDENCE + "/local/fourth-native-root-visual-review.json")
                   + "; " + link("независимый обзор", EVIDENCE + "/local/fourth-native-visual-review.json")
                   + ". Все три FAIL и отменённый прогон сохраняют собственные исходники и результаты; "
                   "они не входят в покрытие успешного финального native.",
        "policy": "**Инженерная готовность к единому ручному тесту остаётся около 93%.** Это сопоставимая оценка "
                  "программного объёма, не формальная приёмка. **43 основные строки / 42 действующих маршрута / "
                  "0 полностью принятых**; состояния не повышены. Доказательства I добавлены в "
                  "**T05/T07/T14/T16/T21/T23/T32/T33**. Обычный канал — **UNCONFIGURED**. Физические Windows 10/11, "
                  "игровой ввод, слышимый звук, Narrator/IME и физический DPI, полный пользовательский набор, "
                  "публичная подпись и производственный выпуск остаются открытыми. "
                  "65 активных и 90 удалённых пользовательских записей этим блоком не менялись.",
        "next": "**Следующий функциональный блок:** "
                + link("версионируемый мост старых .NET raw draft", EVIDENCE + "/local/next-gap-review.md")
                + ". Сохранить PIANINO-LEGACY-DRAFT-1 неизменным; отдельный v2 должен переносить notation-only "
                  "LegacyTextV1 и документные CustomizedPauses/manual-биты. Текущая конвертация raw draft "
                  "в StudioV1 этим блоком не заменена.",
    }


def profile_table(e):
    result = ["| Стенд | Профиль | Passed | Failed | Ignored | Группы |",
              "|---|---|---:|---:|---:|---:|"]
    for key, os_name, profile in (("windows_debug", "Windows Server 2022", "Debug"),
                                  ("windows_release", "Windows Server 2022", "Release"),
                                  ("linux_debug", "Ubuntu 24.04", "Debug"),
                                  ("linux_release", "Ubuntu 24.04", "Release")):
        r = e["recount"]["workspace_profiles"][key]
        result.append(f"| {os_name} | {profile} | {r['passed']} | {r['failed']} | {r['ignored']} | {r['groups']} |")
    return "\n".join(result)


def replace_once(text, old, new):
    require(text.count(old) == 1, "Document anchor missing/ambiguous: " + old[:100])
    return text.replace(old, new, 1)


def replace_section(text, start, end, body):
    require(text.count(start) == 1 and text.count(end) == 1, "Document section differs")
    before, remainder = text.split(start, 1)
    old, after = remainder.split(end, 1)
    return before + start + body.strip() + "\n\n" + end + after, old.strip()


def current(e, prefix, keys):
    values = paragraphs(e, prefix)
    return "\n\n".join(values[k] if k != "table" else profile_table(e) for k in keys)


def readme(old, e):
    value, history = replace_section(old, "### Последняя проверенная сборка\n\n",
                                    "### Старый текст, паузы и темп\n",
                                    current(e, "progress/", ("lead", "native", "portable", "setup", "visual", "policy")))
    stale = ("[Следующее направление](progress/studio-3187-20261219-h/next-gap-review.md) — перенос новой "
             "VP-карточки в уже открытый legacy-черновик с защищёнными рекомендациями. Этот workflow и отдельный "
             "мост старых .NET черновиков ещё не подключены.")
    value = replace_once(value, stale, paragraphs(e, "progress/")["next"])
    route = """### Карточка Virtual Piano в старом тексте

1. В открытом редакторе **«Текст с паузами»** нажмите **«Каталог…»**. Откройте вкладку **«Поиск композиций»**, переключите источник на **Virtual Piano**, введите запрос и нажмите **«Найти»**.
2. Выберите карточку, нажмите **«Подготовить»**, затем **«В старый текст…»**. Дождитесь предварительного просмотра.
3. Выберите **«Заменить текст»** или **«Добавить к тексту»**. Просмотрите итоговый текст, предлагаемые правила и пояснения о сохранённых ручных/текущих значениях.
4. **«Перенести в черновик»** вносит одну составную правку текста и правил. **«Отмена»** закрывает preview без изменений. Устаревшее предложение нужно подготовить заново.
5. Общие **Undo/Redo** отменяют и возвращают текст вместе с правилами. **«Сохранить» / «Сохранить как…»** записывают черновик; отдельное **«Применить» в текстовом редакторе** меняет партию. Перенос и сохранение музыку не запускают.

При добавлении к существующей музыке её правила сохраняются. Без timing metadata текущие правила не заменяются; ручные пометки защищены. Вход предназначен для уже открытого LegacyTextV1 и не предлагается для точной MIDI-партии.
"""
    value = replace_once(value, "### Историческая сборка · блок G\n",
                         route + "\n### Историческая сборка · блок H\n\n" + history
                         + "\n\n### Историческая сборка · блок G\n")
    return value


def goal(old, e):
    value, history = replace_section(old, "## Рабочая точка · 19 декабря 2026\n\n", "### История · блок G\n",
                                    current(e, "rust/progress/", ("lead", "function", "native", "portable",
                                                                 "setup", "visual", "policy", "next")))
    history = history.replace("Последняя сверенная программная точка", "На этой исторической точке сверенный блок")
    history = history.replace("Следующий функциональный участок —", "Намеченный после H функциональный участок —")
    return replace_once(value, "### История · блок G\n",
                        "### История · блок H\n\n" + history + "\n\n### История · блок G\n")


def progress(old, e):
    value, history = replace_section(old, "## Сейчас\n\n", "### Предыдущая подтверждённая точка · блок G\n",
                                    current(e, "rust/progress/", ("lead", "table", "function", "native", "portable",
                                                                 "setup", "visual", "failure", "policy", "next")))
    history = history.replace("**Следующий функциональный блок:**", "**План после H (исторический):**")
    return replace_once(value, "### Предыдущая подтверждённая точка · блок G\n",
                        "### Предыдущая подтверждённая точка · блок H\n\n" + history
                        + "\n\n### Предыдущая подтверждённая точка · блок G\n")


def matrix_status(text):
    return {m[1]: m[2].strip() for line in text.splitlines()
            if (m := re.match(r"^\| (T\d{2}) \| [^|]+ \| ([^|]+) \|", line))}


def acceptance(old, e):
    p = paragraphs(e, "")
    value, history = replace_section(old, "# Сквозная приёмка 3.18.7 на Rust\n\n", "### История подтверждений\n",
                                    "\n\n".join(p[k] for k in ("lead", "native", "portable", "setup", "visual", "policy", "next")))
    history = history.replace("**Блок H подтверждён 19.12:**", "**Исторический блок H · подтверждён 19.12:**")
    history = history.replace("[Следующий блок]", "[План после H]")
    value = replace_once(value, "### История подтверждений\n",
                         "### История подтверждений\n\n" + history + "\n")
    value = replace_once(value,
        "Каталоговый compound import и старый .NET DraftEnvelope bridge остаются отдельными; полная редакторская/IME-приёмка не повышена.",
        "Каталоговый перенос с составной правкой дополнен блоком I; старый .NET DraftEnvelope bridge и полная редакторская/IME-приёмка остаются открытыми.")
    value = replace_once(value,
        "Автоматическое применение каталоговых рекомендаций ещё не подключено; остальные параметры и полная совместимость открыты.",
        "Явный перенос каталоговых рекомендаций дополнен блоком I; остальные параметры и полная совместимость открыты.")
    t = e["transfer"]
    additions = {
        "T05": "Перенесённые текст/rules/manual-биты сохранены в существующем PNPROJ07; независимое чтение подтверждает original, last-good, Save/restart и invalid draft. Форматы PNPROJ07/08 введены в H и в I не менялись.",
        "T07": f"Preview Replace/Append, Cancel, одна text+rules правка Undo/Redo, отказ устаревшему предложению и Save/restart проверены: {t['observations']} наблюдений, {t['commands']} UIA-команд, {t['clean_exits']} процесса. Ошибочный прежний текст может быть заменён с сохранением в Undo; Append проверяет объединённый результат.",
        "T14": "Доступные входы каталога и выбор строки проверены через UIA. Native preview и его контролы связаны с реальными HWND/PID; UIA node snapshots сохранены для текстового Document 1303 и кнопки переноса 1305. Визуальные обзоры привязаны к точным PNG. Полные HUD, Narrator и физический DPI остаются открытыми.",
        "T16": "Подготовленная VP-карточка переносится в открытый LegacyTextV1 после явного preview; worker проверяет HTML/snapshot, requested URL и digest, явный перенос — generation и состояния редактора/партии. Проверены два собственных HTML fixture; живые провайдеры и полный сетевой маршрут не приняты.",
        "T21": "Каталоговые рекомендации показываются в preview и применяются только явным переносом. Manual/current защищены; Append к существующей музыке и отсутствие timing metadata сохраняют правила. Глобальный флажок H и его сохранённые байты не изменяются карточкой.",
        "T23": p["setup"] + " " + p["portable"] + " Обычный канал остаётся UNCONFIGURED, производственный выпуск и публичная подпись не приняты.",
        "T32": "Original, редактируемый текст и active разделены; каталоговая операция объединяет текст/rules в одном Undo и не запускает музыку. Отмена или отказ устаревшему предложению не меняют документ. Native stale объединяет потерю material owner и изменение правил; rules-only guard отдельно проверен core-тестом.",
        "T33": f"Добавлены доступный каталоговый маршрут и native Neon-preview Replace/Append. Два рецензента просмотрели {len(e['app']['captures'])} PNG приложения и {len(e['setup']['captures'])} PNG setup; точные замечания сохранены в SHA-связанных visual reports. Narrator/IME, физический DPI и старый .NET TextRange-мост остаются открытыми.",
    }
    found = set()
    lines = []
    for line in value.splitlines(keepends=True):
        match = re.match(r"^(\| (T\d{2}) \| [^|]+ \| [^|]+ \| )", line)
        if match and match[2] in additions:
            key = match[2]
            require(key not in found, "Duplicate matrix row: " + key)
            found.add(key)
            line = match[1] + f"[19.12 · блок I]({JOURNAL}): " + additions[key] + " Предыдущие доказательства: " + line[len(match[1]):]
        lines.append(line)
    require(found == set(T_ROWS), "Missing required T row")
    result = "".join(lines)
    require(matrix_status(result) == matrix_status(old) and len(matrix_status(result)) == 43,
            "Formal acceptance states changed")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    parser.add_argument("--repo", type=Path)
    parser.add_argument("--write", action="store_true", help="Write only after all guards and rendering have passed")
    args = parser.parse_args()
    root = args.root.resolve()
    repo = (args.repo or root / "Pianino-Autoplay").resolve()
    e = evidence(root, repo)
    originals = {name: (repo / name).read_bytes() for name in DOCUMENTS}
    renderers = (readme, goal, progress, acceptance)
    rendered = {name: render(originals[name].decode("utf-8"), e).encode("utf-8")
                for name, render in zip(DOCUMENTS, renderers)}
    for name, data in rendered.items():
        require(data != originals[name] and b"UNCONFIGURED" in data and b"93%" in data,
                "Expected document update/scope is missing: " + name)
        require((repo / name).read_bytes() == originals[name], "Document changed during preparation: " + name)
    summary = dict(application_commit=e["commit"], setup_commit=e["setup_commit"],
                   rust_run=e["recount"]["source_run_id"], native_run=e["native_run"]["id"],
                   setup_run=e["setup_run"]["id"], write=args.write, files=[])
    for name, data in rendered.items():
        if args.write:
            (repo / name).write_bytes(data)
        summary["files"].append(dict(file=name, before_sha256=hashlib.sha256(originals[name]).hexdigest(),
                                    after_sha256=hashlib.sha256(data).hexdigest(), bytes=len(data)))
    print(json.dumps(summary, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
