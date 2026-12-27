#!/usr/bin/env python3
"""Exercise the real fixed-Assist helper and retain exact returned results.

The native receiver belongs to the fixture. G9F2 is a result observation,
not a native FinalReceipt, a complete review journal or physical-game proof.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import traceback

ROOT = Path(__file__).resolve().parents[2]
PREFIX = "acapella::input::game_supervisor::performance::"
NATIVE = PREFIX + "native_tests::native_performance_helper_preserves_results_and_cleans_up_independently"
LAUNCHER = PREFIX + "native_tests::native_launcher_fixture"
CORE = {PREFIX + "tests::" + name for name in (
    "bounded_performance_frames_round_trip_and_reject_old_edge_transport",
    "source_binding_and_explicit_arm_control_each_observation_phase",
    "musical_progress_cannot_rewind_repeat_or_score_more_than_the_human_part",
    "child_musical_frames_preserve_preroll_and_cannot_rewind_disappear_or_skip_completion",
    "natural_completion_carries_actual_score_and_cannot_claim_a_local_journal_or_ranking",
    "cancellation_focus_fault_and_failed_storage_keep_distinct_terminal_facts",
    "a_transport_failure_still_retains_exact_final_cleanup_but_child_exit_proves_nothing",
    "cleanup_after_arm_without_armed_publication_remains_available_as_interruption_only",
    "terminal_results_bind_the_same_child_document_and_frozen_source",
)}
CASES = ("normal", "cancel", "focus-loss", "source-change", "watchdog", "pre-arm", "stale-arm")
CAUSES = (None, "Completed", "Cancelled", "ParentExited", "Watchdog", "InputClosed",
          "OutputClosed", "Protocol", "Coordinator")
SCANS = set(range(2, 12)) | set(range(16, 26)) | set(range(30, 39)) | {42, 54} | set(range(44, 51))
ALLOWED_MASK = sum(1 << code for code in SCANS)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def distinct(pairs):
    result = {}
    for name, value in pairs:
        require(name not in result, "duplicate JSON field")
        result[name] = value
    return result


def raw_final(raw):
    require(200 <= len(raw) <= 2064 and raw[:4] == b"G9F2"
            and int.from_bytes(raw[4:8], "little") == len(raw) - 16
            and raw[8] == 5 and raw[9:16] == bytes(7), "invalid bounded G9F2 final")
    body = raw[16:]
    generation, document = struct.unpack_from("<QQ", body)
    source_binding = body[16:48].hex()
    sequence, frame, points, combo, best_combo = struct.unpack_from("<QqqQQ", body, 48)
    frame = None if frame == -(1 << 63) else frame
    perfect, great, good, miss, wrong = struct.unpack_from("<IIIII", body, 88)
    epoch = struct.unpack_from("<Q", body, 108)[0]
    flags = body[116:124]
    require(1 <= flags[0] <= 8 and all(value in (0, 1) for value in flags[1:6])
            and flags[6:] == bytes(2), "invalid final flags")
    remaining, total, processed, delivered, skipped, restored, lag = struct.unpack_from("<7Q", body, 124)
    at = 180
    texts = []
    for _ in range(2):
        require(at + 2 <= len(body), "truncated result diagnostic")
        size = int.from_bytes(body[at:at + 2], "little")
        at += 2
        require(size <= 512 and at + size <= len(body), "unbounded result diagnostic")
        value = body[at:at + size].decode("utf-8")
        require("\0" not in value, "NUL in result diagnostic")
        texts.append(value or None)
        at += size
    require(at == len(body), "trailing final data")
    hits = perfect + great + good
    require(frame is None or -2_890_094 <= frame <= 44_100 * (4 * 3600 + 1), "unbounded musical frame")
    require(frame is not None or (points == combo == best_combo == hits == miss == wrong == 0),
            "unstarted observation already scored")
    weight = 100 * perfect + 75 * great + 50 * good
    require(generation > 0 and document > 0 and epoch > 0 and sequence > 0
            and source_binding != "00" * 32, "missing exact run identity")
    require(0 <= points <= 4 * weight and points >= weight and combo <= best_combo <= hits,
            "impossible musical result")
    require(2 <= total <= 1_000_000 and processed <= total and delivered <= total
            and skipped == restored == 0 and remaining & ~ALLOWED_MASK == 0,
            "invalid fixed scheduler or retained ownership")
    complete, clean_lease, storage_error = map(bool, flags[1:4])
    require(not (remaining and (clean_lease or storage_error))
            and not (clean_lease and storage_error), "incoherent cleanup facts")
    require(complete is (flags[0] == 1), "cause invents completion")
    if complete:
        require(remaining == 0 and clean_lease and not storage_error and texts[0] is None
                and processed == delivered == total and flags[5] == 0 and frame is not None and frame >= 0,
                "incomplete output promoted to completion")
    return dict(generation=generation, document=document, binding=source_binding, sequence=sequence,
                epoch=epoch, musical_frame=frame, completed=complete, cause=CAUSES[flags[0]],
                program_clean=remaining == 0, lease_clean=clean_lease, storage_error=storage_error,
                output_possible=remaining, scheduler_total=total, scheduler_processed=processed,
                scheduler_delivered=delivered, scheduler_skipped=skipped, scheduler_restored=restored,
                max_due_lag_frames=lag, deadline_failed=bool(flags[5]), score_hits=hits, score_miss=miss,
                score_wrong=wrong, detail_captured=bool(flags[4]), failure=texts[0] is not None,
                failure_text=texts[0], archive_error=texts[1])


def check_tests(text, expected):
    names = re.findall(r"^test (\S+) \.\.\.", text, re.M)
    require(len(names) == len(expected) and set(names) == expected, "unexpected exact test selection")
    require(re.findall(r"^running (\d+) tests?$", text, re.M) == [str(len(expected))], "empty test selection")
    require(re.findall(r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured;",
                       text, re.M) == [(str(len(expected)), "0", "0", "0")], "incomplete test execution")


def native_cases(base):
    require(sorted(path.name for path in base.iterdir()) == sorted(CASES), "native cases changed")
    results = {}
    for name in CASES:
        folder = base / name
        row = json.loads((folder / "result.json").read_text(encoding="utf-8"), object_pairs_hook=distinct)
        require(row["schema"] == "pianino.game-performance-helper-native.v2", "wrong native schema")
        for field in ("physical_input", "physical_game", "production_ui_launch"):
            require(row[field] is False, "native fixture scope promoted")
        receiver = int((folder / "receiver-pid.txt").read_text())
        for field in ("launcher_pid", "child_pid"):
            require(type(row[field]) is int and row[field] > 0, "invalid process identity")
        require(len({receiver, row["launcher_pid"], row["child_pid"]}) == 3, "helper is not an independent process")
        caps = list(map(int, (folder / "caps").read_text().split()))
        require(len(caps) == 3 and caps[0] == row["child_pid"] and min(caps) > 0, "retained capabilities differ")
        require((folder / "continue").read_bytes() == b"1", "ARM preparation barrier missing")
        binding = (folder / "source-binding.txt").read_text().split()
        require(len(binding) == 3 and binding[0] == "77" and re.fullmatch(r"[0-9a-f]{64}", binding[1])
                and binding[1] != "00" * 32 and binding[2] == "251414", "exact source binding missing")
        check_tests((folder / "launcher.stdout.log").read_text(encoding="utf-8"), {LAUNCHER})
        require(not (folder / "launcher.stderr.log").read_text(encoding="utf-8").strip(), "launcher failed")
        require(not (folder / "other-received.txt").read_bytes(), "output reached a different window")
        edges, held = [], 0
        for line in (folder / "received.txt").read_text().splitlines():
            require(re.fullmatch(r"[0-9]+,[01]", line), "invalid receiver edge")
            code, down = map(int, line.split(","))
            require(code in SCANS and bool(held & (1 << code)) != bool(down), "invalid or repeated native edge")
            held = held | (1 << code) if down else held & ~(1 << code)
            edges.append((code, down))
        exit_code = int((folder / "helper-exit.txt").read_text())
        marker = folder / "profile/active-session.p09"
        if name in ("pre-arm", "stale-arm"):
            require(row["pre_arm_refused"] is True and row["output_possible"] is False
                    and row["terminal_claimed"] is False, "pre-arm refusal fabricated a terminal result")
            require(not edges and not marker.exists() and not (folder / "result.bin").exists()
                    and exit_code == 72, "pre-arm refusal started output or lease")
            results[name] = dict(receipt=row, receiver_pid=receiver, native_edges=edges, child_exit=exit_code)
            continue
        returned = raw_final((folder / "result.bin").read_bytes())
        require(returned["binding"] == binding[1] and returned["document"] == int(binding[0]),
                "final refers to a different frozen source")
        require(type(row["source_duration_frames"]) is int and row["source_duration_frames"] == int(binding[2]),
                "original end marker changed")
        require(type(row["musical_frame"]) is int and row["musical_frame"] <= row["source_duration_frames"] + 44100,
                "child musical position absent or beyond terminal envelope")
        positions = []
        for line in (folder / "progress.txt").read_text().splitlines():
            require(re.fullmatch(r"[0-9]+,-?[0-9]+", line), "missing child progress frame")
            sequence, frame = map(int, line.split(","))
            require(sequence > 0 and -2_890_094 <= frame <= row["source_duration_frames"] + 44100,
                    "invalid child progress position")
            if positions:
                require(sequence > positions[-1][0] and frame >= positions[-1][1], "child playhead rewound")
            positions.append((sequence, frame))
        require(positions and any(frame < 0 for _, frame in positions)
                and positions[-1][0] < returned["sequence"] and positions[-1][1] <= returned["musical_frame"],
                "real child preroll/progress/terminal ordering missing")
        for field in ("generation", "document", "epoch", "output_possible", "scheduler_total",
                      "scheduler_processed", "scheduler_delivered", "scheduler_skipped", "scheduler_restored",
                      "score_hits", "score_miss"):
            require(type(row[field]) is int and row[field] >= 0, "invalid returned counter")
        for field in ("completed", "program_clean", "lease_clean", "storage_error", "deadline_failed",
                      "detail_captured", "detail_available", "failure"):
            require(type(row[field]) is bool, "invalid returned boolean")
        for field in set(row) & set(returned):
            require(row[field] == returned[field], f"summary differs from actual G9F2 final: {field}")
        require(row["document"] == 77 and row["score_hits"] == 0 and row["detail_available"] is False,
                "wrong source, self-scoring or invented detailed review")
        require(row["scheduler_total"] == 16 and row["scheduler_skipped"] == row["scheduler_restored"] == 0,
                "the frozen fixed assignment changed")
        require(row["detail_captured"] is (name == "normal"), "empty interrupted prefix became a journal")
        require(row["score_miss"] == (1 if name == "normal" else 0), "future Human attack scored after interruption")
        expected_cause = {"normal": "Completed", "cancel": "Cancelled", "focus-loss": "Coordinator",
                          "source-change": "Cancelled", "watchdog": "Watchdog"}[name]
        require(row["cause"] == expected_cause and row["completed"] is (name == "normal"), "wrong terminal cause")
        if name == "normal":
            require(exit_code == 0 and len(edges) == 16 and sum(down for _, down in edges) == 8
                    and row["scheduler_delivered"] == 16 and not row["failure"]
                    and row["musical_frame"] >= row["source_duration_frames"], "normal source did not complete")
        elif name == "focus-loss":
            require(exit_code == 73 and len(edges) == 1 and row["scheduler_delivered"] == 1
                    and held == row["output_possible"] != 0 and row["failure"]
                    and not row["lease_clean"] and marker.read_bytes() == b"PNP09S01A",
                    "focus loss hid retained ownership or sent an unsafe Up")
        else:
            require(exit_code == 72, "independent interruption failed")
            if name != "watchdog":
                require(len(edges) == 2 and row["scheduler_delivered"] == 1 and not row["failure"],
                        "cancellation replayed output or lost guarded Up")
            else:
                require(len(edges) >= 2 and row["failure"], "watchdog did not independently end the take")
        if name != "focus-loss":
            require(held == row["output_possible"] == 0 and row["program_clean"] and row["lease_clean"]
                    and not row["storage_error"] and marker.read_bytes() == b"PNP09S01C",
                    "final cleanup was not confirmed before fixture teardown")
        results[name] = dict(receipt=row, raw_result=returned, receiver_pid=receiver, native_edges=edges,
                             child_exit=exit_code, receiver_held_before_fixture_teardown=held,
                             child_progress_positions=positions)
    return results


def incomplete_native_facts(base):
    """Retain observations from a failed run without accepting any case."""
    facts = {}
    for name in CASES:
        folder = base / name
        if not folder.is_dir():
            continue
        row = {"accepted": False}
        returned = folder / "result.bin"
        if returned.is_file():
            try:
                row["returned_final"] = raw_final(returned.read_bytes())
            except (ValueError, UnicodeError, struct.error) as error:
                row["invalid_final"] = str(error)
        for filename in ("helper-exit.txt", "received.txt", "other-received.txt", "launcher.stderr.log"):
            path = folder / filename
            if path.is_file():
                row[filename] = path.read_text(encoding="utf-8", errors="replace")[-8192:]
        facts[name] = row
    return facts


def self_test():
    body = (struct.pack("<QQ", 1, 77) + bytes([3]) * 32 + struct.pack("<QqqQQ5IQ", 1, 251414, 0, 0, 0, 0, 0, 0, 1, 0, 7)
            + bytes((1, 1, 1, 0, 1, 0, 0, 0)) + struct.pack("<7Q", 0, 16, 16, 16, 0, 0, 0) + bytes(4))
    sample = bytearray(b"G9F2" + struct.pack("<I", len(body)) + bytes((5,)) + bytes(7) + body)
    require(raw_final(sample)["completed"] is True, "positive final reader fixture")
    rejected = 0
    corruptions = ((0, b"X"), (3, b"1"), (8, b"\x04"), (9, b"\x01"), (16, bytes(8)),
                   (64, bytes(8)), (72, struct.pack("<q", -(1 << 63))),
                   (72, struct.pack("<q", -2_890_095)), (72, struct.pack("<q", (1 << 63) - 1)),
                   (124, bytes(8)), (132, b"\x00"), (133, b"\x02"),
                   (138, b"\x01"), (140, struct.pack("<Q", 1)),
                   (156, struct.pack("<Q", 15)), (164, struct.pack("<Q", 17)))
    for at, value in corruptions:
        bad = sample.copy()
        bad[at:at + len(value)] = value
        try:
            raw_final(bad)
        except (ValueError, UnicodeError, struct.error):
            rejected += 1
        else:
            raise AssertionError(f"corrupt final accepted at {at}")
    for end in range(len(sample)):
        try:
            raw_final(sample[:end])
        except (ValueError, UnicodeError, struct.error):
            pass
        else:
            raise AssertionError(f"truncated final accepted at {end}")
    return dict(valid=1, corruptions_rejected=rejected, truncations_rejected=len(sample))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--native", action="store_true")
    parser.add_argument("--self-test-only", action="store_true")
    args = parser.parse_args()
    reader_tests = self_test()
    if args.self_test_only:
        print("G9F2_READER_PASS", json.dumps(reader_tests, sort_keys=True))
        return
    require(args.output is not None and args.commit is not None, "output and exact commit required")
    require(re.fullmatch(r"[0-9a-f]{40}", args.commit), "exact commit required")
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip() == args.commit,
            "source commit differs")
    require(not subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True).strip(),
            "dirty source is not an exact helper proof")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    paths = sorted((ROOT / "rust/crates/neon/src/acapella").rglob("*.rs"))
    for package in ("assist", "midi", "preview"):
        paths += sorted((ROOT / f"rust/crates/{package}/src").rglob("*.rs"))
    paths += [ROOT / "rust/crates/neon/src/main.rs", ROOT / "rust/crates/neon/src/acapella.rs",
              ROOT / "rust/crates/neon/src/keys.rs", Path(__file__),
              ROOT / ".github/workflows/pianino-game-assist-supervisor.yml"]
    before = {str(path.relative_to(ROOT)): digest(path) for path in paths}
    evidence = dict(schema="pianino.game-performance-helper.v2", source_commit=args.commit,
                    source_sha256=before, reader_tests=reader_tests, passed=False, native_executed=False,
                    physical_input=False, physical_game=False, production_ui_launch=False)
    cargo = os.environ.get("CARGO", "cargo")
    base = [cargo, "test", "--frozen", "-p", "pianino-neon", "--lib"]

    def run(command, filename, expected=None, env=None):
        with (output / filename).open("wb") as stream:
            result = subprocess.run(command, cwd=ROOT / "rust", stdout=stream, stderr=subprocess.STDOUT,
                                    env=env, timeout=600)
        require(result.returncode == 0, f"helper command failed: {filename}")
        text = (output / filename).read_text(encoding="utf-8")
        if expected is not None:
            check_tests(text, expected)
        return text

    try:
        run([*base, PREFIX + "tests::", "--", "--test-threads=1"], "core.log", CORE)
        evidence["core_tests"] = sorted(CORE)
        if args.native:
            require(os.name == "nt", "native performance helper requires Windows")
            run([cargo, "build", "--frozen", "-p", "pianino-neon", "--bin", "pianino-neon"], "build.log")
            target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
            if not target.is_absolute():
                target = ROOT / "rust" / target
            executable = (target / "debug/pianino-neon.exe").resolve()
            require(executable.is_file(), "built production helper is absent")
            executable_hash = digest(executable)
            evidence["executable_sha256"] = executable_hash
            guard_results = []
            for flags in (("--game-performance-owner-v1",),
                          ("--game-performance-owner-v2", "unexpected"),
                          ("--game-performance-owner-v2", "--game-input-owner-v1")):
                result = subprocess.run([str(executable), *flags], input=b"", stdout=subprocess.PIPE,
                                        stderr=subprocess.PIPE, timeout=10)
                require(result.returncode == 2 and not result.stdout, "malformed helper flags reached UI")
                guard_results.append(dict(arguments=flags, exit=result.returncode))
            evidence["entry_guards"] = guard_results
            native = output / "native"
            native.mkdir()
            env = dict(os.environ, PIANINO_GAME_SUPERVISOR_EXE=str(executable),
                       PIANINO_GAME_PERFORMANCE_HELPER_ARTIFACTS=str(native))
            run([*base, NATIVE, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"],
                "native.log", {NATIVE}, env)
            evidence["native_cases"] = native_cases(native)
            require(digest(executable) == executable_hash, "production helper changed")
            evidence["native_executed"] = True
        require({str(path.relative_to(ROOT)): digest(path) for path in paths} == before, "helper sources changed")
        require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip() == args.commit,
                "checked-out commit changed")
        evidence["passed"] = True
        print(f"GAME_PERFORMANCE_HELPER_PASS native={args.native} commit={args.commit}")
    except BaseException:
        evidence["failure"] = traceback.format_exc()
        if args.native:
            evidence["incomplete_native_facts"] = incomplete_native_facts(output / "native")
            print("GAME_PERFORMANCE_HELPER_FAILURE_FACTS",
                  json.dumps(evidence["incomplete_native_facts"], ensure_ascii=False, sort_keys=True), flush=True)
        raise
    finally:
        evidence["files_sha256"] = {str(path.relative_to(output)): digest(path)
                                     for path in sorted(output.rglob("*")) if path.is_file()}
        (output / "evidence.json").write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
