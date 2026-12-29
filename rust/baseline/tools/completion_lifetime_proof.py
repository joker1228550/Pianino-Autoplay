#!/usr/bin/env python3
"""C37 versus current: accepted commands, active lessons and modal callbacks.

Only identical tests, test declarations, test visibility and detached fixture
data are grafted onto C37. A compiler failure, missing test, unrelated panic or
timeout never counts as reproducing a defect. Candidate execution can reuse
the source-bound settings test executable from the same workflow job.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

from autonomous_audio_lifetime import build, execute, git, sha

BASELINE = "35b5178b4e908fcd1d802886c4d2cef68c667c93"
NEON = "rust/crates/neon/src/"
COPIES = (
    "win/modal_lifetime_test_support.rs",
    "win/modal_lifetime_regression.rs",
    "win/assist_settings/lifetime_tests.rs",
    "win/practice_history/lifetime_tests.rs",
    "win/training_close_tests.rs",
    "win/persistence_close_guard_tests.rs",
    "training/reviews/close_test_support.rs",
    "catalog_download/shutdown_tests.rs",
)


@dataclass(frozen=True)
class Case:
    name: str
    boundary: str
    failure: str
    completion: str
    location: str
    ignored: bool = False


CASES = tuple(
    Case(f"win::{panel}::lifetime_tests::{short}", marker, failure, completion,
         "modal_lifetime_regression.rs", True)
    for panel in ("assist_settings", "practice_history")
    for short, marker, failure, completion in (
        ("native_modal_destroy_during_update_keeps_owner_until_reap",
         "PN_MODAL_UPDATE_DESTROY_BOUNDARY", "owner restored inside a borrowed update",
         "PN_MODAL_UPDATE_REAP font=0 owner_enabled=1 reopen=1"),
        ("native_modal_destroy_during_layout_keeps_callback_fonts",
         "PN_MODAL_LAYOUT_DESTROY_BOUNDARY", "new font released inside WM_SETFONT callback",
         "PN_MODAL_LAYOUT_REAP fonts=0 owner_enabled=1"),
    )
) + (
    Case("win::assist_settings::lifetime_tests::native_modal_accepted_start_survives_borrowed_owner",
         "PN_MODAL_ACCEPTED_START_BORROW_BOUNDARY", "explicit Start was lost on owner reentry",
         "PN_MODAL_ACCEPTED_START_RETAINED exact_choice=1 rejected_owner_cleared=1",
         "assist_settings/lifetime_tests.rs", True),
    Case("win::practice_history::lifetime_tests::native_modal_history_navigation_survives_borrowed_owner",
         "PN_MODAL_HISTORY_NAVIGATION_BORROW_BOUNDARY", "selected history navigation was lost on owner reentry",
         "PN_MODAL_HISTORY_NAVIGATION_RETAINED exact_receipt=1 rejected_owner_cleared=1",
         "practice_history/lifetime_tests.rs", True),
    Case("win::assist_settings::lifetime_tests::native_modal_close_all_revokes_start_while_panel_borrowed",
         "PN_MODAL_ACCEPTED_START_CANCEL_BOUNDARY", "cancelled Assist Start resurrected",
         "PN_MODAL_ACCEPTED_START_CANCELLED", "assist_settings/lifetime_tests.rs", True),
    Case("win::practice_history::lifetime_tests::native_modal_close_all_revokes_navigation_while_panel_borrowed",
         "PN_MODAL_HISTORY_NAVIGATION_CANCEL_BOUNDARY", "cancelled history navigation resurrected",
         "PN_MODAL_HISTORY_NAVIGATION_CANCELLED", "practice_history/lifetime_tests.rs", True),
    Case("win::assist_settings::lifetime_tests::native_modal_window_close_and_cancel_survive_borrowed_panel",
         "PN_MODAL_ASSIST_NATIVE_CLOSE_BORROW_BOUNDARY", "native close resurrected accepted Assist Start",
         "PN_MODAL_ASSIST_NATIVE_CLOSE_RETAINED", "assist_settings/lifetime_tests.rs", True),
    Case("win::practice_history::lifetime_tests::native_modal_window_close_and_cancel_survive_borrowed_panel",
         "PN_MODAL_HISTORY_NATIVE_CLOSE_BORROW_BOUNDARY", "native close resurrected history navigation",
         "PN_MODAL_HISTORY_NATIVE_CLOSE_RETAINED", "practice_history/lifetime_tests.rs", True),
    Case("win::training_close_tests::native_active_close_retains_hwnd_until_its_first_summary_is_published",
         "PN_TRAINING_CLOSE_ACTIVE_BOUNDARY", "PN_TRAINING_CLOSE_DESTROYED_BEFORE_SUMMARY",
         "PN_TRAINING_CLOSE_ACTIVE_AFTER live_while_pending=1 duplicate=0 saved_attempts=1 destroyed_after=1",
         "win/training_close_tests.rs"),
    Case("win::training_close_tests::native_active_close_writer_failure_keeps_hwnd_and_revokes_delayed_exit",
         "PN_TRAINING_CLOSE_FAILURE_BOUNDARY", "PN_TRAINING_CLOSE_DESTROYED_BEFORE_FAILURE",
         "PN_TRAINING_CLOSE_FAILURE_AFTER visible_error=1 delayed_exit=0 explicit_close=1",
         "win/training_close_tests.rs"),
    Case("win::training_close_tests::native_close_preserves_unpolled_adaptive_finished",
         "PN_TRAINING_CLOSE_EOF_BOUNDARY", "PN_TRAINING_CLOSE_LOST_FINISHED",
         "PN_TRAINING_CLOSE_EOF_AFTER fixed=false completed=1 duplicate=0", "win/training_close_tests.rs"),
    Case("win::training_close_tests::native_close_preserves_unpolled_fixed_finished",
         "PN_TRAINING_CLOSE_EOF_BOUNDARY", "PN_TRAINING_CLOSE_LOST_FINISHED",
         "PN_TRAINING_CLOSE_EOF_AFTER fixed=true completed=1 duplicate=0", "win/training_close_tests.rs"),
    Case("win::persistence_close_guard_tests::native_modal_refusal_revokes_remaining_publisher_close",
         "PN_PERSISTENCE_MODAL_REFUSAL_BOUNDARY", "PN_PERSISTENCE_MODAL_REFUSAL_REPLAYED_CLOSE",
         "PN_PERSISTENCE_MODAL_REFUSAL_AFTER", "persistence_close_guard_tests.rs", True),
    Case("catalog_download::tests::shutdown::accepted_catalog_commands_survive_orderly_shutdown_without_starting_acquisition",
         "PN_CATALOG_SHUTDOWN_COMMANDS_BOUNDARY", "accepted disk commands were discarded during ordinary close",
         "PN_CATALOG_SHUTDOWN_COMMANDS_AFTER", "catalog_download/shutdown_tests.rs"),
    Case("catalog_download::tests::shutdown::accepted_catalog_cancel_survives_orderly_shutdown_without_starting_acquisition",
         "PN_CATALOG_SHUTDOWN_CANCEL_BOUNDARY", "accepted cancellation was discarded during ordinary close",
         "PN_CATALOG_SHUTDOWN_CANCEL_AFTER", "catalog_download/shutdown_tests.rs"),
)


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def validate(case: Case, code: int, stdout: str, stderr: str, before: bool) -> None:
    require(re.search(r"(?m)^running 1 test\r?$", stdout) and stderr.count(case.boundary) == 1,
            "Exactly one selected test must reach its product boundary once")
    if before:
        panics = list(re.finditer(
            r"(?m)^thread '[^\r\n]+' panicked at ([^\r\n]+):\d+:\d+:\r?$", stderr))
        require(len(panics) == 1 and stderr.count("panicked at ") == 1,
                "Original must contain exactly one genuine Rust panic")
        panic = panics[0]
        require(panic.group(1).replace("\\", "/").endswith(case.location)
                and case.failure in stderr[panic.end():],
                "Expected assertion must belong to the selected panic location")
        require(code == 101 and case.completion not in stderr
                and re.search(r"test result: FAILED\. 0 passed; 1 failed; 0 ignored;", stdout)
                and re.search(r"(?m)^test " + re.escape(case.name) + r" \.\.\. FAILED\r?$", stdout),
                "Original must fail at its exact product assertion, not elsewhere")
    else:
        require(code == 0 and "panicked" not in stderr and stderr.count(case.completion) == 1
                and re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", stdout)
                and re.search(r"(?m)^test " + re.escape(case.name) + r" \.\.\. ok\r?$", stdout),
                "Candidate must complete the exact test without ignored cases")


def replace_once(data: bytes, old: bytes, new: bytes) -> bytes:
    require(data.count(old) == 1, "Pinned test adapter anchor is not unique")
    return data.replace(old, new, 1)


def adapt_baseline(root: Path, candidate: Path) -> dict:
    require(git(root, "rev-parse", "HEAD") == BASELINE, "Exact pre-fix C37 is required")
    changed = {}
    for relative in COPIES:
        path = root / (NEON + relative)
        require(not path.exists(), "Original already contains the new regression")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes((candidate / (NEON + relative)).read_bytes())
        changed[NEON + relative] = sha(path)
    additions = {
        "win/assist_settings.rs": b"\n#[cfg(test)]\nmod lifetime_tests;\n",
        "win/practice_history.rs": b"\n#[cfg(test)]\nmod lifetime_tests;\n",
        "win.rs": (b"\n#[cfg(test)]\nmod training_close_tests;\n"
                   b"#[cfg(test)]\nmod modal_lifetime_test_support;\n"
                   b"#[cfg(test)]\nmod persistence_close_guard_tests;\n"),
        "training.rs": b'\n#[cfg(test)]\n#[path = "training/final_close_tests.rs"]\npub(crate) mod final_close_tests;\n',
        "training/reviews.rs": b'\n#[cfg(all(test, windows))]\n#[path = "reviews/close_test_support.rs"]\npub(crate) mod close_test_support;\n',
        "catalog_download/tests.rs": b'\n#[path = "shutdown_tests.rs"]\nmod shutdown;\n',
    }
    for relative, declaration in additions.items():
        path = root / (NEON + relative)
        original = path.read_bytes()
        require(declaration.strip() not in original, "Original declaration already exists")
        path.write_bytes(original + declaration)
        changed[NEON + relative] = sha(path)
    # Only shared test fixture data precedes the first candidate-only test.
    fixture_path = NEON + "training/final_close_tests.rs"
    fixture = (candidate / fixture_path).read_bytes().split(b"#[test]", 1)[0]
    require(b"pub(crate) fn active(" in fixture and b"pub(crate) fn saved(" in fixture,
            "Recognized detached training fixture is required")
    (root / fixture_path).write_bytes(fixture)
    changed[fixture_path] = sha(root / fixture_path)
    runtime_path = root / (NEON + "runtime.rs")
    runtime = (candidate / (NEON + "runtime.rs")).read_bytes()
    start = b"#[cfg(test)]\npub(crate) struct TrainingRunFixture"
    end = b"#[cfg(test)]\nmod tests {"
    require(runtime.count(start) == 1 and runtime.count(end) == 1, "Recognized worker test fixture required")
    fixture = runtime[runtime.index(start):runtime.index(end)]
    original = runtime_path.read_bytes()
    require(start not in original, "Original worker fixture already exists")
    runtime_path.write_bytes(replace_once(original, end, fixture + end))
    changed[NEON + "runtime.rs"] = sha(runtime_path)
    for relative, old, new in (
        ("win/source.rs", b"mod history_owner_tests;", b"pub(super) mod history_owner_tests;"),
        ("win/source/history_owner_tests.rs", b"fn app(training:", b"pub(in crate::win) fn app(training:"),
    ):
        path = root / (NEON + relative)
        path.write_bytes(replace_once(path.read_bytes(), old, new))
        changed[NEON + relative] = sha(path)
    actual = set(git(root, "diff", "--name-only").splitlines()) | set(
        git(root, "ls-files", "--others", "--exclude-standard").splitlines())
    require(actual == set(changed), "Baseline adapter changed unexpected files")
    return changed


def inventory(root: Path) -> dict:
    args = ("--", "rust/crates", "rust/vendor", "rust/.cargo", "rust/Cargo.toml",
            "rust/Cargo.lock", "rust/rust-toolchain.toml")
    paths = git(root, "ls-files", *args).splitlines() + git(
        root, "ls-files", "--others", "--exclude-standard", *args).splitlines()
    return {p: sha(root / p) for p in sorted(set(paths)) if p.endswith((".rs", ".toml", ".lock"))}


def run(root: Path, output: Path, mode: str, reuse: Path | None = None) -> dict:
    require(sys.platform == "win32", "Actual Windows execution is required")
    candidate = Path(__file__).resolve().parents[3]
    output.mkdir(parents=True, exist_ok=False)
    logs = output / "logs"
    logs.mkdir()
    report = dict(schema="pianino.c38.completion-native.v1", mode=mode, passed=False,
                  baseline_commit=BASELINE, candidate_commit=git(candidate, "rev-parse", "HEAD"),
                  source_commit=git(root, "rev-parse", "HEAD"), tests=[],
                  runner_sha256=sha(Path(__file__)), strict_t34_accepted=False,
                  physical_input=False, physical_audio=False, production_acceptance=False)
    try:
        require(not git(root, "status", "--porcelain"), "Proof starts from clean committed source")
        if mode == "baseline":
            require(reuse is None, "Baseline must build its identical grafted tests")
            report["test_only_adapter"] = adapt_baseline(root, candidate)
        else:
            require(mode == "candidate" and root == candidate, "Candidate must use committed source")
        report["source_sha256"] = inventory(root)
        report["rustc"] = subprocess.check_output(["rustc", "-Vv"], cwd=root / "rust", text=True)
        require(report["rustc"].startswith("rustc 1.88.0 "), "Pinned Rust 1.88.0 required")
        if reuse is None:
            executable = build(root, output.parent / (mode + "-completion-target"), logs,
                               mode, "pianino-neon", True)
        else:
            receipt = json.loads((reuse / "result.json").read_text(encoding="utf-8"))
            require(receipt["schema"] == "pianino.settings-lifetime.native.v1"
                    and receipt["passed"] and receipt["source_unchanged"]
                    and receipt["source_commit"] == receipt["candidate_commit"] == report["source_commit"]
                    and receipt["source_sha256"] == report["source_sha256"],
                    "Reused executable is not bound to this exact source")
            executable = reuse / "runtime/settings-lifetime-tests.exe"
            require(sha(executable) == receipt["executable_sha256"], "Reused executable changed")
            report["reused_build_receipt_sha256"] = sha(reuse / "result.json")
        runtime = output / "runtime"
        runtime.mkdir()
        actual = runtime / "completion-tests.exe"
        shutil.copyfile(executable, actual)
        report["executable_sha256"] = sha(actual)
        require(report["executable_sha256"] == sha(executable), "Retained binary differs")
        for index, case in enumerate(CASES):
            label = f"{index + 1:02d}-" + case.name.rsplit("::", 1)[-1]
            args = [str(actual), "--exact", case.name, "--nocapture", "--test-threads=1"]
            if case.ignored:
                args.append("--ignored")
            started = time.monotonic()
            code, stdout, stderr = execute(args, runtime, logs, label,
                dict(os.environ, RUST_BACKTRACE="0"), 60)
            row = dict(name=case.name, label=label, exit_code=code,
                       seconds=time.monotonic() - started, expected_original_failure=mode == "baseline",
                       stdout_sha256=sha(logs / (label + ".stdout.log")),
                       stderr_sha256=sha(logs / (label + ".stderr.log")), passed=False)
            report["tests"].append(row)
            try:
                validate(case, code, stdout, stderr, mode == "baseline")
                row["passed"] = True
            except ValueError as error:
                row["error"] = str(error)
            print(json.dumps(row), flush=True)
        report["source_unchanged"] = report["source_sha256"] == inventory(root)
        require(report["source_unchanged"], "Source changed while compiling or executing")
        require(len(report["tests"]) == len(CASES) and all(r["passed"] for r in report["tests"]),
                "Completion before/after expectations failed")
        report["passed"] = True
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (output / "result.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mode", required=True, choices=("baseline", "candidate"))
    parser.add_argument("--root", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--reuse", type=Path)
    args = parser.parse_args()
    run(args.root.resolve(strict=True), args.output.absolute(), args.mode,
        args.reuse.resolve(strict=True) if args.reuse else None)
