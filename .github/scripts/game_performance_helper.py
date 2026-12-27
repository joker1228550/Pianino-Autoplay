#!/usr/bin/env python3
"""Exercise the real fixed-Assist helper and retain exact returned results.

The native receiver belongs to the fixture. G9F3 is a result observation,
not a native FinalReceipt, authority to create a local record or physical-game proof.
"""
import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import traceback
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
from attempt_review_receipt import SELF_FIXTURE, decode_detail, encode_test_detail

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
    "actual_game_detail_rejects_changed_source_plan_score_and_outcome",
    "game_review_publication_keeps_partial_details_and_never_writes_local_records",
    "game_final_allocation_is_bounded_before_reading_or_allocating_a_review",
)}
CASES = ("normal", "partial", "cancel", "focus-loss", "source-change", "watchdog", "pre-arm", "stale-arm")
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


def snapshot_digest(snapshot):
    return hashlib.sha256(json.dumps(snapshot, sort_keys=True, separators=(",", ":")).encode("utf-8")).hexdigest()


def raw_final(raw):
    require(204 <= len(raw) <= 2064 + 8 * 1024 * 1024 and raw[:4] == b"G9F3"
            and int.from_bytes(raw[4:8], "little") == len(raw) - 16
            and raw[8] == 5 and raw[9:16] == bytes(7), "invalid bounded G9F3 final")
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
    require(at + 4 <= len(body), "missing bounded game review length")
    review_size = int.from_bytes(body[at:at + 4], "little")
    at += 4
    require(review_size <= 8 * 1024 * 1024 and at + review_size == len(body), "game review size/trailing data")
    review_raw = bytes(body[at:])
    review = decode_detail(review_raw) if review_size else None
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
    require(not (flags[4] == 1 and remaining == 0 and clean_lease and not storage_error
                 and texts[1] is None and review is None), "captured journal silently dropped")
    if review is not None:
        snapshot = review["snapshot"]
        reached = -snapshot["reached_before_source"] if snapshot.get("reached_before_source") else snapshot["reached_frame"]
        require(flags[4] == 1 and remaining == 0 and clean_lease and not storage_error and texts[1] is None,
                "game review without confirmed cleanup or complete archive")
        require(review["snapshot"]["plan"]["mode"] == 4 and snapshot["outcome"] == (1 if complete else 2)
                and reached == frame and snapshot["score"] == dict(points=points, combo=combo,
                    best_combo=best_combo, results=[perfect, great, good, miss, wrong]),
                "detailed journal disagrees with terminal observations")
    return dict(generation=generation, document=document, binding=source_binding, sequence=sequence,
                epoch=epoch, musical_frame=frame, completed=complete, cause=CAUSES[flags[0]],
                program_clean=remaining == 0, lease_clean=clean_lease, storage_error=storage_error,
                output_possible=remaining, scheduler_total=total, scheduler_processed=processed,
                scheduler_delivered=delivered, scheduler_skipped=skipped, scheduler_restored=restored,
                max_due_lag_frames=lag, deadline_failed=bool(flags[5]), score_hits=hits, score_miss=miss,
                score_wrong=wrong, detail_captured=bool(flags[4]), failure=texts[0] is not None,
                failure_text=texts[0], archive_error=texts[1], detail_available=review is not None,
                review_sha256=hashlib.sha256(review_raw).hexdigest() if review is not None else None,
                review_context={key: value.hex() for key, value in review["context"].items()} if review else None,
                review_plan_sha256=review["plan_sha256"] if review else None,
                review_id=review["id"] if review else None,
                review_created_ms=review["created_ms"] if review else None,
                review_snapshot_sha256=snapshot_digest(review["snapshot"]) if review else None)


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
        require(row["schema"] == "pianino.game-performance-helper-native.v3", "wrong native schema")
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
        require(len(binding) == 7 and binding[0] == "77" and re.fullmatch(r"[0-9a-f]{64}", binding[1])
                and binding[1] != "00" * 32 and binding[2] == "251414"
                and all(re.fullmatch(r"[0-9a-f]{64}", value) and value != "00" * 32 for value in binding[3:]),
                "exact source binding missing")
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
            require(row[field] == returned[field], f"summary differs from actual G9F3 final: {field}")
        has_detail = name in ("normal", "partial")
        require(row["document"] == 77 and row["score_hits"] == 0 and row["detail_available"] is has_detail,
                "wrong source, self-scoring or invented detailed review")
        require(row["scheduler_total"] == 16 and row["scheduler_skipped"] == row["scheduler_restored"] == 0,
                "the frozen fixed assignment changed")
        if returned["detail_available"]:
            require(returned["review_context"] == dict(zip(("source", "project", "input"), binding[3:6]))
                    and returned["review_plan_sha256"] == binding[6], "review source/conditions/plan binding changed")
            saved = list((folder / "Practice/AttemptReviews").glob("*.pnreview"))
            require(len(saved) == 1, "game review not published exactly once")
            detail = decode_detail(saved[0].read_bytes())
            require(detail["snapshot"]["plan"]["mode"] == 4 and detail["plan_sha256"] == binding[6]
                    and {key: value.hex() for key, value in detail["context"].items()} == returned["review_context"]
                    and detail["snapshot"]["outcome"] == (1 if name == "normal" else 2)
                    and detail["id"] == returned["review_id"] and detail["created_ms"] == returned["review_created_ms"]
                    and snapshot_digest(detail["snapshot"]) == returned["review_snapshot_sha256"]
                    and detail["title"] == "Game Assist native exercise",
                    "published game review differs")
        else:
            require(not (folder / "Practice").exists(), "empty prefix created history")
        require(not (folder / "Practice/Records").exists() and not (folder / "Practice/practice.pnh").exists(),
                "game review modified local records or summaries")
        require(row["detail_captured"] is has_detail, "empty interrupted prefix became a journal")
        require(row["score_miss"] == int(has_detail), "future Human attack scored after interruption")
        expected_cause = {"normal": "Completed", "partial": "Cancelled", "cancel": "Cancelled", "focus-loss": "Coordinator",
                          "source-change": "Cancelled", "watchdog": "Watchdog"}[name]
        require(row["cause"] == expected_cause and row["completed"] is (name == "normal"), "wrong terminal cause")
        if name == "normal":
            require(exit_code == 0 and len(edges) == 16 and sum(down for _, down in edges) == 8
                    and row["scheduler_delivered"] == 16 and not row["failure"]
                    and row["musical_frame"] >= row["source_duration_frames"], "normal source did not complete")
        elif name == "partial":
            require(exit_code == 72 and len(edges) == 16 and row["scheduler_delivered"] == 16
                    and row["musical_frame"] < row["source_duration_frames"] and not row["failure"],
                    "partial journal did not preserve interruption before the source end")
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
            + bytes((1, 1, 1, 0, 0, 0, 0, 0)) + struct.pack("<7Q", 0, 16, 16, 16, 0, 0, 0) + bytes(8))
    sample = bytearray(b"G9F3" + struct.pack("<I", len(body)) + bytes((5,)) + bytes(7) + body)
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
    return dict(valid=1, corruptions_rejected=rejected, truncations_rejected=len(sample),
                detailed_journal=review_self_test())


