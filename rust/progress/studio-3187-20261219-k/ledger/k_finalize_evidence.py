"""Join completed K readbacks and retained evidence; never run artifact programs."""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PurePosixPath
import re
import subprocess

from k_stock_readback import verify as verify_stock


PACKAGE = "studio-3187-20261219-k"
REPOSITORY = "joker1228550/Pianino-Autoplay"
BRANCH = "implementation/neon-studio-20261207"
URL = "https://github.com/" + REPOSITORY
COUNTERS = ("groups", "passed", "failed", "ignored", "measured", "filtered_out")
PROFILES = ("windows_debug", "windows_release", "linux_debug", "linux_release")
WORKFLOWS = {
    "native": (".github/workflows/pianino-rust3187-reference.yml", ("verify",)),
    "rust": (".github/workflows/pianino-rust3187.yml",
             ("rust (windows-2022)", "rust (ubuntu-24.04)", "format", "numeric-review")),
    "focused": (".github/workflows/pianino-draft-transfer-focused.yml", ("focused",)),
    "setup": (".github/workflows/pianino-rust-setup.yml", ("windows", "readback")),
}
ARTIFACT_NAMES = {
    "native": "windows-piano-proof", "focused": "pianino-draft-transfer-focused",
    "setup": "pianino-rust-setup-proof", "setup-kit": "Pianino_Studio_Setup_UNCONFIGURED",
}
JOB_KEYS = ("id", "name", "status", "conclusion", "run_id", "head_sha", "run_attempt")
PORTABLE_FILES = [
    "Pianino_Studio.exe", "bank.bin", "WebView2Loader.dll", "README_RU.txt",
    "build.json", "pianino-profile.exe", "THIRD_PARTY_NOTICES.txt", "SHA256SUMS.txt",
]
KIT_FILES = {"Pianino_Studio_Setup.exe", "README_RU.md", "build.json", "SHA256SUMS.txt"}
VERIFIED_J_PIN = dict(
    commit="2e48f6d96146f41fd4c9d7435051c623a3ed5b9b",
    portable_sha256="622cd9228d04cc6e21125c185e620a0ad05daba62297c3be8e87106785d96198",
    run_id=50532793264, run_attempt=1, sequence=12,
)


def require(value, reason):
    if not value:
        raise ValueError(reason)


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate JSON field: " + key)
        result[key] = value
    return result


def invalid_constant(value):
    raise ValueError("non-finite JSON constant: " + value)


def parse(raw):
    return json.loads(raw, object_pairs_hook=unique_object, parse_constant=invalid_constant)


def load(path):
    require(path.is_file() and not path.is_symlink(), "plain input file required: " + str(path))
    return parse(path.read_bytes())


def identity(value, size=64):
    require(isinstance(value, str) and re.fullmatch("[0-9a-f]{" + str(size) + "}", value), "invalid identity")
    return value


def integer(value, minimum=0):
    require(type(value) is int and minimum <= value < 2**64, "invalid integer counter")
    return value


def relative_name(value):
    require(isinstance(value, str) and value and "\\" not in value and ":" not in value, "invalid evidence path")
    path = PurePosixPath(value)
    require(path.parts and not path.is_absolute() and path.as_posix() == value and ".." not in path.parts, "unsafe evidence path")
    return path


def descriptor(path, name=None):
    require(path.is_file() and not path.is_symlink(), "plain evidence file required: " + str(path))
    raw = path.read_bytes()
    return dict(file=name or path.name, bytes=len(raw), sha256=sha256(raw).hexdigest())


def signature(row):
    relative_name(row["file"])
    integer(row["bytes"])
    identity(row["sha256"])
    return {key: row[key] for key in ("file", "bytes", "sha256")}


def checked_file(folder, row):
    expected = signature(row)
    relative = relative_name(row["file"])
    path = folder.joinpath(*relative.parts)
    require(not folder.is_symlink() and not any(folder.joinpath(*relative.parts[:i]).is_symlink()
            for i in range(1, len(relative.parts) + 1)), "symlink in evidence path")
    path.resolve(strict=True).relative_to(folder.resolve(strict=True))
    require(descriptor(path, row["file"]) == expected, "evidence bytes differ: " + row["file"])
    return path.read_bytes()


def git_bytes(repo, commit, name):
    identity(commit, 40)
    relative_name(name)
    return subprocess.check_output(["git", "show", commit + ":" + name], cwd=repo)


