"""Wait for each exact native test PE, including its Windows GUI subsystem.

No audio device or physical latency is exercised by these bounded mock tests.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
import time
from pathlib import Path


TESTS = (
    "win::accessibility::actions::import_tests::sound_buffer_profile_uses_toggle_and_refuses_retired_or_closed_picker",
    "calibration::audio::tests::stereo_cue_retains_twenty_ms_and_each_original_mono_sample",
    "calibration::audio::tests::incompatible_width_or_empty_buffer_cannot_emit_a_cue",
    "calibration::audio::tests::cancellation_and_sink_failures_cannot_report_a_started_cue",
    "calibration::tests::mono_or_other_endpoint_profile_never_masquerades_as_current_stereo",
    "calibration::tests::another_buffer_policy_cannot_reuse_calibration_with_the_same_endpoint_and_capacity",
    "desktop_settings::tests::stable_bytes_remain_v1_and_low_profile_has_a_strict_distinct_encoding",
    "desktop_settings::tests::buffer_policy_conflicts_with_an_old_audio_draft_and_survives_hud_merge",
    "desktop_settings::tests::independent_sections_merge_while_competing_same_section_refuses",
    "desktop_settings::legacy::tests::exact_legacy_schema_and_utf16_bounds_do_not_turn_waveout_keys_into_endpoints",
    "desktop_settings::legacy::tests::malformed_unknown_missing_and_extended_schemas_are_refused_without_defaults",
    "desktop_settings::legacy::tests::preview_cancel_missing_source_and_source_changes_never_publish_settings",
    "desktop_settings::legacy::tests::explicit_current_endpoint_and_old_volume_save_preserving_hud_and_buffer_on_reopen",
    "desktop_settings::legacy::tests::concurrent_audio_and_owned_writer_refusal_keep_source_and_current_profile",
    "desktop_settings::legacy_hud::tests::original_version_two_and_factory_migration_keep_all_ten_fields",
    "desktop_settings::legacy_hud::tests::corrupt_future_duplicate_and_nonfinite_preferences_are_not_defaults",
    "desktop_settings::legacy_hud::tests::original_geometry_preserves_anchor_aspect_scale_and_viewport_bounds",
    "desktop_settings::legacy_hud::tests::extended_hud_roundtrip_merges_audio_and_never_changes_old_encodings",
    "desktop_settings::legacy_hud::tests::stale_source_same_section_and_writer_refusal_keep_both_profiles_and_draft",
    "hud::legacy_tests::original_range_is_stable_for_the_score_and_reserves_black_endpoint",
    "hud::legacy_tests::imported_auto_show_waits_for_session_and_hide_survives_pause_until_next_start",
    "hud::legacy_tests::import_during_session_and_cancel_never_create_an_automatic_pin",
    "hud::legacy_tests::every_extended_control_changes_the_actual_geometry_range_or_timing",
    "runtime::output_route::tests::default_and_explicit_routes_keep_the_opened_stream_identity",
    "runtime::output_route::tests::missing_or_invalid_selected_endpoint_never_falls_back",
    "runtime::tests::endpoint_selection_is_captured_before_open_and_audition_is_private",
    "win::calibrate::calibration_route_tests::owner_selection_is_captured_before_worker_and_stale_result_is_refused",
    "win::calibrate::calibration_route_tests::route_probes_emit_no_pcm_and_cues_publish_only_after_stereo_start",
    "win::calibrate::calibration_route_tests::failed_explicit_open_surfaces_error_without_a_profile_or_cue",
    "win::calibrate::tests::a_cue_accepts_at_most_one_response_in_its_window",
    "win::calibrate::tests::screen_and_sound_taps_are_never_combined",
    "win::sound::midi::tests::missing_audio_is_not_replaced_by_same_name_or_default",
    "canvas::sound::tests::comparison_controls_have_disjoint_targets_at_every_scale",
    "canvas::sound::legacy_preview_geometry_tests::legacy_import_action_uses_free_heading_space_at_compact_and_large_sizes",
    "canvas::hud_controls::tests::extended_hud_controls_have_distinct_targets_and_leave_tools_and_status_clear",
)

SOURCES = (
    ".github/workflows/pianino-calibration-focused.yml",
    ".github/scripts/calibration_route_check.py",
    "rust/Cargo.lock", "rust/Cargo.toml", "rust/rust-toolchain.toml", "rust/.cargo/config.toml",
    "rust/crates/neon/src/main.rs",
    "rust/crates/neon/src/calibration.rs", "rust/crates/neon/src/calibration/tests.rs",
    "rust/crates/neon/src/calibration/audio.rs", "rust/crates/neon/src/calibration/audio/tests.rs",
    "rust/crates/neon/src/runtime.rs", "rust/crates/neon/src/runtime/output_route.rs",
    "rust/crates/neon/src/win/calibrate.rs",
    "rust/crates/neon/src/win/calibrate/calibration_route_tests.rs",
    "rust/crates/neon/src/win/sound.rs",
    "rust/crates/neon/src/win/sound/midi.rs",
    "rust/crates/neon/src/desktop_settings.rs", "rust/crates/neon/src/desktop_settings/tests.rs",
    "rust/crates/neon/src/desktop_settings/disk.rs",
    "rust/crates/neon/src/desktop_settings/legacy.rs",
    "rust/crates/neon/src/desktop_settings/legacy/tests.rs",
    "rust/crates/neon/src/desktop_settings/legacy_hud.rs",
    "rust/crates/neon/src/desktop_settings/legacy_hud/tests.rs",
    "rust/crates/neon/src/hud.rs", "rust/crates/neon/src/hud/oracle_tests.rs",
    "rust/crates/neon/src/canvas.rs", "rust/crates/neon/src/canvas/accessibility.rs",
    "rust/crates/neon/src/canvas/game/acapella.rs", "rust/crates/neon/src/canvas/hud_controls.rs",
    "rust/crates/neon/src/canvas/overlay.rs", "rust/crates/neon/src/canvas/overlay/ink.rs",
    "rust/crates/neon/src/canvas/shortcuts.rs", "rust/crates/neon/src/canvas/source/notation.rs",
    "rust/crates/neon/src/midi_import_settings/tests.rs",
    "rust/crates/neon/src/preparation_settings/tests.rs",
    "rust/crates/neon/src/win/desktop_settings.rs", "rust/crates/neon/src/win.rs",
    "rust/crates/neon/src/win/document.rs",
    "rust/crates/neon/src/canvas/sound.rs", "rust/crates/neon/src/win/accessibility/sound.rs",
    "rust/crates/neon/src/win/accessibility/actions.rs",
    "rust/crates/neon/src/win/accessibility/scene.rs", "rust/crates/neon/src/win/shortcuts.rs",
    "rust/crates/output/src/lib.rs", "rust/crates/output/src/wasapi.rs", "rust/crates/output/src/latency.rs",
    "rust/baseline/tools/audio_profiles_window.py", "rust/baseline/tools/audio_profiles_receipt.py",
    "rust/baseline/tools/desktop_settings_window.py",
    "rust/baseline/tools/desktop_settings_receipt.py",
    "rust/baseline/tools/legacy_hud_fixture.py", "rust/baseline/tools/legacy_hud_window.py",
    "rust/baseline/tools/legacy_hud_receipt.py",
    "rust/baseline/tools/legacy_preview_fixture.py", "rust/baseline/tools/legacy_preview_window.py",
    "rust/baseline/tools/legacy_preview_receipt.py", "rust/reference/sources.sha256",
)


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--proof", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    if sys.platform != "win32":
        raise ValueError("This gate must execute the real Windows test PE")
    root = Path(__file__).resolve().parents[2]
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root).decode().strip()
    if head != args.commit or not re.fullmatch("[0-9a-f]{40}", head):
        raise ValueError("Checkout does not match the workflow commit")
    folder = args.proof.resolve()
    executable = folder / "bin/pianino-calibration-tests.exe"
    result = {
        "schema": "pianino-calibration-route-native-v1",
        "commit": head,
        "platform": "windows-2022",
        "capture": "synchronous-subprocess-wait",
        "production_sha256": digest(folder / "bin/pianino-neon.exe"),
        "test_executable_sha256": digest(executable),
        "physical_audio_executed": False,
        "physical_calibration_accepted": False,
        "sources": [{"path": path, "sha256": digest(root / path)} for path in SOURCES],
        "tests": [],
        "complete": False,
    }
    try:
        for index, name in enumerate(TESTS):
            stdout = folder / f"logs/test-{index}.stdout.log"
            stderr = folder / f"logs/test-{index}.stderr.log"
            argv = [str(executable), name, "--exact", "--nocapture", "--test-threads=1"]
            started = time.monotonic()
            with stdout.open("xb") as out, stderr.open("xb") as err:
                # PowerShell may return from a GUI-subsystem PE before it exits.
                # Popen/communicate waits on this exact process and keeps its logs.
                run = subprocess.run(argv, stdout=out, stderr=err, timeout=20, check=False)
            raw = stdout.read_bytes()
            text = raw.decode("utf-8", errors="strict")
            summaries = re.findall(
                r"(?m)^test result: ok\. (\d+) passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out;", text
            )
            exact_test = re.findall(r"(?m)^test " + re.escape(name) + r" \.\.\. ok\r?$", text)
            passed = run.returncode == 0 and summaries == ["1"] and len(exact_test) == 1
            result["tests"].append({
                "name": name, "exit_code": run.returncode,
                "passed": 1 if passed else 0,
                "elapsed_ms": round((time.monotonic() - started) * 1000),
                "stdout_sha256": digest(stdout), "stderr_sha256": digest(stderr),
                "stdout_bytes": len(raw), "stderr_bytes": stderr.stat().st_size,
            })
            print(text, end="")
            if not passed:
                raise ValueError(f"Exact native test failed, returned no summary, or selected zero tests: {name}")
        result["complete"] = True
    finally:
        (folder / "calibration-route.json").write_text(
            json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
        )


if __name__ == "__main__":
    main()