def review_self_test():
    """Independent format/score mutations; no product output or physical input."""
    legacy = (ROOT / SELF_FIXTURE).read_bytes()
    detail = decode_detail(legacy)
    require(encode_test_detail(detail) == legacy, "PNREVIEW1 golden bytes changed")
    detail["snapshot"]["plan"].update(mode=4, virtual_keys=True)
    complete_raw = encode_test_detail(detail)
    complete = decode_detail(complete_raw)
    require(complete_raw[:9] == b"PNREVIEW3" and encode_test_detail(complete) == complete_raw,
            "game detail round trip")
    partial = copy.deepcopy(complete)
    partial["snapshot"].update(outcome=2, reached_frame=0, reached_before_source=220,
        score=dict(points=0, combo=0, best_combo=0, results=[0, 0, 0, 0, 1]),
        events=[dict(id=1, grade=4, attack_id=None, expected_frame=None, actual_frame=None,
                     actual_before_source=441, expected_pitch=None, actual_pitch=55, error_ms=None)])
    partial_raw = encode_test_detail(partial)
    require(decode_detail(partial_raw)["snapshot"] == partial["snapshot"], "signed game interruption lost")
    local_signed = copy.deepcopy(partial)
    local_signed["snapshot"]["plan"]["mode"] = 2
    local_raw = encode_test_detail(local_signed)
    require(local_raw[:9] == b"PNREVIEW2" and encode_test_detail(decode_detail(local_raw)) == local_raw,
            "PNREVIEW2 signed compatibility changed")

    def packet(value, raw):
        snapshot = value["snapshot"]
        score = snapshot["score"]
        completed = snapshot["outcome"] == 1
        frame = -snapshot["reached_before_source"] if snapshot.get("reached_before_source") else snapshot["reached_frame"]
        body = (struct.pack("<QQ", 1, 77) + bytes([3]) * 32
                + struct.pack("<QqqQQ5IQ", 1, frame, score["points"], score["combo"], score["best_combo"],
                              *score["results"], 7)
                + bytes((1 if completed else 2, int(completed), 1, 0, 1, 0, 0, 0))
                + struct.pack("<7Q", 0, 16, 16 if completed else 1, 16 if completed else 1, 0, 0, 0)
                + bytes(4) + struct.pack("<I", len(raw)) + raw)
        return b"G9F3" + struct.pack("<I", len(body)) + bytes((5,)) + bytes(7) + body

    finished, interrupted = packet(complete, complete_raw), packet(partial, partial_raw)
    require(raw_final(finished)["detail_available"] and raw_final(interrupted)["musical_frame"] == -220,
            "complete/signed interrupted final reader fixture")
    bad_values = []
    for key in ("mode", "virtual_keys", "outcome", "reached_before_source", "score", "events"):
        bad = copy.deepcopy(partial)
        snapshot = bad["snapshot"]
        if key == "mode": snapshot["plan"][key] = 1
        elif key == "virtual_keys": snapshot["plan"][key] = False
        elif key == "outcome": snapshot[key] = 1
        elif key == "reached_before_source": snapshot[key] = 0
        elif key == "score": snapshot[key]["results"][4] = 0
        else: snapshot[key].append(copy.deepcopy(snapshot[key][0]))
        bad_values.append(packet(partial, encode_test_detail(bad)))
    relabelled = b"PNREVIEW2" + complete_raw[9:-32]
    bad_values += [packet(complete, relabelled + hashlib.sha256(relabelled).digest()),
                   packet(complete, complete_raw[:-1]), packet(complete, complete_raw + b"x"),
                   packet(complete, bytes(len(complete_raw)))]
    bad = bytearray(finished)
    bad[104:108] = (7).to_bytes(4, "little")  # Terminal Perfect disagrees with actual journal.
    bad_values.append(bad)
    bad = bytearray(finished)
    bad[134] = 0  # Detail cannot precede confirmed durable cleanup.
    bad_values.append(bad)
    bad = bytearray(finished)
    bad[200:204] = (8 * 1024 * 1024 + 1).to_bytes(4, "little")
    bad_values.append(bad)
    bad_values.append(finished + b"x")
    for bad in bad_values:
        try:
            raw_final(bad)
        except (ValueError, UnicodeError, struct.error):
            pass
        else:
            raise AssertionError("corrupt detailed final accepted")
    for end in range(len(finished)):
        try:
            raw_final(finished[:end])
        except (ValueError, UnicodeError, struct.error):
            pass
        else:
            raise AssertionError(f"truncated detailed final accepted at {end}")
    return dict(valid=4, rehashed_and_transport_negatives=len(bad_values),
                truncated_finals_rejected=len(finished), legacy_sha256=hashlib.sha256(legacy).hexdigest())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--native", action="store_true")
    parser.add_argument("--self-test-only", action="store_true")
    args = parser.parse_args()
    reader_tests = self_test()
    if args.self_test_only:
        print("G9F3_READER_PASS", json.dumps(reader_tests, sort_keys=True))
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
              ROOT / "rust/crates/neon/src/keys.rs", ROOT / "rust/crates/neon/src/lib.rs",
              ROOT / "rust/crates/neon/src/session/attempt_review.rs",
              ROOT / "rust/baseline/tools/attempt_review_receipt.py", Path(__file__),
              ROOT / "rust/baseline/tools/accessibility_receipt.py",
              ROOT / "rust/baseline/tools/appearance_receipt.py",
              ROOT / "rust/baseline/tools/browser_receipt.py",
              ROOT / "rust/baseline/tools/midi_output_receipt.py",
              ROOT / "rust/scripts/check_performance_import.py", ROOT / SELF_FIXTURE,
              ROOT / ".github/workflows/pianino-game-assist-supervisor.yml"]
    before = {str(path.relative_to(ROOT)): digest(path) for path in paths}
    evidence = dict(schema="pianino.game-performance-helper.v3", source_commit=args.commit,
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
                          ("--game-performance-owner-v2",),
                          ("--game-performance-owner-v3", "unexpected"),
                          ("--game-performance-owner-v3", "--game-input-owner-v1")):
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
