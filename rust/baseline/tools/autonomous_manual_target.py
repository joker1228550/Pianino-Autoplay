#!/usr/bin/env python3
"""Actual Windows manual observer against an owned test target process.

The controller injects tagged test input into its own verified foreground
child. The product retains its normal selected process and only observes.
This is neither physical-keyboard/game acceptance nor a VAC/audio test.
"""
from __future__ import annotations

import argparse
import copy
import json
import os
from pathlib import Path
import platform
import re
import shutil
import struct
import subprocess
import sys
import time

from autonomous_audio_lifetime import build, execute, git, sha

TEST = "rust/crates/neon/src/win/game/acapella/manual_target_tests.rs"
NAME = "win::game::acapella::controls::manual_target_tests::native_manual_selected_target_keyboard_guide_and_focus_cleanup"
CHILD = "win::game::acapella::controls::manual_target_tests::owned_manual_target_process"
LIVE = "rust/crates/neon/src/acapella/manual_only_live.rs"
SESSION = "rust/crates/neon/src/acapella/manual_only.rs"
SOURCES = (
    TEST, LIVE, SESSION,
    "rust/crates/neon/src/acapella.rs",
    "rust/crates/neon/src/acapella/routes.rs",
    "rust/crates/neon/src/acapella/input/windows.rs",
    "rust/crates/neon/src/acapella/live_input.rs",
    "rust/crates/neon/src/acapella/manual_sync.rs",
    "rust/crates/neon/src/acapella/midi_only/bindings.rs",
    "rust/crates/neon/src/acapella/commands.rs",
    "rust/crates/neon/src/acapella/recovery.rs",
    "rust/crates/neon/src/acapella/recovery/session_owner.rs",
    "rust/crates/neon/src/acapella/chord_hint.rs",
    "rust/crates/neon/src/keys.rs",
    "rust/crates/neon/src/manual.rs",
    "rust/crates/neon/src/layer.rs",
    "rust/crates/neon/src/win/game/acapella/controls.rs",
    "rust/crates/neon/src/win/game/acapella.rs",
    "rust/crates/neon/src/canvas/p09_controls.rs",
    "rust/crates/neon/src/canvas/game/acapella.rs",
    "rust/crates/neon/src/win/accessibility/scene.rs",
    "rust/fixtures/t10-chords.mid", "rust/fixtures/t10-wide.mid",
    "rust/Cargo.lock", "rust/rust-toolchain.toml",
    "rust/baseline/tools/autonomous_audio_lifetime.py",
    "rust/baseline/tools/autonomous_manual_target.py",
)
STAGES = (
    "ready_noactivate", "keyboard_start_held_ignored", "partial_chord",
    "keyboard_pause", "resume_held_ignored", "resume_fresh_attack",
    "complete_first_chord", "keyboard_stop_clean", "new_start_is_fresh",
    "focus_loss_clean", "drop_awaiting_start", "wide_ready",
    "wide_61_live_hint", "wide_stop_clean",
)
FIELDS = ("done", "total", "hits", "total_notes", "extras", "remaining",
          "hint_remaining", "frame", "duration", "visible", "foreground",
          "cleanup", "completed", "error")
FINISHED = ("retained_process_closed", "controller_foreign_focus_refused",
            "lease_ready_after_four_jobs", "drop_join_releases_lease")
CAPTURES = ("partial-live-strip", "wide-live-strip")


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def integer(value: str) -> int:
    require(bool(re.fullmatch(r"-?[0-9]+", value)), "Malformed integer observation")
    return int(value)


def observations(text: str) -> list[dict]:
    rows = []
    for line in text.splitlines():
        fields = line.split("\t")
        require(len(fields) == 17, "Malformed manual observation row")
        rows.append(dict(stage=fields[0], phase=fields[1], state=fields[2],
                         **dict(zip(FIELDS, map(integer, fields[3:]), strict=True))))
    return rows