def source_rows(repo, commit, rows):
    require(isinstance(rows, list) and rows, "source descriptors absent")
    require(len({row["file"] for row in rows}) == len(rows), "duplicate source descriptor")
    for row in rows:
        require(checked_file(repo, row) == git_bytes(repo, commit, row["file"]), "source differs from tested Git commit")


def workflow(value, commit, kind):
    path, names = WORKFLOWS[kind]
    identity(commit, 40)
    integer(value["run_id"], 1)
    integer(value["attempt"], 1)
    integer(value["repository_id"], 1)
    require(value["source_commit"] == commit and value["workflow_path"] == path, "workflow source/path differs: " + kind)
    require(value["head_branch"] == BRANCH and value["conclusion"] == "success", "workflow not successful on expected branch")
    require(value.get("status", "completed") == "completed", "workflow still pending")
    require(value["url"] == URL + "/actions/runs/" + str(value["run_id"]), "workflow URL differs")
    jobs = value["jobs"]
    require(isinstance(jobs, list) and sorted(row["name"] for row in jobs) == sorted(names), "workflow job coverage differs")
    require(len({row["id"] for row in jobs}) == len(jobs), "duplicate workflow job")
    for row in jobs:
        integer(row["id"], 1)
        integer(row["run_attempt"], 1)
        require(row["run_id"] == value["run_id"] and row["run_attempt"] == value["attempt"]
                and row["head_sha"] == commit, "job belongs to another run/source")
        require(row["status"] == "completed" and row["conclusion"] == "success", "workflow job did not pass")
    return value


def artifact(meta, owner, kind, archive=None):
    integer(meta["id"], 1)
    integer(meta["size_in_bytes"], 1)
    require(meta["name"] == f"{ARTIFACT_NAMES[kind]}-{owner['run_id']}-{owner['attempt']}", "artifact name/attempt differs")
    require(isinstance(meta["digest"], str) and meta["digest"].startswith("sha256:"), "artifact digest missing")
    identity(meta["digest"][7:])
    bound = meta["workflow_run"]
    require(bound["id"] == owner["run_id"] and bound["head_sha"] == owner["source_commit"]
            and bound["head_branch"] == BRANCH, "artifact source/run differs")
    require(bound["repository_id"] == bound["head_repository_id"] == owner["repository_id"], "artifact repository differs")
    if archive is not None:
        signature(archive)
        require(archive["bytes"] == meta["size_in_bytes"] and "sha256:" + archive["sha256"] == meta["digest"],
                "artifact archive descriptor differs from API")
    return meta


