"""Retain verified block-J evidence. No PE/compiler/tests; preserve local proof."""
import argparse
import importlib
import json
from pathlib import Path
import subprocess
import sys
import zipfile

from j_artifact_readback import COMMIT, RUN_ID, trusted_primitives
from j_setup_readback import checked_setup_pins

PACKAGE = "studio-3187-20261219-j"
REPORT = "Studio-3187-20261219-J-READBACK.json"
COUNTERS = ("groups", "passed", "failed", "ignored", "measured", "filtered_out")
PROFILES = ("windows_debug", "windows_release", "linux_debug", "linux_release")
HELPERS = ("j_artifact_readback.py", "j_setup_readback.py", "j_prepare_setup.py",
           "j_finalize_evidence.py", "j_update_documents.py")


def load(path):
    return json.loads(path.read_bytes())


def run(args):
    root, repo = args.root.resolve(), args.repo.resolve()
    progress = repo / "rust/progress"
    destination, report_path = progress / PACKAGE, progress / REPORT
    assert destination.is_dir() and not destination.is_symlink(), "frozen local evidence required"
    assert not report_path.exists(), "final J readback already exists"
    assert "* -text" in (destination / ".gitattributes").read_text()
    assert (destination / "next-gap-review.md").is_file()
    existing = {p.relative_to(destination).as_posix(): p.read_bytes()
                for p in destination.rglob("*") if p.is_file()}
    app, setup = load(root / "j-application-readback.json"), load(root / "j-setup-readback.json")
    assert app["schema"] == "pianino.studio3187.block-j-application-readback.v1"
    assert setup["schema"] == "pianino.studio3187.block-j-setup-readback.v1"
    assert app["passed"] is True and setup["passed"] is True and app["source_commit"] == COMMIT
    setup_commit = setup["setup_commit"]
    primitives, shared_helper = trusted_primitives(repo, setup_commit)
    descriptor = lambda p, base=root: primitives.record(p, p.relative_to(base).as_posix())
    native = primitives.completed_workflow(load(root / "j-native-run.json"), load(root / "j-native-jobs.json"), COMMIT, "native")
    setup_run = primitives.completed_workflow(load(root / "j-setup-run.json"), load(root / "j-setup-jobs.json"), setup_commit, "setup")
    assert native["run_id"] == RUN_ID and app["workflow"] == native and setup["workflow"] == setup_run
    assert setup["verified_application_run"] == native
    artifacts = {}
    for label, kind, workflow, name in (
        ("j-native", "native", native, "j-native-proof.zip"),
        ("j-setup", "setup", setup_run, "j-setup.zip"),
        ("j-setup-kit", "setup-kit", setup_run, "j-setup-kit.zip"),
    ):
        bound = primitives.artifact_binding(load(root / (label + "-artifact.json")), workflow, kind)
        actual = primitives.record(root / name)
        assert actual["bytes"] == bound["size_in_bytes"] and "sha256:" + actual["sha256"] == bound["digest"], "artifact bytes differ: " + name
        artifacts[label] = bound
    assert app["artifact"] == artifacts["j-native"] and setup["artifact"] == artifacts["j-setup"]
    assert setup["ordinary_kit"]["artifact"] == artifacts["j-setup-kit"]
    assert primitives.record(root / "j-native-proof.zip") == app["artifact_archive"]
    assert primitives.record(root / "j-setup.zip") == setup["artifact_archive"]
    assert primitives.record(root / "j-setup-kit.zip") == setup["ordinary_kit"]["archive"]
    assert primitives.record(root / "j-application-readback.json") == setup["application_readback"]
    pins_path = repo / "Release3187Package/rust_setup_inputs.json"
    exact_pins = subprocess.check_output(["git", "show", setup_commit + ":Release3187Package/rust_setup_inputs.json"], cwd=repo)
    assert pins_path.read_bytes() == exact_pins, "current setup pins differ from tested source"
    slots = json.loads(exact_pins)["slots"]
    checked_setup_pins(slots, app, native)
    assert slots == setup["application_pins"]
    assert setup["summary"]["application_commits"] == {slot: slots[slot]["commit"] for slot in "AB"}
    assert setup["summary"]["profile_files"] == 7 and setup["summary"]["profile_snapshots"] == 8
    for item in (app, setup):
        assert item["artifact_programs_executed"] is False and item["release_accepted"] is False
    assert not app["visual_scope"]["production_ui_paths_changed"]
    assert app["visual_scope"]["new_gui_path_exercised"] is False
    assert setup["new_gui_path_exercised"] is False and setup["new_manual_screenshot_review"] is False
    assert setup["ordinary_channel_configured"] is False and setup["publisher_trust"] is False

    # Re-read exact Git-bound Python before importing the independent J reader.
    primitives.trusted_python_sources(repo, COMMIT)
    sys.path.insert(0, str(repo / "rust/baseline/tools"))
    bridge_reader = importlib.import_module("draft_bridge_v2")
    native_root = root / "j-native"
    bridge = bridge_reader.readback(native_root / "draft-bridge-v2", expected_commit=COMMIT)
    assert bridge == app["draft_bridge_v2"]["summary"]
    bridge_proof = load(native_root / "draft-bridge-v2/proof.json")
    for row in bridge_proof["source_files"]:
        exact = subprocess.check_output(["git", "show", COMMIT + ":" + row["file"]], cwd=repo)
        assert primitives.checked_file(repo, row) == exact, "J verification source differs from Git"
    setup_sources = []
    for row in setup["frozen_sources"]:
        name = row["path"]
        assert row["file"] == "source/" + name
        exact = subprocess.check_output(["git", "show", setup_commit + ":" + name], cwd=repo)
        assert primitives.checked_file(repo, dict(row, file=name)) == exact
        assert primitives.checked_file(root / "j-setup/proof", row) == exact
        setup_sources.append(dict(path=name, bytes=len(exact), sha256=primitives.sha(exact)))
    assert setup_sources == setup["source_git_manifest"]
    profile = load(native_root / "profile-disk.json")
    assert profile["commit"] == COMMIT and profile["passed"] is True
    assert profile["draft_bridge_v2"] == app["draft_bridge_v2"]["profile_disk_linkage"]
    assert profile["draft_bridge_v2"]["sha256"] == bridge["proof_sha256"]
    assert bridge["calls"] == 47 and bridge["retained_files"] == 130
    portable = app["portable"]
    portable_path = native_root / portable["file"]
    primitives.checked_file(native_root, portable)
    assert portable["checked_internal_sha256"] == 7 and portable["rebuilt_identical_members"] == 8
    with zipfile.ZipFile(root / "j-native-proof.zip") as outer:
        assert outer.read(portable["file"]) == portable_path.read_bytes(), "Portable differs from original Actions ZIP"
    with zipfile.ZipFile(portable_path) as archive:
        assert archive.namelist() == [row["file"] for row in portable["files"]]
        for row in portable["files"]:
            raw = archive.read(row["file"])
            assert len(raw) == row["bytes"] and primitives.sha(raw) == row["sha256"]
            assert raw == (root / "j-native-portable-members" / row["file"]).read_bytes()
        worker = archive.read("pianino-profile.exe")
    assert len(worker) == bridge_proof["binary_bytes"] and primitives.sha(worker) == bridge_proof["binary_sha256"]
    assert setup["ordinary_kit"]["checked_internal_sha256"] == 3 and setup["ordinary_kit"]["ordinary_helper_identical"] is True
    for row in setup["ordinary_kit"]["files"]:
        primitives.checked_file(root / "j-setup-kit", row)

    # Actual recount contract: run_id/attempt/url, not source_run_* fields.
    ci_root = root / "j-ci"
    recount = load(ci_root / "rust-ci-recount.json")
    assert recount["schema"] == "pianino.rust-ci.workspace-recount.v1" and recount["passed"] is True
    assert recount["source_commit"] == COMMIT and recount["status"] == "completed" and recount["conclusion"] == "success"
    for row in [*recount["raw_logs"], *recount["raw_metadata"], recount["recount_script"]]:
        primitives.checked_file(ci_root, row)
    primitives.WORKFLOWS["rust"] = (".github/workflows/pianino-rust3187.yml",
        ("rust (windows-2022)", "rust (ubuntu-24.04)", "format", "numeric-review"))
    development = primitives.completed_workflow(load(ci_root / f"run-{recount['run_id']}.json"),
        load(ci_root / f"jobs-{recount['run_id']}.json"), COMMIT, "rust")
    assert development["run_id"] == recount["run_id"] and development["attempt"] == recount["attempt"] and development["url"] == recount["url"]
    assert [{key: row[key] for key in ("id", "name", "status", "conclusion", "run_id", "head_sha", "run_attempt")}
            for row in recount["jobs"]] == development["jobs"]
    assert recount["contract"]["focused_probes_included"] is False and recount["contract"]["execution_started"] is False
    assert set(recount["workspace_profiles"]) == set(PROFILES)
    profiles = {key: {field: recount["workspace_profiles"][key][field] for field in COUNTERS} for key in PROFILES}
    assert all(value["failed"] == 0 and value["groups"] > 0 and value["passed"] > 0
               and all(type(n) is int and n >= 0 for n in value.values()) for value in profiles.values())

    local = load(destination / "local-validation.json")
    assert local["passed"] is True and local["rust_core"] == dict(passed=10, failed=0)
    assert local["rust_integration"] == dict(passed=4, failed=0)
    assert local["cli"]["calls"] == 47 and local["cli"]["reader_controls"] == 4
    for row in local["files"]:
        primitives.checked_file(destination, row)
    golden, golden_provenance = bridge_reader.fixture()
    assert len(golden_provenance["files"]) == 6 and sum(row["bytes"] for row in golden_provenance["files"]) == 4809
    for name in HELPERS:
        assert (root / name).is_file() and not (root / name).is_symlink(), "missing helper: " + name

    # Bind every selected extracted evidence byte back to the checked inventory.
    extracted = []
    for directory, item in ((native_root, app["artifact_inventory"]),
                            (root / "j-setup", setup["artifact_inventory"]),
                            (root / "j-setup-kit", setup["ordinary_kit"]["inventory"])):
        inventory = json.loads(primitives.checked_file(root, item))
        assert inventory["api_matched"] is True
        members = {row["file"]: row for row in inventory["members"]}
        assert len(members) == len(inventory["members"])
        extracted.append((directory, members))

    # Build the complete copy plan first. Existing bytes are never replaced.
    copies = {}

    def select(source, relative):
        assert source.is_file() and not source.is_symlink(), "plain evidence file required: " + str(source)
        assert source.suffix.lower() not in (".exe", ".dll", ".zip"), "programs/payloads remain in Actions"
        assert source.stat().st_size <= 8 * 1024 * 1024, "unexpected large evidence file"
        for directory, members in extracted:
            if source.is_relative_to(directory):
                member = source.relative_to(directory).as_posix()
                primitives.checked_file(directory, members[member])
        target = destination / relative
        target.resolve().relative_to(destination.resolve())
        if target.exists():
            assert target.is_file() and not target.is_symlink() and target.read_bytes() == source.read_bytes(), "frozen evidence differs: " + relative
        if relative in copies:
            assert copies[relative].read_bytes() == source.read_bytes(), "copy plan collision"
        copies[relative] = source

    for name in ("j-application-readback.json", "j-setup-readback.json"):
        select(root / name, name)
    for name in ("j-native-run.json", "j-native-jobs.json", "j-native-artifact.json",
                 "j-setup-run.json", "j-setup-jobs.json", "j-setup-artifact.json", "j-setup-kit-artifact.json"):
        select(root / name, "ci/" + name)
    for item in (app["artifact_inventory"], app["mechanical_log"], setup["artifact_inventory"], setup["ordinary_kit"]["inventory"]):
        primitives.checked_file(root, item)
        select(root / item["file"], "ci/" + item["file"])
    for source in sorted(root.glob("j-*job*.log")):
        select(source, "ci/" + source.name)
    for source in sorted(ci_root.rglob("*")):
        if source.is_file() and "__pycache__" not in source.parts and source.suffix in (".json", ".log", ".py", ".md"):
            select(source, "ci/rust/" + source.relative_to(ci_root).as_posix())
    bridge_root = native_root / "draft-bridge-v2"
    for source in sorted(bridge_root.rglob("*")):
        if source.is_file():
            select(source, "native/draft-bridge-v2/" + source.relative_to(bridge_root).as_posix())
    for name in ("profile-disk.json", "legacy-timing-oracle.json"):
        select(native_root / name, "native/" + name)
    for name in ("README_RU.txt", "build.json", "SHA256SUMS.txt"):
        select(root / "j-native-portable-members" / name, "native/portable-metadata/" + name)
    setup_root = root / "j-setup/proof"
    setup_folders = {"profiles", "states", "raw", "logs", "ui", "signatures", "retained-packages"}
    for source in sorted(setup_root.rglob("*")):
        relative = source.relative_to(setup_root)
        if source.is_file() and source.suffix.lower() not in (".exe", ".dll", ".zip"):
            if len(relative.parts) == 1 or relative.parts[0] in setup_folders:
                select(source, "setup/proof/" + relative.as_posix())
    for name in ("README_RU.md", "build.json", "SHA256SUMS.txt"):
        select(root / "j-setup-kit" / name, "setup/ordinary-kit-metadata/" + name)
    for name in HELPERS:
        select(root / name, "ledger/" + name)
    select(root / "j-artifact-space.json", "local/j-artifact-space.json")
    for source in sorted(root.glob("j-*readback*.log")):
        select(source, "ci/" + source.name)
    for name in ("j-setup-input-readback.json", "j-setup-pin-readback.json", "j-native-artifact-readback-run.json"):
        if (root / name).exists():
            select(root / name, "ci/" + name)

    readme = """# Block J — проверенные доказательства

Сохранены локальные проверки versioned draft bridge, Windows CLI v2, неизменный
побайтовый эталон v1, API metadata и сырые журналы Actions, отдельный пересчёт Rust
Debug/Release, Portable readback и проверка setup I → J → I.

Каталог `native/draft-bridge-v2` содержит доказательства 47 фактических CLI-вызовов:
JSON, PN07/LRT1, manifests и отказы на неподходящих или изменённых входах. Это
синтетические CLI-проверки. Нового GUI-пути J, физических аудио/ввода/игры и новой
ручной визуальной приёмки этот пакет не подтверждает. Существующие Windows gates
повторены; production UI не менялся.

Setup проверяет 7 файлов профиля в 8 snapshots. Обычный канал setup остаётся
UNCONFIGURED; доверие издателя и релизная приёмка не заявлены. Исходные ZIP/EXE/DLL
остаются в связанных артефактах Actions; здесь сохранены проверенные отчёты,
метаданные, контрольные суммы и малые воспроизводимые доказательства.

В `ledger` сохранены скрипты с аргументами путей входных данных и checkout.
Общие readback primitives читаются из проверенного Git-файла ledger блока I в том
же checkout. `.gitattributes` сохраняет точные байты. Общий J-READBACK содержит
дескриптор каждого сохранённого файла. Полная формальная приёмка ТЗ остаётся открыта.
""".encode("utf-8")
    readme_path = destination / "README.md"
    if readme_path.exists():
        assert readme_path.is_file() and not readme_path.is_symlink() and readme_path.read_bytes() == readme

    # All source/run/receipt/digest and collision checks precede the first write.
    for relative, source in copies.items():
        target = destination / relative
        if not target.exists():
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("xb") as stream:
                stream.write(source.read_bytes())
        assert target.read_bytes() == source.read_bytes()
    if not readme_path.exists():
        with readme_path.open("xb") as stream:
            stream.write(readme)
    assert all((destination / name).read_bytes() == raw for name, raw in existing.items()), "frozen local evidence changed"
    retained = [descriptor(p, progress) for p in sorted(destination.rglob("*")) if p.is_file()]
    report = dict(
        schema="pianino.studio3187.block-j-readback.v1", date="2026-12-19",
        branch="implementation/neon-studio-20261207", passed=True,
        application_source=COMMIT, setup_source=setup_commit, rust_ci_source=recount["source_commit"],
        workflow_runs=dict(native_portable=native, setup=setup_run, rust_workspace=development),
        artifacts=artifacts, portable=portable, rust_workspace_profiles=profiles,
        focused_test_summaries_added_to_workspace_totals=False,
        draft_bridge_v2=app["draft_bridge_v2"]["summary"], native_bridge=app["draft_bridge_v2"],
        local_checks=dict(core=10, integration=4, cli_calls=47, reader_negative_controls=4,
                          v1_golden_files=6, v1_golden_bytes=4809, v1_byte_equivalent=True),
        setup=setup["summary"], setup_application_pins=setup["application_pins"],
        setup_ordinary_kit=setup["ordinary_kit"], visual_scope=app["visual_scope"],
        shared_readback_primitives=shared_helper,
        scope=dict(physical_windows10_checked=False, physical_audio=False, physical_game=False,
                   user_playlist_used=False, downloaded_pe_executed_locally=False,
                   ordinary_channel_configured=False, publisher_trust=False,
                   public_release=False, release_accepted=False,
                   new_gui_path_exercised=False, new_manual_screenshot_review=False,
                   engineering_estimate_percent=93, formal_main_rows=43,
                   formal_active_routes=42, formally_accepted_rows=0),
        next_block_review=PACKAGE + "/next-gap-review.md", retained_evidence=retained,
    )
    with report_path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(report, stream, ensure_ascii=False, indent=2)
        stream.write("\n")
    print(json.dumps(dict(passed=True, retained_files=len(retained),
        retained_bytes=sum(row["bytes"] for row in retained), preserved_existing_files=len(existing),
        report=REPORT), ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", required=True, type=Path)
    parser.add_argument("--repo", required=True, type=Path)
    run(parser.parse_args())