def validate_observations(rows: list[dict]) -> None:
    require([row["stage"] for row in rows] == list(STAGES), "Missing, repeated or reordered manual stage")
    by = {row["stage"]: row for row in rows}
    for row in rows:
        require(all(row[key] >= 0 for key in FIELDS), "Negative manual progress")
        require(row["frame"] <= row["duration"] and row["duration"] > 0,
                "Invalid manual frame boundary")
        require(row["done"] < row["total"] and row["hits"] < row["total_notes"],
                "Fixture unexpectedly completed its whole exercise")
        require(row["extras"] == 0 and row["completed"] == 0,
                "Unexpected key or fabricated completion")
        closed = row["stage"] in {"keyboard_stop_clean", "focus_loss_clean", "wide_stop_clean"}
        require(row["visible"] == int(not closed), "Overlay visibility differs from lifecycle")
        require(row["foreground"] == int(row["stage"] != "focus_loss_clean"),
                "Overlay stole focus or focus-loss was not observed")
        require(row["cleanup"] == int(closed), "Cleanup not bound to closed worker")
        require(row["error"] == int(row["stage"] == "focus_loss_clean"),
                "Focus-loss error or clean keyboard stop was not observed")
        if closed:
            require((row["phase"], row["state"]) == ("Closed", "Stopped"),
                    "Stopped observer remained resumable")
        elif row["stage"] in {"ready_noactivate", "drop_awaiting_start", "wide_ready"}:
            require((row["phase"], row["state"]) == ("AwaitingStart", "Armed"),
                    "Unstarted observer advanced")
        elif row["stage"] == "keyboard_pause":
            require((row["phase"], row["state"]) == ("Paused", "Paused"),
                    "Keyboard Pause did not reach manual worker")
        else:
            require((row["phase"], row["state"]) == ("Playing", "Playing"),
                    "Keyboard Start/Resume did not reach manual worker")
        if row["phase"] in {"Playing", "Paused"}:
            require(row["hint_remaining"] == row["remaining"], "Live hint disagrees with Guide")
    expected_hits = [0, 0, 1, 1, 1, 2, 3, 3, 0, 0, 0, 0, 0, 0]
    require([row["hits"] for row in rows] == expected_hits,
            "Held/fresh/partial/restart credit differs from expected Guide")
    require([row["done"] for row in rows[:11]] == [0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0],
            "Chord progression or fresh Start differs")
    require(all(row["total"] == 3 for row in rows[:11]), "Basic exercise shape changed")
    require([by[name]["remaining"] for name in STAGES[:6]] == [3, 3, 2, 2, 2, 1],
            "Partial chord lost its accepted-key boundary")
    require(by["complete_first_chord"]["frame"] > by["partial_chord"]["frame"],
            "Guide did not advance to its next authored chord")
    require(all(by[name]["remaining"] == 61 for name in ("wide_ready", "wide_61_live_hint")),
            "61-key exercise not retained by actual manual Job")
    require(by["wide_61_live_hint"]["hint_remaining"] == 61,
            "Live overlay omitted a wide chord key")