def rust_profiles(path, package, commit):
    recount = load(path)
    require(recount["schema"] == "pianino.rust-ci.workspace-recount.v1" and recount["passed"] is True, "successful Rust recount required")
    require(recount["source_commit"] == commit and recount["repository"] == REPOSITORY
            and recount["branch"] == BRANCH, "Rust recount source differs")
    require(recount["status"] == "completed" and recount["conclusion"] == "success", "Rust workflow still pending or failed")
    integer(recount["run_id"], 1)
    integer(recount["attempt"], 1)
    raw = recount["raw_metadata"]
    names = [f"run-{recount['run_id']}.json", f"jobs-{recount['run_id']}.json"]
    require([row["file"] for row in raw] == names, "Rust raw API coverage differs")
    run, jobs = [parse(checked_file(path.parent, row)) for row in raw]
    require(run["repository"]["full_name"] == REPOSITORY and run["status"] == "completed"
            and run["conclusion"] == "success", "Rust raw run not successful")
    require(jobs["total_count"] == len(jobs["jobs"]), "incomplete Rust raw jobs page")
    normalized = dict(run_id=run["id"], source_commit=run["head_sha"], attempt=run["run_attempt"],
        workflow_path=run["path"], repository_id=run["repository"]["id"], head_branch=run["head_branch"],
        url=run["html_url"], conclusion=run["conclusion"],
        jobs=[{key: row[key] for key in JOB_KEYS} for row in jobs["jobs"]])
    workflow(normalized, commit, "rust")
    require(all(normalized[key] == recount[key] for key in ("run_id", "attempt", "url")), "Rust recount run binding differs")
    require([{key: row[key] for key in JOB_KEYS} for row in recount["jobs"]] == normalized["jobs"], "Rust recount jobs differ from API")
    require(recount["contract"]["focused_probes_included"] is False and recount["contract"]["execution_started"] is False,
            "focused/executed results must not enter workspace totals")
    logs = recount["raw_logs"]
    require(len(logs) == len(normalized["jobs"]) and len({row["file"] for row in logs}) == len(logs), "Rust raw log coverage differs")
    for row in logs:
        checked_file(path.parent, row)
    checked_file(package, recount["recount_script"])
    require(set(recount["workspace_profiles"]) == set(PROFILES), "four separate workspace profiles required")
    by_job = {row["name"]: row for row in jobs["jobs"]}
    log_names = {row["file"] for row in logs}
    profiles = {}
    for name in PROFILES:
        row = recount["workspace_profiles"][name]
        totals = {key: integer(row[key]) for key in COUNTERS}
        groups = row["group_results"]
        require(isinstance(groups, list) and totals["groups"] == len(groups) > 0, "workspace group count differs")
        for key in COUNTERS[1:]:
            require(sum(integer(group[key]) for group in groups) == totals[key], "workspace totals differ from groups")
        require(totals["passed"] > 0 and totals["failed"] == totals["filtered_out"] == 0, "workspace failed or filtered")
        platform, profile = name.split("_")
        job_name = "rust (windows-2022)" if platform == "windows" else "rust (ubuntu-24.04)"
        job = by_job[job_name]
        step_name = "Run unit, integration and doc tests" if profile == "debug" else "Build independent release profile"
        steps = [step for step in job["steps"] if step["name"] == step_name]
        require(len(steps) == 1 and steps[0]["status"] == "completed" and steps[0]["conclusion"] == "success", "workspace step incomplete")
        require(row["job_name"] == job_name and row["job_id"] == job["id"] and row["step_name"] == step_name, "workspace owner differs")
        command = "cargo test --workspace --frozen" if profile == "debug" else "cargo test --workspace --release --frozen"
        require(row["command"] == command and row["section"] == "matrix-" + profile + ".csv", "focused command counted as workspace")
        require(row["log"] in log_names and str(job["id"]) in row["log"], "workspace log owner differs")
        profiles[name] = totals
    return recount, normalized, profiles


def native_summary(value, commit):
    require(value["native_passed"] is True and value["commit"] == commit, "native transfer did not pass on selected source")
    for key in ("exe_sha256", "worker_sha256", "bank_sha256", "receipt_sha256"):
        identity(value[key])
    for key in ("observations", "commands", "clean_exits", "archives", "screenshots", "retained_files"):
        integer(value[key], 1)
    require(value["screenshots"] == 6, "six current-route captures required")
    for key in ("physical_input", "physical_sound", "physical_game", "production_acceptance"):
        require(value[key] is False, "native transfer escalates acceptance scope")


def visual_review(path, reviewer, app, package):
    value = load(path)
    require(value["schema"] == "pianino.studio3187.block-k-visual-review.v1", "K visual review schema required")
    require(value["source_commit"] == app["source_commit"] and value["scope"] == "application"
            and value["reviewer"] == reviewer, "visual source/scope/reviewer differs")
    require(value["passed"] is True and value["blocking_findings"] == [], "visual review unresolved")
    names = app["visual_scope"]["new_gui_capture_files"]
    require(isinstance(names, list) and len(names) == len(set(names)) == 6, "six unique application capture names required")
    require(app["visual_scope"]["new_gui_capture_count"] == 6, "application capture count differs")
    require(len({row["file"] for row in app["captures"]}) == len(app["captures"]), "duplicate application capture")
    current = [row for row in app["captures"] if row["section"] == "draft_transfer"]
    require(len(current) == 6 and {row["file"] for row in current} == set(names), "application capture inventory differs")
    expected = {row["file"]: signature(row) for row in current}
    rows = value["captures"]
    require(isinstance(rows, list) and len(rows) == 6 and {row["file"] for row in rows} == set(names), "visual review coverage differs")
    reviewed = {}
    for row in rows:
        require(signature(row) == expected[row["file"]] and row["reviewed"] is True, "visual capture digest/review differs")
        notes = row["notes"]
        require(isinstance(notes, str) or isinstance(notes, list) and all(isinstance(note, str) for note in notes), "visual notes must be text")
        checked_file(package / "native", row)
        reviewed[row["file"]] = row
    return reviewed


