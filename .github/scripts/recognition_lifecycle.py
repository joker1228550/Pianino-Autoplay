"""Build, isolate and independently read actual Windows window lifetime tests."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import time

import retained_c4 as retained

ROOT = Path(__file__).resolve().parents[2]
SCHEMA = "pianino.recognition-window-lifecycle.v1"
PREFIX = "win::recognition::"
CASES = (
    ("destroy-update", PREFIX + "lifetime_tests::native_recognition_destroy_during_update_retains_pending_and_font_until_join", True, "PN_RECOGNITION_DESTROY_DURING_UPDATE", 1),
    ("layout-borrow", PREFIX + "lifetime_tests::native_recognition_layout_during_borrow_keeps_font_and_repeated_close_releases_it", True, "PN_RECOGNITION_LAYOUT_DURING_UPDATE", 8),
    ("destroy-font", PREFIX + "lifetime_tests::native_recognition_destroy_during_font_adoption_releases_unadopted_font", True, "PN_RECOGNITION_DESTROY_DURING_FONT_ADOPTION", 1),
    ("deferred-dpi", PREFIX + "reentrant_tests::native_recognition_borrowed_dpi_retries_latest_layout_on_outer_pump", True, "PN_RECOGNITION_DEFERRED_DPI", 1),
    ("failed-open", PREFIX + "reentrant_tests::native_recognition_failed_standalone_open_joins_installed_pending", True, "PN_RECOGNITION_FAILED_OPEN_JOIN", 1),
    ("midi-destroy-update", "win::midi_import_settings::lifetime_tests::native_midi_import_destroy_during_update_retains_font_until_outer_pump", True, "PN_MIDI_IMPORT_DESTROY_DURING_UPDATE", 1),
    ("midi-deferred-dpi", "win::midi_import_settings::lifetime_tests::native_midi_import_borrowed_dpi_retries_layout_and_repeated_close_releases_font", True, "PN_MIDI_IMPORT_DEFERRED_DPI", 8),
    ("midi-destroy-font", "win::midi_import_settings::lifetime_tests::native_midi_import_destroy_during_font_adoption_releases_unadopted_font", True, "PN_MIDI_IMPORT_DESTROY_DURING_FONT_ADOPTION", 1),
    ("worker-stop", PREFIX + "worker_tests::native_recognition_forced_stop_reaps_private_inference_process_and_readers", False, None, 0),
    ("command-timeout", PREFIX + "command::tests::native_preparation_timeout_reaps_its_owned_process", False, None, 0),
)
SOURCE = (
    ".github/scripts/recognition_lifecycle.py",
    ".github/scripts/test_recognition_lifecycle.py",
    ".github/scripts/retained_c4.py",
    ".github/workflows/pianino-recognition-lifecycle.yml",
    ".github/workflows/pianino-c9.yml",
    "rust/rust-toolchain.toml", "rust/Cargo.toml", "rust/Cargo.lock",
    "rust/crates/neon/src/win.rs", "rust/crates/neon/src/win/recognition.rs",
    "rust/crates/neon/src/win/recognition/lifetime_tests.rs",
    "rust/crates/neon/src/win/recognition/reentrant_tests.rs",
    "rust/crates/neon/src/win/recognition/worker_tests.rs",
    "rust/crates/neon/src/win/recognition/command.rs",
    "rust/crates/neon/src/win/recognition/command/outcome.rs",
    "rust/crates/neon/src/win/data/process.rs",
    "rust/crates/neon/src/win/midi_import_settings.rs",
    "rust/crates/neon/src/win/midi_import_settings/lifetime_tests.rs",
)
need, parse = retained.need, retained.parse


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def bounded(path, limit):
    need(path.is_file() and not path.is_symlink(), "Lifecycle evidence is not an ordinary file")
    need(0 < path.stat().st_size <= limit, "Lifecycle evidence size is outside its bound")
    return path.read_bytes()


def source_binding(commit):
    retained.identity(commit, 40)
    need(retained.git(ROOT, "rev-parse", "HEAD").decode().strip() == commit,
         "Lifecycle checkout differs from the requested commit")
    need(not retained.git(ROOT, "diff", "--name-only", "HEAD").strip(),
         "Lifecycle tracked checkout contains changes outside the requested commit")
    need(not retained.git(ROOT, "ls-files", "--others", "--exclude-standard", "--", "rust/crates", "rust/vendor").strip(),
         "Lifecycle checkout has untracked production source files")
    return dict(commit=commit,
                tree=retained.git(ROOT, "rev-parse", "HEAD^{tree}").decode().strip(),
                files=retained.source_files(ROOT, commit, SOURCE))


def write(path, value):
    retained.write(path, value)


def build(output, commit):
    need(sys.platform == "win32", "Lifecycle build requires actual Windows")
    need(not output.exists(), "Lifecycle output must be a fresh directory")
    output.mkdir(parents=True)
    write(output / "source.json", source_binding(commit))
    target = output.parent / (output.name + "-build")
    shared = ["--frozen", "--offline", "--release", "--target-dir", str(target), "--target", "x86_64-pc-windows-msvc",
              "-p", "pianino-neon", "--message-format=json"]
    commands = (
        ("profile", ["cargo", "build", *shared, "--bin", "pianino-profile"]),
        ("tests", ["cargo", "test", *shared, "--bin", "pianino-neon", "--no-run"]),
    )
    for name, command in commands:
        with (output / f"build-{name}.stdout").open("xb") as out, (output / f"build-{name}.stderr").open("xb") as err:
            code = subprocess.run(command, cwd=ROOT / "rust", stdout=out, stderr=err, check=False).returncode
        need(code == 0, f"Lifecycle {name} compilation failed; original logs retained")
    binary = output / "bin"
    binary.mkdir()
    for log, name, test, filename in (("tests", "pianino-neon", True, "recognition-tests.exe"),
                                      ("profile", "pianino-profile", False, "pianino-profile.exe")):
        candidates = []
        for line in (output / f"build-{log}.stdout").read_text(encoding="utf-8").splitlines():
            row = json.loads(line)
            if (row.get("reason") == "compiler-artifact" and row.get("target", {}).get("name") == name
                    and row.get("profile", {}).get("test") is test and row.get("executable")):
                candidates.append(Path(row["executable"]))
        need(len(candidates) == 1, f"Lifecycle build did not produce exactly one {name} executable")
        shutil.copyfile(candidates[0], binary / filename)
    inventory = {name: dict(bytes=len(raw), sha256=digest(raw))
                 for name in ("recognition-tests.exe", "pianino-profile.exe")
                 for raw in [bounded(binary / name, 128 * 1024 * 1024)]}
    write(output / "binaries.json", inventory)


def check_case(row, case, stdout, stderr):
    name, test, ignored, marker, count = case
    need(row.get("name") == name and row.get("test") == test and row.get("ignored_selection") is ignored,
         "Lifecycle case identity changed")
    need(type(row.get("exit")) is int and row["exit"] == 0,
         f"Lifecycle {name} did not exit successfully")
    need(type(row.get("elapsed_ms")) is int and 0 < row["elapsed_ms"] <= 45000,
         "Lifecycle case exceeded the isolated process budget")
    need(row.get("stdout_sha256") == digest(stdout) and row.get("stderr_sha256") == digest(stderr),
         "Lifecycle original process output changed")
    text = stdout.decode("utf-8", errors="strict")
    errors = stderr.decode("utf-8", errors="strict")
    need(re.findall(r"(?m)^running (\d+) tests?\r?$", text) == ["1"],
         "Lifecycle output does not contain exactly one selected test run")
    need(re.findall(r"(?m)^test ([^\r\n]+) \.\.\. (ok|FAILED|ignored)\r?$", text) == [(test, "ok")],
         "Lifecycle test was skipped, duplicated or a different test ran")
    summaries = re.findall(r"(?m)^test result: [^\r\n]+\r?$", text)
    need(len(summaries) == 1 and re.fullmatch(
        r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out; finished in [0-9.]+s\r?",
        summaries[0]), "Lifecycle did not pass exactly one real test")
    if marker:
        need(errors.count(marker) == count, "Lifecycle forced native transition was not observed")


def run(output, commit):
    need(sys.platform == "win32", "Lifecycle scenarios require actual Windows")
    need(parse((output / "source.json").read_bytes()) == source_binding(commit), "Lifecycle source changed")
    rows = []
    for case in CASES:
        name, test, ignored, _, _ = case
        command = [str(output / "bin/recognition-tests.exe"), "--exact", test, "--nocapture", "--test-threads=1"]
        if ignored:
            command.append("--ignored")
        start = time.monotonic()
        try:
            result = subprocess.run(command, cwd=output, capture_output=True, timeout=40, check=False)
            code, stdout, stderr = result.returncode, result.stdout, result.stderr
        except subprocess.TimeoutExpired as error:
            code, stdout, stderr = "timeout", error.stdout or b"", error.stderr or b""
        (output / f"{name}.stdout").write_bytes(stdout)
        (output / f"{name}.stderr").write_bytes(stderr)
        row = dict(name=name, test=test, ignored_selection=ignored, exit=code,
                   elapsed_ms=max(1, round((time.monotonic() - start) * 1000)),
                   stdout_sha256=digest(stdout), stderr_sha256=digest(stderr))
        try:
            check_case(row, case, stdout, stderr)
            row["passed"] = True
        except (ValueError, UnicodeError) as error:
            row.update(passed=False, failure=str(error))
        rows.append(row)
        print(json.dumps(row, ensure_ascii=False), flush=True)
    report = dict(schema=SCHEMA, source=source_binding(commit), os=platform.platform(),
                  native_windows=True, cases=rows, passed=all(row["passed"] for row in rows),
                  physical_sound=False, physical_game=False, full_tz_accepted=False)
    write(output / "native.json", report)
    need(report["passed"], "One or more isolated native lifecycle scenarios failed")


def verify(output, commit):
    binding = source_binding(commit)
    need(parse((output / "source.json").read_bytes()) == binding, "Lifecycle build source binding differs")
    inventory = parse((output / "binaries.json").read_bytes())
    need(set(inventory) == {"recognition-tests.exe", "pianino-profile.exe"}, "Lifecycle executable inventory differs")
    for name, row in inventory.items():
        raw = bounded(output / "bin" / name, 128 * 1024 * 1024)
        need(raw[:2] == b"MZ" and row == dict(bytes=len(raw), sha256=digest(raw)), "Lifecycle executable changed")
    report = parse(bounded(output / "native.json", 1024 * 1024))
    need(report.get("schema") == SCHEMA and report.get("source") == binding
         and report.get("native_windows") is True and report.get("passed") is True,
         "Lifecycle native result/source is not accepted")
    need(isinstance(report.get("os"), str) and report["os"].startswith("Windows"),
         "Lifecycle report does not identify an actual Windows build")
    need(all(report.get(key) is False for key in ("physical_sound", "physical_game", "full_tz_accepted")),
         "Lifecycle report misstates its acceptance scope")
    need(type(report.get("cases")) is list and len(report["cases"]) == len(CASES), "Lifecycle case set differs")
    for row, case in zip(report["cases"], CASES):
        name = case[0]
        need(row.get("passed") is True, "Lifecycle case did not pass")
        # Successful tests can have empty stderr; stdout must still prove execution.
        stdout = bounded(output / f"{name}.stdout", 1024 * 1024)
        stderr_path = output / f"{name}.stderr"
        need(stderr_path.is_file() and not stderr_path.is_symlink() and stderr_path.stat().st_size <= 1024 * 1024,
             "Lifecycle stderr is not bounded ordinary output")
        check_case(row, case, stdout, stderr_path.read_bytes())
    return dict(schema=SCHEMA, source_commit=commit, passed=True, native_cases=len(CASES),
                binaries=inventory, physical_sound=False, physical_game=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("build", "run", "verify"))
    parser.add_argument("--commit", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    if args.action == "build":
        build(output, args.commit)
    elif args.action == "run":
        run(output, args.commit)
    else:
        try:
            result = verify(output, args.commit)
        except Exception as error:
            if args.report:
                write(args.report, dict(schema=SCHEMA, source_commit=args.commit, passed=False,
                                       failure=dict(type=type(error).__name__, message=str(error)),
                                       physical_sound=False, physical_game=False, full_tz_accepted=False))
            raise
        if args.report:
            write(args.report, result)
        print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    main()
