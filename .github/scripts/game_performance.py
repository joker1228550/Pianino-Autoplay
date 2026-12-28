#!/usr/bin/env python3
"""Run fixed/adaptive coordinator controls and read owned fixed native evidence.

This receipt is separate from G9H1 launcher evidence: it covers the actual
coordinator in a test child, not ordinary Studio launch or physical input.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[2]
PREFIX = "acapella::game_performance::"
NATIVE = PREFIX + "native_tests::native_fixed_game_performance_completes_cancels_and_rejects_focus_loss"
CORE_TESTS = {PREFIX + "tests::" + name for name in (
    "adaptive_existing_short_native_source_has_one_admitted_phrase_without_fixed_fallback",
    "adaptive_source_eof_without_rest_waits_for_the_last_phrase_before_natural_completion",
    "adaptive_human_and_program_tails_preserve_source_and_require_strict_native_completion",
    "adaptive_stop_during_or_after_final_phrase_grace_remains_interrupted_with_no_extra_output",
    "adaptive_cancel_after_a_committed_change_releases_owned_keys_and_keeps_partial_history",
    "adaptive_same_owner_changes_only_future_edges_and_archives_the_actual_phrase_plan",
    "preparation_freezes_only_program_events_and_preserves_the_original_on_refusal",
    "explicit_future_start_scores_negative_input_without_dispatching_early",
    "accompaniment_cannot_score_itself_or_replay_a_missed_human_note",
    "scoring_grace_after_the_last_human_attack_blocks_premature_normal_close",
    "late_accepted_edge_keeps_its_output_obligation_and_never_sends_a_catchup_burst",
    "lost_delivery_ack_is_not_a_success_and_cleanup_uses_the_same_real_ledger",
    "lost_native_capture_never_claims_a_clean_release_of_unknown_keys",
    "document_change_stops_before_any_further_output",
    "cancelled_take_retains_negative_review_before_session_cancellation",
    "failed_clean_commit_keeps_completed_music_separate_from_accepted_history",
    "source_and_dispatch_clock_reversal_is_terminal_and_does_not_retry",
    "shifted_program_uses_frozen_edges_and_releases_shift_before_completion",
)}
PAYLOAD_TESTS = {PREFIX + "payload::tests::" + name for name in (
    "adaptive_payload_binds_all_allowed_variants_and_checks_actual_final_plan",
    "historical_binding_survives_a_new_attempt_but_changes_with_real_conditions",
    "payload_restores_exact_fixed_assignment_clock_and_pending_timing_at_every_speed",
    "payload_preserves_measured_profile_without_inventing_calibration_or_replanning",
    "payload_keeps_applied_project_edits_controls_unisons_and_percussion_projection",
    "payload_binds_document_timing_display_and_source_without_mutating_the_retained_take",
    "decoded_payload_rejects_changed_source_mapping_ownership_and_settings_even_with_a_new_digest",
    "bounded_reader_consumes_one_payload_and_refuses_truncation_or_oversized_admission",
    "capture_rejects_adaptive_used_or_cancelled_takes_before_a_replacement_can_be_admitted",
)}


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def native_cases(base):
    results = {}
    for name in ("normal", "cancel", "focus-loss"):
        folder = base / name
        row = json.loads((folder / "result.json").read_text(encoding="utf-8"))
        require(row["schema"] == "pianino.game-performance-native.v1", "wrong coordinator schema")
        receiver = int((folder / "receiver-pid.txt").read_text())
        require(type(row["child_pid"]) is int and row["child_pid"] > 0 and row["child_pid"] != receiver,
                "coordinator did not run in its own child")
        for flag in ("completed", "program_clean", "lease_clean", "deadline_failed", "failure"):
            require(type(row[flag]) is bool, f"nonboolean native fact: {flag}")
        for count in ("output_possible", "scheduler_total", "scheduler_delivered", "scheduler_skipped",
                      "scheduler_restored", "score_hits", "score_miss"):
            require(type(row[count]) is int and row[count] >= 0, f"invalid native counter: {count}")
        for flag in ("physical_input", "physical_game", "production_ui_launch"):
            require(row[flag] is False, "fixture scope was promoted")
        edges = []
        held = 0
        for line in (folder / "received.txt").read_text().splitlines():
            require(re.fullmatch(r"[0-9]+,[01]", line), "bad native edge")
            code, down = map(int, line.split(","))
            require(0 < code < 64, "bad native scan")
            require(bool(held & (1 << code)) != bool(down), "duplicate native edge")
            held = held | (1 << code) if down else held & ~(1 << code)
            edges.append((code, down))
        require(row["scheduler_total"] == 16 and row["scheduler_skipped"] == 0
                and row["scheduler_restored"] == 0, "frozen program plan changed")
        require(row["score_hits"] == 0, "injected accompaniment scored as Human")
        require(bool(row["output_possible"]) == (not row["program_clean"]), "incoherent output receipt")
        if name == "normal":
            require(row["completed"] and row["program_clean"] and row["lease_clean"], "normal take not accepted")
            require(not row["failure"] and not row["deadline_failed"], "normal take failed")
            require(row["scheduler_delivered"] == 16 and row["score_miss"] == 1, "wrong normal counters")
            require(len(edges) == 16 and sum(down for _, down in edges) == 8 and held == 0,
                    "native output differs from eight program notes")
        elif name == "cancel":
            require(not row["completed"] and row["program_clean"] and row["lease_clean"], "cancellation did not release output")
            require(not row["failure"] and len(edges) == 2 and held == 0, "cancel replayed output or failed cleanup")
            require(row["scheduler_delivered"] == 1, "cancel did not interrupt the held first note")
        else:
            require(not row["completed"] and row["failure"], "focus loss did not interrupt the take")
            require(not row["program_clean"] and not row["lease_clean"], "unknown focus-loss cleanup claimed success")
            require(row["scheduler_delivered"] == 1 and len(edges) == 1 and held != 0,
                    "focus loss emitted more output or lost the retained first note")
        results[name] = dict(receipt=row, receiver_pid=receiver, native_edges=edges,
                             receiver_held_before_fixture_teardown=held)
    return results


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--native", action="store_true")
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    require(re.fullmatch(r"[0-9a-f]{40}", args.commit), "exact commit required")
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip() == args.commit,
            "source commit differs")
    require(not subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True).strip(),
            "dirty source is not an exact coordinator proof")
    paths = sorted((ROOT / "rust/crates/neon/src/acapella/game_performance").rglob("*.rs"))
    paths += [ROOT / "rust/crates/neon/src/acapella/game_performance.rs", ROOT / "rust/crates/neon/src/acapella.rs",
              Path(__file__), ROOT / ".github/workflows/pianino-game-assist-supervisor.yml"]
    before = {str(path.relative_to(ROOT)): digest(path) for path in paths}
    evidence = dict(schema="pianino.game-performance.v1", source_commit=args.commit,
                    source_sha256=before, passed=False, native_executed=False,
                    physical_input=False, physical_game=False, production_ui_launch=False)
    base = [os.environ.get("CARGO", "cargo"), "test", "--frozen", "-p", "pianino-neon", "--lib"]

    def run(command, filename, expected, env=None):
        with (output / filename).open("wb") as stream:
            result = subprocess.run(command, cwd=ROOT / "rust", stdout=stream, stderr=subprocess.STDOUT,
                                    env=env, timeout=600)
        text = (output / filename).read_text(encoding="utf-8", errors="strict")
        if result.returncode:
            print("\n".join(text.splitlines()[-60:]), flush=True)
            for retained in sorted((output / "native").rglob("poll-observation.txt")):
                print(f"{retained.relative_to(output)}:\n{retained.read_text(encoding='utf-8')}", flush=True)
        require(result.returncode == 0, f"coordinator command failed: {filename}")
        passed = re.findall(r"^test (acapella::game_performance::\S+) \.\.\. ok$", text, re.M)
        require(len(passed) == expected and len(set(passed)) == expected, "wrong exact test set")
        require(f"test result: ok. {expected} passed; 0 failed; 0 ignored;" in text, "nonpassing coordinator test summary")
        return passed

    try:
        evidence["core_tests"] = run([*base, PREFIX + "tests::", "--", "--test-threads=1"], "core.log", len(CORE_TESTS))
        require(set(evidence["core_tests"]) == CORE_TESTS, "coordinator test identities changed")
        evidence["payload_tests"] = run([*base, PREFIX + "payload::tests::", "--", "--test-threads=1"],
                                        "payload.log", len(PAYLOAD_TESTS))
        require(set(evidence["payload_tests"]) == PAYLOAD_TESTS, "payload test identities changed")
        if args.native:
            require(os.name == "nt", "native coordinator proof requires Windows")
            native = output / "native"
            native.mkdir()
            env = dict(os.environ, PIANINO_GAME_PERFORMANCE_ARTIFACTS=str(native))
            evidence["native_tests"] = run([*base, NATIVE, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"], "native.log", 1, env)
            evidence["native_cases"] = native_cases(native)
            evidence["native_executed"] = True
        require({str(path.relative_to(ROOT)): digest(path) for path in paths} == before, "coordinator source changed")
        evidence["passed"] = True
        print(f"GAME_PERFORMANCE_PASS native={args.native} commit={args.commit}")
    finally:
        evidence["files_sha256"] = {str(path.relative_to(output)): digest(path) for path in sorted(output.rglob("*")) if path.is_file()}
        (output / "evidence.json").write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
