"""Verify the non-injected input boundary without enabling a live game route.

The native test sends only paired input to its own local receiver windows.
An independent receipt reader requires actual injected callbacks and zero
published human events. Linux checks the core filter, queue and watermark.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import traceback

ROOT = Path(__file__).resolve().parents[2]
PREFIX = "acapella::assist_input::tests::"
CORE = {
    PREFIX + name for name in (
        "logical_chords_polling_is_not_used_as_non_injected_provenance",
        "all_injected_flags_leave_score_modifiers_repeat_state_and_highlight_unchanged",
        "initial_note_and_shift_holds_need_release_before_any_new_attack",
        "both_physical_shifts_and_release_pitch_are_independent_of_program_shift",
        "only_mapped_piano_positions_and_shift_enter_the_bounded_source",
        "command_modifier_bursts_and_initial_holds_never_become_music_after_drain",
        "focus_loss_at_capture_or_before_batch_publication_is_terminal",
        "stop_and_old_epoch_cannot_score_or_operate_the_next_observer",
        "watermark_prevents_a_delayed_callback_from_following_advance_now",
        "overflow_reversed_time_and_invalid_metadata_never_publish_partial_batches",
        "program_gate_is_bound_once_and_catches_callback_before_human_publication",
        "program_callbacks_and_unknown_ack_keep_cleanup_state_without_human_events",
        "initial_quarantine_and_alt_context_revoke_program_before_send",
        "secondary_capture_failure_revokes_cleanup_despite_the_first_terminal_reason",
    )
}
COLLISION_PREFIX = "acapella::game_collision::tests::"
COLLISION = {
    COLLISION_PREFIX + name for name in (
        "unrelated_white_holds_are_allowed_but_same_key_and_either_shift_are_not",
        "global_shift_collides_in_both_directions_and_same_shift_is_not_shared",
        "published_reservation_catches_a_callback_before_send_without_fabricating_up",
        "callback_inside_native_send_revokes_acceptance_while_retaining_possible_ownership",
        "unknown_partial_and_panicking_sends_retain_holds_until_an_exact_release_ack",
        "confirmed_zero_delivery_is_distinct_from_unknown_and_never_revives_the_epoch",
        "exact_tickets_reject_stale_epochs_duplicates_and_overlapping_operations",
        "stop_allows_only_known_cleanup_and_lost_capture_or_focus_keeps_the_obligation",
        "command_clock_mapping_and_modifier_release_guards_preserve_the_same_scope",
    )
}
WINDOWS_PREFIX = "acapella::assist_input::windows::tests::"
ABI = WINDOWS_PREFIX + "low_level_metadata_and_message_layout_match_windows_abi"
NATIVE = WINDOWS_PREFIX + "native_program_input_is_observed_as_injected_and_never_published_as_human"
MARKER = (
    r"GAME_ASSIST_NON_INJECTED_NATIVE_PASS injected_observed=(\d+) "
    r"human_events=(\d+) stop_terminal=(\w+) focus_terminal=(\w+) guarded_cleanup=(\w+) "
    r"drop_elapsed_ms=(\d+) pending_retained=(\w+) "
    r"hardware_acceptance=(\w+) live_integration=(\w+)"
)


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def fingerprint(path):
    return sha256(path.read_bytes()).hexdigest()


def check_tests(text, expected):
    names = re.findall(r"^test (\S+) \.\.\.", text, re.MULTILINE)
    require(len(names) == len(expected) and set(names) == expected,
            "missing, duplicated or unexpected test name")
    running = re.findall(r"^running (\d+) tests?$", text, re.MULTILINE)
    require(running == [str(len(expected))], "empty or wrong test selection")
    summaries = re.findall(
        r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured;",
        text, re.MULTILINE)
    require(summaries == [(str(len(expected)), "0", "0", "0")],
            "test result was not a complete passing execution")


def check_native(text):
    check_tests(text, {NATIVE})
    observations = re.findall(MARKER, text)
    require(len(observations) == 1, "native observation missing or duplicated")
    injected, human, stopped, focus, cleanup, drop_ms, retained, hardware, integrated = observations[0]
    require(int(injected) >= 6, "the native hook did not observe actual injected events")
    require(int(human) == 0, "injected output leaked into human observations")
    require((stopped, focus, cleanup, retained, hardware, integrated) == ("true", "true", "true", "true", "false", "false"),
            "native lifecycle or evidence scope changed")
    require(int(drop_ms) < 1000, "observer Drop waited for unresolved cleanup")
    return dict(injected_observed=int(injected), human_events=int(human),
                stop_terminal=True, focus_terminal=True, guarded_cleanup=True,
                drop_elapsed_ms=int(drop_ms), pending_retained=True,
                hardware_acceptance=False, live_integration=False)


def reader_negative_checks():
    def receipt(names, extra=""):
        return (f"running {len(names)} tests\n" +
                "".join(f"test {name} ... ok\n" for name in names) + extra +
                f"test result: ok. {len(names)} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n")
    core = receipt(sorted(CORE))
    native = receipt([NATIVE], "GAME_ASSIST_NON_INJECTED_NATIVE_PASS injected_observed=6 "
                     "human_events=0 stop_terminal=true focus_terminal=true guarded_cleanup=true "
                     "drop_elapsed_ms=5 pending_retained=true "
                     "hardware_acceptance=false live_integration=false\n")
    check_tests(core, CORE)
    collision = receipt(sorted(COLLISION))
    check_tests(collision, COLLISION)
    check_native(native)
    bad = [
        (lambda text: check_tests(text, CORE), core.replace(f"running {len(CORE)} tests", "running 0 tests")),
        (lambda text: check_tests(text, CORE), core.replace(f"test {sorted(CORE)[0]} ... ok\n", "")),
        (check_native, native.replace("1 passed", "0 passed")),
        (check_native, native.replace("injected_observed=6", "injected_observed=0")),
        (check_native, native.replace("human_events=0", "human_events=1")),
        (check_native, native.replace("focus_terminal=true", "focus_terminal=false")),
        (check_native, native.replace("hardware_acceptance=false", "hardware_acceptance=true")),
        (check_native, native.replace("guarded_cleanup=true", "guarded_cleanup=false")),
        (check_native, native.replace("drop_elapsed_ms=5", "drop_elapsed_ms=1000")),
        (check_native, native.replace("pending_retained=true", "pending_retained=false")),
        (lambda text: check_tests(text, COLLISION), collision.replace(f"test {sorted(COLLISION)[0]} ... ok\n", "")),
        (check_native, native + native),
    ]
    for checker, text in bad:
        try:
            checker(text)
        except ValueError:
            continue
        raise ValueError("receipt reader accepted a corrupt or overclaimed result")
    return len(bad)


def source_paths():
    paths = {Path(__file__).resolve(), ROOT / ".github/workflows/pianino-game-assist-input.yml",
             ROOT / "rust/Cargo.toml", ROOT / "rust/Cargo.lock",
             ROOT / "rust/rust-toolchain.toml", ROOT / "rust/.cargo/config.toml"}
    for folder in (ROOT / "rust/crates", ROOT / "rust/vendor"):
        paths.update(folder.rglob("*.rs"))
        paths.update(folder.rglob("Cargo.toml"))
    return sorted(paths)


def source_hashes(paths):
    return {str(path.relative_to(ROOT)): fingerprint(path) for path in paths}


def run_test(command, path, expected, timeout):
    with path.open("wb") as stream:
        result = subprocess.run(command, cwd=ROOT / "rust", stdout=stream,
                                stderr=subprocess.STDOUT, timeout=timeout)
    text = path.read_text(encoding="utf-8", errors="replace")
    require(result.returncode == 0, f"test command failed with exit {result.returncode}: {path.name}")
    check_tests(text, expected)
    return text


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--rust-only", action="store_true")
    parser.add_argument("--allow-dirty", action="store_true")
    parser.add_argument("--cargo", default=os.environ.get("CARGO", "cargo"))
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    evidence = dict(schema="pianino.game-assist.non-injected-input.v1", passed=False,
                    source_commit=args.commit, native_executed=False,
                    hardware_acceptance=False, physical_game=False,
                    live_integration=False, production_acceptance=False,
                    scope="session-scoped Windows non-injected piano events; selected owned receiver only")
    try:
        require(re.fullmatch(r"[0-9a-f]{40}", args.commit), "exact source commit required")
        head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
        require(head == args.commit, "checked-out source differs from requested commit")
        dirty = subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True).strip()
        evidence["working_tree_modified"] = bool(dirty)
        require(args.allow_dirty or not dirty, "native evidence requires the exact committed source")
        require(args.rust_only or os.name == "nt", "native proof requires Windows; use --rust-only")
        paths = source_paths()
        before = source_hashes(paths)
        evidence["source_sha256"] = before
        evidence["reader_negative_checks"] = reader_negative_checks()
        base = [args.cargo, "test", "--frozen", "-p", "pianino-neon", "--lib"]
        command = [*base, PREFIX, "--", "--nocapture", "--test-threads=1"]
        evidence["core_command"] = command
        run_test(command, output / "core.txt", CORE, 420)
        evidence["core_tests_passed"] = len(CORE)
        command = [*base, COLLISION_PREFIX, "--", "--nocapture", "--test-threads=1"]
        evidence["collision_command"] = command
        run_test(command, output / "collision.txt", COLLISION, 120)
        evidence["collision_tests_passed"] = len(COLLISION)
        if not args.rust_only:
            command = [*base, ABI, "--", "--exact", "--nocapture", "--test-threads=1"]
            evidence["abi_command"] = command
            run_test(command, output / "abi.txt", {ABI}, 120)
            command = [*base, NATIVE, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"]
            evidence["native_command"] = command
            native = run_test(command, output / "native.txt", {NATIVE}, 120)
            evidence["native_observation"] = check_native(native)
            evidence["native_executed"] = True
        require(before == source_hashes(paths), "source changed during verification")
        require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip() == args.commit,
                "checked-out commit changed during verification")
        after_dirty = subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True).strip()
        require(args.allow_dirty or not after_dirty, "verification changed the committed working tree")
        evidence["receipts_sha256"] = {path.name: fingerprint(path) for path in sorted(output.glob("*.txt"))}
        evidence["passed"] = True
        print("GAME_ASSIST_INPUT_" + ("NATIVE_PASS" if evidence["native_executed"] else "CORE_PASS"),
              f"core_tests={len(CORE)} collision_tests={len(COLLISION)} reader_negatives={evidence['reader_negative_checks']} commit={args.commit}")
    except BaseException:
        evidence["failure"] = traceback.format_exc()
        raise
    finally:
        (output / "evidence.json").write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