def validate_input(identity: str, controller: str, target: str) -> dict:
    values = identity.strip().split("\t")
    require(len(values) == 6 and bool(re.fullmatch(r"[0-9a-f]{1,79}", values[0])),
            "Missing owned target nonce")
    owner, pid, tid, hwnd, other = map(integer, values[1:])
    require(min(owner, pid, tid, hwnd, other) > 0 and owner != pid and hwnd != other,
            "Target is not a distinct owned process/window")
    sent = [list(map(integer, line.split("\t"))) for line in controller.splitlines()]
    got = [list(map(integer, line.split("\t"))) for line in target.splitlines()]
    require(len(sent) >= 20 and len(sent) == len(got), "Target input is missing or contains unsolicited edges")
    marker = 0x504e4d31 ^ pid
    held: set[int] = set()
    scans = {0x14, 0x16, 0x2a, 0x3c, 0x3d, 0x3e}
    for index, (edge, event) in enumerate(zip(sent, got, strict=True)):
        require(len(edge) == 4 and len(event) == 5, "Malformed input observation")
        window, scan, down, extra = edge
        require(window == hwnd and scan in scans and down in (0, 1) and extra == marker,
                "Controller sent an unowned input edge")
        require(bool(down) != (scan in held), "Controller has an unpaired physical edge")
        if down:
            held.add(scan)
        else:
            held.remove(scan)
        target_window, message, vk, lp, target_extra = event
        require(target_window == hwnd and target_extra == marker,
                f"Unmarked product/foreign input at target row {index}")
        require(message == (0x100 if down else 0x101), "Target key direction differs")
        require((lp >> 16) & 255 == scan and not lp & (1 << 24), "Target physical scan differs")
        require(not down or not lp & (1 << 30), "Unexpected autorepeat/duplicate attack")
        require(bool(lp & (1 << 31)) == (not down), "Target transition flag differs")
        require(0 < vk < 256 and vk != 0x45, "Unexpected E/interaction key reached target")
    require(not held, "Synthetic controller keys remain held")
    for scan in (0x3c, 0x3d, 0x3e):
        require(any(row[1:3] == [scan, 1] for row in sent), "A required keyboard command was not sent")
    return {"controller_pid": owner, "target_pid": pid, "target_tid": tid,
            "target_hwnd": hwnd, "other_owned_hwnd": other, "nonce": values[0],
            "controller_marker": marker, "controller_edges": len(sent),
            "received_tagged_edges": len(got), "unmarked_edges": 0,
            "remaining_controller_keys": 0}


def validate_test(code: int, stdout: str, stderr: str) -> None:
    require(code == 0 and "panicked" not in stderr, "Manual native test failed")
    require(bool(re.search(r"(?m)^running 1 test\r?$", stdout)), "Exactly one native test must execute")
    require(bool(re.search(r"(?m)^test " + re.escape(NAME) + r" \.\.\. ok\r?$", stdout)),
            "The exact native test did not pass")
    require("test result: ok. 1 passed; 0 failed; 0 ignored;" in stdout,
            "Native result is not one successful selected test")
    require("PN_MANUAL_TARGET_OBSERVATION_COMPLETE" in stderr and "PN_MANUAL_OWNER_DROP_JOINED" in stderr,
            "Native retained-process/Drop boundary not reached")
    for stage in STAGES:
        require(stderr.count("PN_MANUAL_TARGET_STAGE " + stage + "\n") == 1,
                "Missing or repeated exact manual boundary: " + stage)
    for name in CAPTURES:
        require(stderr.count("PN_MANUAL_LIVE_CAPTURE " + name + "\n") == 1,
                "Missing actual live-window capture: " + name)


def validate_capture(bitmap: bytes, metadata: str, target: int) -> dict:
    values = list(map(integer, metadata.strip().split("\t")))
    require(len(values) == 4, "Malformed live-window capture identity")
    hwnd, width, height, foreground = values
    require(hwnd > 0 and hwnd != target and foreground == target
            and 376 <= width <= 1600 and 60 <= height <= 1200,
            "Live capture is not a bounded non-activating owned Strip")
    require(len(bitmap) == 54 + width * height * 4 and bitmap[:2] == b"BM",
            "Truncated or substituted live bitmap")
    require(struct.unpack_from("<I", bitmap, 2)[0] == len(bitmap)
            and bitmap[6:10] == bytes(4)
            and struct.unpack_from("<IIIiHHII", bitmap, 10) ==
                (54, 40, width, -height, 1, 32, 0, width * height * 4),
            "Live capture geometry differs from native client area")
    colors = {pixel[0] & 0xffffff for pixel in struct.iter_unpack("<I", bitmap[54:])}
    require(len(colors) > 8, "Blank live-window capture")
    return {"window": hwnd, "width": width, "height": height,
            "foreground_target": foreground, "distinct_rgb_colors": len(colors),
            "capture_method": "owned HWND GetDC/BitBlt client pixels; existing Dib destination"}