def run(args):
    repo = args.repo.resolve(strict=True)
    progress, package = repo / "rust/progress", repo / "rust/progress" / PACKAGE
    require(package.is_dir() and not package.is_symlink(), "retained K directory required")
    require(not args.output.exists() and not args.output.is_symlink(), "final readback already exists")
    require("* -text" in (package / ".gitattributes").read_text(), "byte-preserving attributes required")
    require((package / "README.md").is_file() and (package / "next-gap-review.md").is_file(), "final README and next-block review required")
    app, setup, focused = [load(path) for path in (args.application_report, args.setup_report, args.focused_report)]
    for value, suffix in ((app, "application"), (setup, "setup"), (focused, "focused")):
        require(value["schema"] == "pianino.studio3187.block-k-" + suffix + "-readback.v1"
                and value["passed"] is True, "successful K " + suffix + " readback required")
    commit, setup_commit = identity(app["source_commit"], 40), identity(setup["setup_commit"], 40)
    require(commit != setup_commit and focused["source_commit"] == commit, "application/setup/focused source binding differs")
    native = workflow(app["workflow"], commit, "native")
    setup_run = workflow(setup["workflow"], setup_commit, "setup")
    focus_run = workflow(focused["workflow"], commit, "focused")
    require(setup["verified_application_run"] == native, "setup used a different application workflow")
    require(signature(setup["application_readback"]) == descriptor(args.application_report), "setup application report bytes differ")
    for value, source in ((app, commit), (setup, setup_commit)):
        tree = subprocess.check_output(["git", "rev-parse", source + "^{tree}"], cwd=repo).decode().strip()
        require(value["source_tree"] == tree, "readback source tree differs from Git")
        require(value["artifact_programs_executed"] is False and value["release_accepted"] is False, "readback escalates scope")
    artifacts = {
        "k-native": artifact(app["artifact"], native, "native", app["artifact_archive"]),
        "k-focused": artifact(focused["artifact"], focus_run, "focused", focused["artifact_archive"]),
        "k-setup": artifact(setup["artifact"], setup_run, "setup", setup["artifact_archive"]),
        "k-setup-kit": artifact(setup["ordinary_kit"]["artifact"], setup_run, "setup-kit", setup["ordinary_kit"]["archive"]),
    }
    portable = app["portable"]
    signature(portable)
    require(portable["bytes"] > 0 and portable["checked_internal_sha256"] == 7
            and portable["rebuilt_identical_members"] == 8, "verified eight-member Portable required")
    require([row["file"] for row in portable["files"]] == PORTABLE_FILES, "Portable member inventory differs")
    members = {row["file"]: signature(row) for row in portable["files"]}
    require(app["build"]["commit"] == commit and app["build"]["release_accepted"] is False, "Portable build source/scope differs")
    transfer = app["sections"]["draft_transfer"]
    summary = transfer["summary"]
    native_summary(summary, commit)
    native_summary(focused["summary"], commit)
    require(summary == app["build"]["draft_transfer"] and transfer["application_and_worker_equal_tested_binaries"] is True,
            "Portable/native draft-transfer binding differs")
    for field, member, build_field in (("exe_sha256", "Pianino_Studio.exe", "exe_sha256"),
            ("worker_sha256", "pianino-profile.exe", "recognition_worker_sha256"), ("bank_sha256", "bank.bin", "bank_sha256")):
        require(summary[field] == members[member]["sha256"] == app["build"][build_field], "native/Portable member differs")
    receipt_bytes = checked_file(package / "native", transfer["receipt"])
    require(sha256(receipt_bytes).hexdigest() == summary["receipt_sha256"], "native receipt binding differs")
    require(app["visual_scope"]["new_gui_path_exercised"] is True and transfer["new_gui_path_exercised"] is True,
            "K native route not exercised")
    source_rows(repo, commit, transfer["selected_source_files_verified_against_git"])
    bridge = app["draft_bridge_v2"]
    require(bridge["summary"]["passed"] is True and bridge["summary"]["source_commit"] == commit
            and bridge["worker_equals_executed_bridge_binary"] is True, "versioned CLI bridge binding differs")
    source_rows(repo, commit, bridge["selected_source_files_verified_against_git"])
    require(bridge["portable_worker"]["sha256"] == members["pianino-profile.exe"]["sha256"], "CLI bridge companion differs")

    # Stock transfer follows packaging in the mandatory native job. Its own
    # transcript and success receipt must survive, not just the earlier ZIP.
    inventory = parse(checked_file(package / "ci", app["artifact_inventory"]))
    require(signature(inventory["archive"]) == signature(app["artifact_archive"])
            and inventory["api_matched"] is True, "native retained artifact inventory differs")
    stock = verify_stock(repo, package / "native", commit, portable, inventory, read_kit=False)
    require(stock == app["sections"]["stock_transfer"], "retained stock proof differs from application readback")

    # The independent focused wrapper retains every non-PE member and binds
    # its reader sources and tested binary descriptors to the same final head.
    require(focused["artifact_programs_executed_locally"] is False and focused["production_acceptance"] is False,
            "focused readback escalates scope")
    source_rows(repo, commit, focused["git_sources"])
    focused_files = focused["retained_files"]
    require(isinstance(focused_files, list) and focused_files
            and len({row["file"] for row in focused_files}) == len(focused_files), "focused retained inventory differs")
    for row in focused_files:
        require(PurePosixPath(row["file"]).suffix.lower() not in (".exe", ".dll"), "focused PE must stay in Actions artifact")
        checked_file(package / "focused", row)
    actual_focused = [path.relative_to(package / "focused").as_posix()
                      for path in (package / "focused").rglob("*") if path.is_file()]
    require(set(actual_focused) == {row["file"] for row in focused_files}, "focused retained files omitted or added")
    require(focused["receipt"]["file"] == "window/draft-transfer/check.json"
            and signature(focused["receipt"]) in [signature(row) for row in focused_files], "focused receipt not retained")
    focused_receipt_raw = checked_file(package / "focused", focused["receipt"])
    require(sha256(focused_receipt_raw).hexdigest() == focused["summary"]["receipt_sha256"], "focused receipt digest differs")
    focused_receipt = parse(focused_receipt_raw)
    require(focused_receipt["passed"] is True and focused_receipt["commit"] == commit
            and focused_receipt["source_files"] == [dict(file=row["file"], sha256=row["sha256"])
                for row in focused["git_sources"]], "focused receipt source manifest differs")
    focused_binaries = {row["file"]: row for row in focused["retained_binary_descriptors"]}
    require(set(focused_binaries) == {"bin/pianino-neon.exe", "bin/pianino-profile.exe"}, "focused binary inventory differs")
    for key, name in (("exe_sha256", "bin/pianino-neon.exe"), ("worker_sha256", "bin/pianino-profile.exe")):
        signature(focused_binaries[name])
        require(focused_binaries[name]["sha256"] == focused["summary"][key] == focused_receipt[key], "focused tested binary differs")

    exact_pins = git_bytes(repo, setup_commit, "Release3187Package/rust_setup_inputs.json")
    require((repo / "Release3187Package/rust_setup_inputs.json").read_bytes() == exact_pins, "current setup pins differ from tested source")
    pins = parse(exact_pins)
    require(set(pins) == {"schema", "slots"} and pins["schema"] == "pianino.rust-setup.inputs.v1", "setup pin schema differs")
    expected_k = dict(commit=commit, portable_sha256=portable["sha256"], run_id=native["run_id"], run_attempt=native["attempt"], sequence=13)
    require(pins["slots"] == setup["application_pins"] == {"A": VERIFIED_J_PIN, "B": expected_k}, "setup J12/K13 pins differ")
    require(setup["summary"]["passed"] is True and setup["summary"]["setup_commit"] == setup_commit
            and setup["summary"]["application_commits"] == {slot: pins["slots"][slot]["commit"] for slot in "AB"}, "setup summary identity differs")
    require(setup["summary"]["profile_files"] == 7 and setup["summary"]["profile_snapshots"] == 8, "setup profile coverage differs")
    require(setup["summary"]["playback_setting_preserved"] is True and setup["summary"]["legacy_timing_setting_preserved"] is True,
            "setup profile settings were not preserved")
    for key in ("ordinary_channel_configured", "publisher_trust", "release_accepted"):
        require(setup[key] is False and setup["summary"][key] is False, "setup escalates trust/acceptance")
    require(setup["new_gui_path_exercised"] is False, "setup proof is the existing lifecycle")
    frozen = setup["frozen_sources"]
    require(isinstance(frozen, list) and frozen, "setup source manifest absent")
    integer(setup["source_files"], 1)
    require(len(frozen) == setup["source_files"] and len({row["path"] for row in frozen}) == len(frozen), "setup source coverage differs")
    source_manifest = []
    for row in frozen:
        require(row["file"] == "source/" + row["path"], "setup retained source path rebound")
        current = dict(row, file=row["path"])
        require(checked_file(repo, current) == git_bytes(repo, setup_commit, row["path"]), "setup source differs from tested Git commit")
        require(checked_file(package / "setup" / "proof", row) == checked_file(repo, current), "retained setup source differs from tested Git bytes")
        source_manifest.append(dict(path=row["path"], bytes=row["bytes"], sha256=row["sha256"]))
    require(source_manifest == setup["source_git_manifest"], "setup Git source manifest differs")
    kit = setup["ordinary_kit"]
    require(len(kit["files"]) == 4 and {row["file"] for row in kit["files"]} == KIT_FILES
            and kit["checked_internal_sha256"] == 3 and kit["ordinary_helper_identical"] is True, "ordinary kit coverage differs")
    for row in kit["files"]:
        signature(row)
    require(kit["metadata"] == dict(schema="pianino.rust-setup.kit.v1", setup_commit=setup_commit,
        channel_configured=False, publisher_signature_verified=False, public_release=False,
        payload_included=False, runtime_trust_override=False), "ordinary kit is configured or trusted")

    recount, development, profiles = rust_profiles(args.rust_recount, package, commit)
    require(len({value["repository_id"] for value in (native, setup_run, focus_run, development)}) == 1, "workflow repositories differ")
    root_visual = visual_review(args.visual_root, "root", app, package)
    independent_visual = visual_review(args.visual_independent, "independent", app, package)
    reviewed = [dict(**signature(row), root_reviewed=True, independently_reviewed=True,
                    root_notes=root_visual[row["file"]]["notes"], independent_notes=independent_visual[row["file"]]["notes"])
                for row in app["captures"] if row["file"] in root_visual]

    retained = []
    output = args.output.resolve()
    for path in sorted(package.rglob("*")):
        require(not path.is_symlink(), "symlink in retained evidence: " + str(path))
        require("__pycache__" not in path.relative_to(package).parts and path.suffix.lower() != ".pyc", "bytecode is not retained evidence")
        if path.is_dir() or path.resolve() == output:
            continue
        require(path.is_file(), "unsupported retained file type")
        retained.append(descriptor(path, path.relative_to(progress).as_posix()))
    require(retained, "retained evidence inventory is empty")
    report = dict(
        schema="pianino.studio3187.block-k-readback.v1", date="2026-12-19", branch=BRANCH, passed=True,
        application_source=commit, setup_source=setup_commit, rust_ci_source=recount["source_commit"],
        workflow_runs=dict(native_portable=native, rust_workspace=development, focused=focus_run, setup=setup_run),
        artifacts=artifacts, portable=portable, rust_workspace_profiles=profiles,
        focused_test_summaries_added_to_workspace_totals=False,
        native_transfer=summary, focused_transfer=focused["summary"], draft_bridge_v2=bridge["summary"], native_bridge=bridge,
        stock_transfer=stock["summary"], native_stock_transfer=stock,
        setup=setup["summary"], setup_application_pins=setup["application_pins"], setup_ordinary_kit=kit,
        visual_scope={**app["visual_scope"], "new_manual_screenshot_review": True},
        visual_review=dict(passed=True, root_reviewed=len(root_visual), independently_reviewed=len(independent_visual),
                           descriptors=reviewed, root_report=descriptor(args.visual_root), independent_report=descriptor(args.visual_independent)),
        scope=dict(physical_windows10_checked=False, physical_audio=False, physical_game=False,
                   user_playlist_used=False, downloaded_pe_executed_locally=False,
                   ordinary_channel_configured=False, publisher_trust=False, public_release=False,
                   release_accepted=False, new_gui_path_exercised=True, new_manual_screenshot_review=True,
                   engineering_estimate_percent=93, formal_main_rows=43, formal_active_routes=42, formally_accepted_rows=0),
        next_block_review=PACKAGE + "/next-gap-review.md", retained_evidence=retained,
    )
    encoded = json.dumps(report, ensure_ascii=False, indent=2, allow_nan=False) + "\n"
    with args.output.open("x", encoding="utf-8", newline="\n") as stream:
        stream.write(encoded)
    print(json.dumps(dict(passed=True, retained_files=len(retained), retained_bytes=sum(row["bytes"] for row in retained),
                         application_source=commit, setup_source=setup_commit, root_reviewed=6, independently_reviewed=6)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "application-report", "setup-report", "rust-recount", "focused-report", "visual-root", "visual-independent", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    run(parser.parse_args())