def source_guards(root: Path) -> dict:
    live = (root / LIVE).read_text(encoding="utf-8")
    session = (root / SESSION).read_text(encoding="utf-8")
    for text in (live, session):
        code = "\n".join(line.split("//", 1)[0] for line in text.splitlines())
        require(not re.search(r"\b(?:SendInput|send_owned|GuardedHelper|Pcm|Wasapi|Endpoint|VoiceKey|Ledger|Decoder)\b", code),
                "Manual observer acquired a sender, helper or audio owner")
        require(not re.search(r"\.(?:send|send_owned)\s*\(", code), "Manual route emits input")
    require("WindowInput::selected(&request.target)" in live and "Lease::begin(&request.diagnostic_root)" in live,
            "Manual Job no longer uses normal retained selection and lease")
    require("Timeline::midi_only(frames)" in session, "Manual arithmetic timeline changed")
    hook = (root / "rust/crates/neon/src/win/game/acapella/controls.rs").read_text(encoding="utf-8")
    require('#[path = "manual_target_tests.rs"]' in hook and "mod manual_target_tests;" in hook,
            "Native fixture is not attached to the production controls module")
    return {"manual_modules_have_no_sender_helper_audio_owner": True,
            "normal_selected_process_and_lease": True,
            "pure_midi_arithmetic_timeline": True}


def run(root: Path, output: Path) -> dict:
    require(sys.platform == "win32", "Actual Windows execution is required")
    output.mkdir(parents=True, exist_ok=False)
    logs = output / "logs"
    logs.mkdir()
    report = {"schema": "pianino.manual-owned-target.native.v1", "passed": False,
              "candidate_commit": git(root, "rev-parse", "HEAD"),
              "candidate_tree": git(root, "rev-parse", "HEAD^{tree}"),
              "input_kind": "test_controller_SendInput_to_owned_process",
              "scope": "selected Job/WindowInput, live Strip and keyboard transport; ARM_MANUAL dialog is not clicked",
              "physical_keyboard_acceptance": False, "real_game_acceptance": False,
              "physical_audio_acceptance": False, "strict_t34_accepted": False,
              "strict_t43_accepted": False,
              "profile_helper_present": False, "audio_fixture_present": False}
    try:
        git(root, "diff", "--exit-code", "HEAD", "--", "rust")
        require(not git(root, "ls-files", "--others", "--exclude-standard", "--",
                        "rust/crates", "rust/fixtures", "rust/vendor", "rust/.cargo"),
                "Untracked Rust inputs are not bound to the stated commit")
        require(all(git(root, "ls-files", "--error-unmatch", path) for path in SOURCES),
                "Every source must be tracked by the stated commit")
        report["source_sha256"] = {path: sha(root / path) for path in SOURCES}
        report["source_guards"] = source_guards(root)
        report["rustc"] = subprocess.check_output(["rustc", "-Vv"], cwd=root / "rust", text=True, encoding="utf-8")
        require(report["rustc"].startswith("rustc 1.88.0 "), "Pinned Rust 1.88.0 is required")
        report["windows"] = platform.platform()
        executable = build(root, output.parent / (output.name + "-target"), logs, "manual", "pianino-neon", True)
        runtime = output / "runtime"
        runtime.mkdir()
        actual = runtime / "native-manual-owned-target-tests.exe"
        shutil.copyfile(executable, actual)
        require(sha(actual) == sha(executable), "Runtime differs from compiled executable")
        require(list(runtime.iterdir()) == [actual], "Unexpected companion/audio file in manual runtime")
        report["executable_sha256"] = sha(actual)
        fixture = output / "owned-target"
        started = time.monotonic()
        code, stdout, stderr = execute([str(actual), "--exact", NAME, "--ignored", "--nocapture", "--test-threads=1"],
            runtime, logs, "manual-native", dict(os.environ, RUST_BACKTRACE="0",
                PIANINO_MANUAL_NATIVE_DIR=str(fixture)), 90)
        report.update(exit_code=code, elapsed_seconds=time.monotonic() - started,
                      stdout_sha256=sha(logs / "manual-native.stdout.log"),
                      stderr_sha256=sha(logs / "manual-native.stderr.log"))
        validate_test(code, stdout, stderr)
        rows = observations((fixture / "observations.tsv").read_text(encoding="utf-8"))
        validate_observations(rows)
        report["observations"] = rows
        report["input"] = validate_input(*( (fixture / path).read_text(encoding="utf-8")
            for path in ("identity.tsv", "controller.tsv", "target.tsv")))
        report["live_captures"] = {name: validate_capture((fixture / (name + ".bmp")).read_bytes(),
            (fixture / (name + ".tsv")).read_text(encoding="utf-8"), report["input"]["target_hwnd"])
            for name in CAPTURES}
        require((fixture / "completed.txt").read_text(encoding="utf-8").splitlines() == list(FINISHED),
                "Owned process, foreign-focus guard or lease closure not confirmed")
        child_out = (fixture / "target.stdout.log").read_text(encoding="utf-8")
        child_err = (fixture / "target.stderr.log").read_text(encoding="utf-8")
        require("test " + CHILD + " ... ok" in child_out and
                "test result: ok. 1 passed; 0 failed; 0 ignored;" in child_out and
                "PN_MANUAL_OWNED_TARGET_CLOSED" in child_err and "panicked" not in child_err,
                "Owned target process did not complete normally")
        report["evidence_sha256"] = {str(path.relative_to(output)).replace("\\", "/"): sha(path)
            for path in sorted(fixture.rglob("*")) if path.is_file()}
        report["passed"] = True
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (output / "result.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def self_check() -> dict:
    """Negative controls for the evidence parser, never native acceptance."""
    rows = []
    hits = [0, 0, 1, 1, 1, 2, 3, 3, 0, 0, 0, 0, 0, 0]
    for index, stage in enumerate(STAGES):
        closed = stage in {"keyboard_stop_clean", "focus_loss_clean", "wide_stop_clean"}
        armed = stage in {"ready_noactivate", "drop_awaiting_start", "wide_ready"}
        paused = stage == "keyboard_pause"
        phase = "Closed" if closed else "AwaitingStart" if armed else "Paused" if paused else "Playing"
        state = "Stopped" if closed else "Armed" if armed else "Paused" if paused else "Playing"
        remaining = ([3, 3, 2, 2, 2, 1][index] if index < 6 else
                     61 if index >= 11 else 3)
        rows.append(dict(stage=stage, phase=phase, state=state,
            done=int(index in (6, 7)), total=3 if index < 11 else 1,
            hits=hits[index], total_notes=8 if index < 11 else 61, extras=0,
            remaining=remaining, hint_remaining=remaining, frame=100 if index in (6, 7) else 0,
            duration=1000, visible=int(not closed), foreground=int(stage != "focus_loss_clean"),
            cleanup=int(closed), completed=0, error=int(stage == "focus_loss_clean")))
    validate_observations(rows)
    controls = []
    for label, index, field, value in (
        ("held start credited", 1, "hits", 1),
        ("pause discarded partial", 3, "hits", 0),
        ("held resume credited", 4, "hits", 2),
        ("hint lost a key", 5, "hint_remaining", 0),
        ("keyboard stop not closed", 7, "phase", "Paused"),
        ("restart retained old guide", 8, "done", 1),
        ("focus loss remained playing", 9, "state", "Playing"),
        ("focus loss cleanup missing", 9, "cleanup", 0),
        ("overlay activated", 2, "foreground", 0),
        ("wide key omitted", 12, "hint_remaining", 60),
    ):
        invalid = copy.deepcopy(rows)
        invalid[index][field] = value
        try:
            validate_observations(invalid)
        except ValueError:
            controls.append(label)
        else:
            raise ValueError("Negative observation control accepted: " + label)
    pid, hwnd, marker = 200, 500, 0x504e4d31 ^ 200
    scans = [0x3c, 0x14, 0x3d, 0x16, 0x3d, 0x2a, 0x14, 0x3d, 0x3e, 0x3c, 0x3e]
    sent, got = [], []
    vk = {0x14: 0x54, 0x16: 0x55, 0x2a: 0x10, 0x3c: 0x71, 0x3d: 0x72, 0x3e: 0x73}
    for scan in scans:
        for down in (1, 0):
            sent.append([hwnd, scan, down, marker])
            lp = 1 | (scan << 16) | (0 if down else 0xc0000000)
            got.append([hwnd, 0x100 if down else 0x101, vk[scan], lp, marker])
    serial = lambda values: "".join("\t".join(map(str, row)) + "\n" for row in values)
    identity = f"abcdef\t100\t{pid}\t300\t{hwnd}\t501\n"
    validate_input(identity, serial(sent), serial(got))
    for label, column, value in (("unmarked product input", 4, 0), ("foreign target", 0, 999),
                                 ("E interaction input", 2, 0x45), ("wrong physical scan", 3, 1 | 0x12 << 16),
                                 ("duplicate attack", 3, 1 | 0x3c << 16 | 1 << 30)):
        invalid = copy.deepcopy(got)
        invalid[0][column] = value
        try:
            validate_input(identity, serial(sent), serial(invalid))
        except ValueError:
            controls.append(label)
        else:
            raise ValueError("Negative input control accepted: " + label)
    try:
        validate_input(identity, serial(sent), serial(got[:-1]))
    except ValueError:
        controls.append("missing receiver edge")
    else:
        raise ValueError("Incomplete receiver trace accepted")
    stdout = f"running 1 test\ntest {NAME} ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;\n"
    stderr = "".join("PN_MANUAL_TARGET_STAGE " + name + "\n" for name in STAGES)
    stderr += "PN_MANUAL_TARGET_OBSERVATION_COMPLETE\nPN_MANUAL_OWNER_DROP_JOINED\n"
    stderr += "".join("PN_MANUAL_LIVE_CAPTURE " + name + "\n" for name in CAPTURES)
    validate_test(0, stdout, stderr)
    try:
        validate_test(0, stdout, stderr.replace("PN_MANUAL_OWNER_DROP_JOINED", "missing"))
    except ValueError:
        controls.append("missing owner Drop boundary")
    else:
        raise ValueError("Missing Drop boundary accepted")
    width, height = 376, 66
    pixels = b"".join(struct.pack("<I", n % 16) for n in range(width * height))
    bitmap = b"BM" + struct.pack("<I", 54 + len(pixels)) + bytes(4)
    bitmap += struct.pack("<IIIiHHII", 54, 40, width, -height, 1, 32, 0, len(pixels)) + bytes(16) + pixels
    metadata = f"600\t{width}\t{height}\t{hwnd}\n"
    validate_capture(bitmap, metadata, hwnd)
    for label, invalid in (("truncated screenshot", bitmap[:-1]),
                           ("blank screenshot", bitmap[:54] + bytes(len(pixels)))):
        try:
            validate_capture(invalid, metadata, hwnd)
        except ValueError:
            controls.append(label)
        else:
            raise ValueError("Negative capture control accepted: " + label)
    return {"validator_self_check": True, "negative_controls": controls,
            "native_execution": False, "native_acceptance": False}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--self-check", action="store_true")
    args = parser.parse_args()
    if args.self_check:
        print(json.dumps(self_check(), indent=2))
    else:
        if args.root is None or args.output is None:
            parser.error("--root and --output are required")
        print(json.dumps(run(args.root.resolve(), args.output.resolve()), indent=2))
