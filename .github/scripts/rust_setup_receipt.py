"""Independent readback for the native local setup and retained launcher.

Never installs or executes a PE. The ordinary kit has no configured publisher;
only a separate compile-time internal-test build can exercise signed fixtures.
"""
import argparse
from collections import Counter
import copy
import json
from pathlib import Path
import re
import struct
import sys
import tempfile
from types import SimpleNamespace
import zlib

import rust_candidate_receipt as common

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "Release3187Package"))
import rust_contract as contract

require, exact, digest = common.require, common.exact, common.digest
SOURCE_FILES = tuple(dict.fromkeys((
    ".github/scripts/rust_setup_receipt.py", ".github/scripts/rust_setup_trial.py",
    ".github/scripts/rust_setup_uia.py", ".github/scripts/rust_setup_uia.ps1",
    ".github/scripts/rust_setup_signatures.ps1", ".github/workflows/pianino-rust-setup.yml",
    "Release3187Package/rust_setup_inputs.json", "Release3187Upgrade/Current/SETUP_RU.md",
    "Release3187Upgrade/Current/setup.rs", "Release3187Upgrade/Current/owner.rs",
    *("Release3187Upgrade/Current/setup/" + name + ".rs" for name in ("model", "archive", "store", "ui", "tests", "download", "download_file", "download_http", "download_policy")),
    *("Release3187Upgrade/Current/setup/ui/" + name + ".rs" for name in ("theme", "layout", "tests")),
    "rust/crates/neon/src/bundle/zip.rs", "rust/crates/neon/src/bundle/zip/tests.rs",
    "rust/fixtures/attempt-review-short.pnreview",
    "rust/crates/neon/src/updates.rs", "rust/crates/neon/src/updates/preferences.rs",
    "rust/crates/midi/src/deflate.rs", *common.SOURCE_FILES,
)))
# Keep every compiled Current submodule in the retained helper source closure,
# including channel staging and its owner adapter. The former explicit paths
# retain their order, and shared source paths are recorded only once.
SOURCE_FILES = tuple(dict.fromkeys((*SOURCE_FILES,
    *(p.relative_to(ROOT).as_posix() for p in
      sorted((ROOT / "Release3187Upgrade/Current").rglob("*.rs"))),
)))
TRIALS = (
    ("first-A", "main", "A", "first", "Accepted"),
    ("launcher-A", "main", "A", "launch-installed", "PreviouslyAccepted"),
    ("update-B", "main", "B", "install-first", "Accepted"),
    ("rollback-A", "main", "A", "launch-installed", "PreviouslyAccepted"),
    ("interrupted-A", "interrupted", "A", "first", "Interrupted"),
    ("retry-A", "interrupted", "A", "manual-retry", "Accepted"),
)
PROFILE_STAGES = ("initial", *(row[0] for row in TRIALS), "final")
REVIEW_FIXTURE = "rust/fixtures/attempt-review-short.pnreview"
REVIEW_SHA256 = "635688bbe0997df1b7aed6dac8e45129f070524053ec626a85a74526272874f1"
REVIEW_ID = 1
REVIEW_FILE = common.PROFILE + f"/Practice/AttemptReviews/{REVIEW_ID:032x}.pnreview"
UPDATES_FILE = common.PROFILE + "/update-settings.v1"
UPDATES_OFF = b"PNUPREF1\x02"
CLAIMS = dict(schema="pianino.rust-setup.native.v1", passed=True,
              synthetic_profile=True, profile_songs=1, user_playlist_used=False,
              physical_input=False, physical_audio=False, inference=False,
              publisher_signature_verified=False, outer_packages_signed=False,
              production_installer=False, release_accepted=False,
              application_ci_mode=True, ordinary_channel_configured=False,
              passive_owner_traces=True, full_owner_handoff=False)
SETUP_CONTROL_IDS = (101, 102, 103, *range(201, 210), 300, 301, 302, 303, 310, 311, 312)
APPEARANCE = ("ordinary-refused", "ordinary-compact", "initial-plan", "plan-compact", "confirmation", "install-busy", "after-rollback")
UIA_READY = dict(ready=True, apartment="MTA", api="System.Windows.Automation", surface="native-setup",
                 win32_proxies="registered-system-defaults")
UIA_PREFLIGHT = ("101", "103", "202", "203", "302")
# Exact Windows test harness names, checked against Rust 1.88's cfg-expanded
# TestDesc catalogue. These are required native log results, not local claims.
# Exact setup-tests.exe inventory: each of the six Windows helper filters
# independently reports 108 selected-plus-filtered tests. This does not
# change any required test names, terminal statuses or archive assertions.
SETUP_TEST_COUNT = 108
OWNER_PROTOCOL_TESTS = tuple("update_owner::tests::" + name for name in (
    "fixed_wire_golden_keeps_both_full_width_nonces_current_and_target_separate",
    "all_message_variants_round_trip_and_no_frame_accepts_a_prefix_or_suffix",
    "unknown_versions_tags_reserved_bytes_and_unused_payload_are_rejected",
    "zero_identifiers_nonces_duplicate_pids_and_invalid_offers_are_rejected",
    "client_requires_exact_initial_status_and_rejects_stale_status_without_changes",
    "show_stays_pending_until_the_actual_owned_window_is_observed",
    "foreign_stale_and_replayed_owner_requests_never_mutate_the_session",
    "cancellation_revokes_a_ticket_and_ordinary_exit_cannot_apply_a_saved_offer",
    "busy_missing_and_wrong_offers_never_grant_consent",
    "commit_is_consent_only_and_every_native_completion_boundary_is_required",
    "client_requires_same_page_idle_app_and_every_graceful_finalization_condition",
    "cancelled_close_guard_cannot_commit_on_a_later_ordinary_close",
    "delayed_grant_for_a_closed_page_can_only_be_cancelled",
    "foreign_stale_and_wrong_ticket_replies_cannot_change_client_state",
    "tickets_and_close_permits_never_cross_launch_boundaries",
    "early_disconnect_revokes_consent_but_post_commit_eof_is_not_process_exit",
    "unavailable_status_and_show_failure_never_attach_a_ready_owner",
    "request_sequence_never_wraps_and_terminal_states_cannot_be_reused",
))
OWNER_TRANSPORT_TESTS = tuple("update_owner_transport::tests::" + name for name in (
    "software_owner_optional_channel_declaration_is_exact_and_absent_for_old_peers",
    "software_owner_pipe_roundtrip_keeps_exact_frames_and_joins",
    "software_owner_partial_final_frame_remains_an_error_after_write_side_closes",
    "software_owner_cancels_and_joins_a_stalled_pipe_writer",
    "software_owner_bad_bootstrap_does_not_claim_or_close_an_unrelated_handle",
))
OWNER_CHANNEL_TESTS = tuple("update_owner::channel::tests::" + name for name in (
    "absence_and_legacy_policies_are_read_only_revision_zero",
    "explicit_saves_advance_epoch_even_when_a_previous_mode_returns",
    "unknown_noncanonical_and_exhausted_policy_bytes_are_refused",
    "channel_frames_roundtrip_and_are_never_valid_old_owner_frames",
    "channel_identity_counters_and_offer_bounds_are_canonical",
    "channel_return_uses_the_unchanged_old_codec_in_a_distinct_envelope",
    "scheduler_waits_for_owner_ack_and_off_never_sends_automatic_work",
    "notification_and_manual_checks_never_become_automatic_install_consent",
    "saved_policy_change_retires_download_even_if_automatic_is_selected_again",
    "cancelled_or_foreign_delayed_responses_cannot_publish_an_offer",
    "progress_is_bound_to_one_download_and_return_ready_is_not_close_consent",
    "retired_prepare_return_only_creates_a_dormant_status_consumer",
    "dormant_return_client_requires_real_status_and_retains_replay_counters",
    "failed_fetch_retires_available_and_requires_new_observation",
))
OWNER_UI_TESTS = tuple("setup::ui::tests::" + name for name in (
    "software_owner_show_observes_same_busy_window_and_rejects_stale_launch",
    "software_owner_cancelled_launch_cannot_show_or_restart_owner",
))
HELPER_TESTS = {
    "current": (
        "deployment::tests::existing_pair_selection_requires_a_separate_explicit_transition",
        "deployment::tests::identities_and_fallback_are_exact_and_unacknowledged_candidates_never_activate",
        "deployment::tests::interrupted_initial_intent_resumes_only_the_same_reauthenticated_release",
        "deployment::tests::lost_post_receipt_selection_is_recovered_without_relaunching_the_trial",
        "deployment::tests::malformed_or_partial_state_never_reopens_the_legacy_update_path",
        "deployment::tests::two_confirmed_failures_consume_identity_without_changing_the_working_version",
        "deployment::tests::two_successive_upgrades_and_rollback_preserve_the_sequence_floor",
        "journal::tests::intent_cannot_reference_an_arbitrary_job_or_noncanonical_nonce",
        "journal::tests::lease_is_exclusive_and_a_journal_cannot_silently_switch_profiles",
        "liveness::this_process_is_alive_and_zero_is_not_an_attempt",
        "process::tests::native_x64_abi_and_bounded_unicode_arguments",
        "selector::tests::child",
        "selector::tests::interrupted_pointer_and_rollback_recover_from_the_ledger",
        "selector::tests::second_upgrade_keeps_the_last_acknowledged_binary",
        "signed::manifest::tests::current_build_and_browser_payloads_have_separate_bounded_contract",
        "signed::manifest::tests::exact_sets_select_a_schema_and_historical_six_needs_explicit_reading",
        "signed::manifest::tests::fonts_require_exact_metadata_and_cannot_masquerade_as_legacy",
        "signed::manifest::tests::independent_font_pins_include_licenses_and_provenance",
        "signed::manifest::tests::schema_purpose_key_sequence_and_exact_bytes_are_not_interchangeable",
        "trial::abandoned_staging_bytes_do_not_turn_into_a_receipt_or_consume_an_attempt",
        "trial::only_a_matched_handshake_can_commit",
        "trial::uncertain_process_status_does_not_modify_the_journal",
        "trial_receipt::trial_reply_is_bound_to_one_build_process_and_nonce",
        *OWNER_PROTOCOL_TESTS, *OWNER_TRANSPORT_TESTS, *OWNER_CHANNEL_TESTS,
    ),
    "model": tuple("setup::tests::" + name for name in (
        "setup_identity_is_versioned_exact_and_binds_profile_initial_release_and_launcher",
        "setup_plans_preserve_manual_retry_monotonic_update_and_explicit_rollback_boundary",
        "setup_confirmation_cannot_apply_to_a_changed_identity_or_selection",
        "setup_recovery_verifies_the_release_selected_by_actual_settle",
    )),
    "ui": tuple("setup::ui::tests::" + name for name in (
        "native_buttons_keep_dialog_contract_and_render_states",
        "native_setup_fits_actual_fonts_and_compact_bounds",
        "high_contrast_button_branch_delegates_to_windows",
    )) + OWNER_UI_TESTS,
    "archive": (
        "setup::archive::tests::software_setup_inventory_preserves_legacy_and_binds_all_seven_fonts",
        "setup::archive::tests::software_setup_inventory_rejects_changed_missing_extra_and_mislabeled_fonts",
        "setup::store::tests::software_setup_publishes_and_resumes_exact_legacy_and_font_trees",
        "setup::store::tests::software_setup_rejects_font_directory_collision_and_unlisted_paths_before_writes",
        "setup::zip::tests::software_reads_store_and_deflate_without_relaxing_other_profiles",
        "setup::zip::tests::software_requires_complete_nonempty_inventory_with_own_limits",
        "setup::zip::tests::software_rejects_untrusted_zip_structure_before_returning_files",
        "setup::zip::tests::software_font_inventory_is_complete_bounded_and_allows_no_other_paths",
        "setup::zip::tests::software_historical_six_is_explicit_and_retains_its_original_limits",
        "setup::store::tests::software_owner_launch_requires_accepted_idle_selection_without_changing_it",
        *OWNER_TRANSPORT_TESTS, *OWNER_UI_TESTS,
    ),
    "job": ("process::tests::setup_owned_job_closes_on_drop",),
    "publication": ("setup::store::tests::setup_publish_collision_preserves_destination",),
    "paths": ("setup::store::tests::setup_windows_path_case_aliases_are_separate",),
}
HELPER_IGNORED = {"current": ("selector::tests::child",)}
HELPER_OUTPUT = {
    "setup::ui::tests::native_buttons_keep_dialog_contract_and_render_states":
        "SETUP_NEON_STATES normal/default/focused/pressed/disabled=5 native-button=true dc-restored=true",
    "setup::ui::tests::native_setup_fits_actual_fonts_and_compact_bounds":
        "SETUP_NEON_GEOMETRY client/font=840x600@100,1024x640@125,1280x760@150,1680x1200@200 controls=19 overlaps=0 clipped-labels=0 monitor-dpi-changed=false",
    "setup::ui::tests::high_contrast_button_branch_delegates_to_windows":
        "SETUP_NEON_HIGH_CONTRAST native-equality=2 os-setting-changed=false",
}


def helper_test_log(name, raw):
    require(name in HELPER_TESTS and isinstance(raw, str) and 0 < len(raw) <= 65536,
            "unknown or unbounded native helper test log")
    raw = raw.replace("\r\n", "\n")
    names = HELPER_TESTS[name]
    ignored = HELPER_IGNORED.get(name, ())
    summaries = list(re.finditer(r"^test result: (ok|FAILED)\. ([0-9]+) passed; ([0-9]+) failed; "
                                 r"([0-9]+) ignored; ([0-9]+) measured; ([0-9]+) filtered out; "
                                 r"finished in [^\n]+$", raw, re.M))
    require(len(summaries) == 1, "missing or repeated native helper summary: " + name)
    summary = summaries[0]
    exact(summary[1], "ok", "native helper status " + name)
    exact(tuple(int(summary[i]) for i in range(2, 7)),
          (len(names) - len(ignored), 0, len(ignored), 0,
           0 if name == "current" else SETUP_TEST_COUNT - len(names)),
          "exact native helper counts " + name)
    headings = list(re.finditer(r"^running ([0-9]+) tests?$", raw, re.M))
    require(len(headings) == 1 and int(headings[0][1]) == len(names),
            "exact native helper test selection " + name)
    records = list(re.finditer(r"^test ([^\n]+?) \.\.\. ", raw, re.M))
    exact(sorted(record[1] for record in records), sorted(names),
          "exact named native helper coverage " + name)
    require(headings[0].end() < records[0].start() < records[-1].end() < summary.start(),
            "native helper log order " + name)
    for index, record in enumerate(records):
        end = records[index + 1].start() if index + 1 < len(records) else summary.start()
        status = "ignored" if record[1] in ignored else "ok"
        output = HELPER_OUTPUT.get(record[1])
        expected = output + "\n" + status if output else status
        exact(raw[record.end():end].strip(), expected, "actual named native test result " + record[1])


def passive_owner_trace(raw, trial, package):
    """Observe a managed launch without any Studio update command.

    TXQ records queueing, not a client's acknowledgement. This old/new Portable
    compatibility check never claims that Studio attached or granted a return.
    The active Show/Cancel workflow has its separate independently read proof.
    """
    require(type(raw) is bytes and 0 < len(raw) <= 65536 and raw.endswith(b"\n")
            and b"\r" not in raw, "unbounded or noncanonical passive owner trace")
    lines = raw.decode("ascii").splitlines()
    require(len(lines) == 6, "passive launch has extra or missing owner records")
    header = re.fullmatch(r"PNOWNER-TRACE1 ([1-9][0-9]*) ([1-9][0-9]*) ([1-9][0-9]*) "
        r"([0-9a-f]{32}) ([0-9a-f]{32}) ([0-9a-f]{64}) 0 0 -", lines[0])
    require(header is not None, "passive trace cannot advertise an update offer")
    owner, helper, hwnd = (int(header[i]) for i in (1, 2, 3))
    studio = common.pid(trial["pid"])
    exact((common.pid(owner), common.pid(helper)),
          (common.pid(trial["manager_pid"]), common.pid(trial["helper_pid"])),
          "retained passive owner processes")
    require(len({owner, helper, studio}) == 3, "passive launch process roles overlap")
    require(type(trial["manager_hwnd"]) is int and 0 < hwnd < 2**64,
            "invalid actual owner window")
    exact(hwnd, trial["manager_hwnd"], "passive owner actual window")
    owner_nonce, launch_nonce = (int(header[i], 16) for i in (4, 5))
    require(owner_nonce and launch_nonce, "passive owner nonce is zero")
    exact(header[6], common.identity(package), "passive current package")
    boot_match = re.fullmatch(r"BOOT ([0-9a-f]{384})", lines[1])
    require(boot_match is not None, "missing exact owner bootstrap")
    actual_boot = bytes.fromhex(boot_match[1])
    remote = int.from_bytes(actual_boot[96:104], "little")
    require(remote > 0, "missing retained process handle")
    boot = bytearray(192)
    boot[:8] = b"PNOWNB1\0"
    struct.pack_into("<III", boot, 8, owner, helper, studio)
    struct.pack_into("<Q", boot, 24, hwnd)
    boot[32:48] = owner_nonce.to_bytes(16, "little")
    boot[48:64] = launch_nonce.to_bytes(16, "little")
    boot[64:96] = bytes.fromhex(package)
    struct.pack_into("<Q", boot, 96, remote)
    exact(actual_boot, bytes(boot), "canonical retained bootstrap identity")
    status = bytearray(192)
    status[:8] = b"PNOWNER\0"
    struct.pack_into("<HHIII", status, 8, 1, 201, owner, helper, studio)
    status[24:40] = owner_nonce.to_bytes(16, "little")
    status[40:56] = launch_nonce.to_bytes(16, "little")
    status[56:88] = bytes.fromhex(package)
    struct.pack_into("<Q", status, 88, 1)
    struct.pack_into("<H", status, 160, 1)
    exact(lines[2], "TXQ " + status.hex(), "only initial no-offer status queued")
    exact(lines[3:], ["PEER_CLOSED", f"EXIT {studio} 0 {helper} 0 1 1 1", "NO_APPLY"],
          "passive launch exited with cleared journal and no apply")
    exact((trial["helper_exit_code"], trial["child_exit_code"]), (0, 0),
          "independent passive process exit codes")
    return dict(owner_pid=owner, supervisor_pid=helper, studio_pid=studio,
                owner_hwnd=hwnd, requests=0, initial_status_queued=True,
                client_attached_claimed=False, update_applied=False)


def passive_owner_self_test():
    trial = dict(pid=33, helper_pid=22, manager_pid=11, manager_hwnd=44,
                 helper_exit_code=0, child_exit_code=0)
    package, first, second = "ab" * 32, 0x123456789abcdef0123456789abcdef0, 0xfedcba9876543210fedcba9876543210
    boot, status = bytearray(192), bytearray(192)
    boot[:8] = b"PNOWNB1\0"
    struct.pack_into("<III", boot, 8, 11, 22, 33)
    struct.pack_into("<Q", boot, 24, 44)
    boot[32:48], boot[48:64], boot[64:96] = first.to_bytes(16, "little"), second.to_bytes(16, "little"), bytes.fromhex(package)
    struct.pack_into("<Q", boot, 96, 55)
    status[:8] = b"PNOWNER\0"
    struct.pack_into("<HHIII", status, 8, 1, 201, 11, 22, 33)
    status[24:40], status[40:56], status[56:88] = first.to_bytes(16, "little"), second.to_bytes(16, "little"), bytes.fromhex(package)
    struct.pack_into("<Q", status, 88, 1)
    struct.pack_into("<H", status, 160, 1)
    lines = [f"PNOWNER-TRACE1 11 22 44 {first:032x} {second:032x} {package} 0 0 -",
             "BOOT " + boot.hex(), "TXQ " + status.hex(), "PEER_CLOSED",
             "EXIT 33 0 22 0 1 1 1", "NO_APPLY"]
    encode = lambda rows: ("\n".join(rows) + "\n").encode("ascii")
    raw = encode(lines)
    passive_owner_trace(raw, trial, package)
    changed = [raw[:-1], raw + b"NO_APPLY\n", raw.replace(b"\n", b"\r\n"),
               raw.replace(b"NO_APPLY", b"APPLY_START 1 00000000000000000000000000000001"),
               raw.replace(b" 0 0 -\n", b" 1 2 " + package.encode() + b"\n"),
               raw.replace(b"PEER_CLOSED\n", b""),
               raw.replace(b"EXIT 33 0 22 0 1 1 1", b"EXIT 33 0 22 0 0 1 1"),
               raw.replace(b"EXIT 33 0 22 0 1 1 1", b"EXIT 33 0 22 0 1 0 1"),
               raw.replace(b"EXIT 33 0 22 0 1 1 1", b"EXIT 33 0 22 0 1 1 0")]
    for line, frame, offsets in ((1, boot, (0, 8, 12, 16, 20, 24, 32, 48, 64, 104, 191)),
                                 (2, status, (0, 8, 10, 12, 16, 20, 24, 40, 56, 88, 96, 144, 152, 160, 191))):
        for offset in offsets:
            mutation = bytearray(frame); mutation[offset] ^= 1
            rows = list(lines); rows[line] = ("BOOT " if line == 1 else "TXQ ") + mutation.hex()
            changed.append(encode(rows))
    for item in changed:
        require(item != raw, "passive owner negative did not change evidence")
        try: passive_owner_trace(item, trial, package)
        except (ValueError, UnicodeError): pass
        else: raise AssertionError("false passive owner trace accepted")
    return len(changed)


def fixture_files():
    """Retain preferences and one real saved detail through A → B → A exactly."""
    # This Rust-generated golden detail is independently decoded and scored by
    # attempt_review_receipt.py. Pin its whole payload, then bind the filename
    # to the nonzero ID required by attempt_review::Store::list/load.
    review = (ROOT / REVIEW_FIXTURE).read_bytes()
    exact((len(review), digest(review)), (948, REVIEW_SHA256), "saved review golden fixture")
    exact(review[:9], b"PNREVIEW1", "saved review format")
    exact(int.from_bytes(review[9:25], "little"), REVIEW_ID, "saved review filename identity")
    exact(review[-32:].hex(), digest(review[:-32]), "saved review payload checksum")
    return {**common.fixture_files(),
            common.PROFILE + "/playback-settings.v1": b"PNPLAY1\0\x01",
            common.PROFILE + "/legacy-timing-settings.v1": b"PNTIME1\0\x01",
            REVIEW_FILE: review, UPDATES_FILE: UPDATES_OFF}


def profile_evidence(folder, snapshots):
    exact([row["stage"] for row in snapshots], list(PROFILE_STAGES), "profile readback coverage")
    fixture = fixture_files()
    exact(len(fixture), 9, "nine-file synthetic setup profile")
    for snapshot in snapshots:
        stage, rows = snapshot["stage"], snapshot["files"]
        exact(len(rows), 9, "exact profile file count " + stage)
        exact(sorted(row["path"] for row in rows), sorted(fixture), "exact profile paths " + stage)
        files = {row["path"]: common.load_file(folder, row) for row in rows}
        exact(files, fixture, "unchanged selected profile " + stage)
    return fixture


def profile_self_test():
    fixture = fixture_files()
    # Keep the changed archive structurally valid, including its footer. A
    # self-consistent replacement and freshly computed evidence hashes must
    # still fail the byte-preservation contract after update or rollback.
    changed = bytearray(fixture[REVIEW_FILE])
    struct.pack_into("<Q", changed, 25, struct.unpack_from("<Q", changed, 25)[0] + 1)
    changed[-32:] = bytes.fromhex(digest(changed[:-32]))
    changed = bytes(changed)
    rejected = []
    with tempfile.TemporaryDirectory(prefix="pianino-setup-review-") as temporary:
        folder = Path(temporary)

        def retain(name, raw):
            path = folder / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
            return dict(file=name, bytes=len(raw), sha256=digest(raw))

        snapshots = [dict(stage=stage, files=[dict(path=name,
            **retain(f"profiles/{stage}/{name}", raw)) for name, raw in sorted(fixture.items())])
            for stage in PROFILE_STAGES]
        profile_evidence(folder, snapshots)
        replacement = retain("mutations/changed-review.pnreview", changed)
        for stage in ("update-B", "rollback-A"):
            for case in ("missing-review", "changed-review", "renamed-review", "missing-stage"):
                bad = copy.deepcopy(snapshots)
                snapshot = next(row for row in bad if row["stage"] == stage)
                review = next(row for row in snapshot["files"] if row["path"] == REVIEW_FILE)
                if case == "missing-review":
                    snapshot["files"].remove(review)
                elif case == "changed-review":
                    review.update(replacement)
                elif case == "renamed-review":
                    review["path"] = REVIEW_FILE.replace(f"{REVIEW_ID:032x}", f"{REVIEW_ID + 1:032x}")
                else:
                    bad.remove(snapshot)
                try:
                    profile_evidence(folder, bad)
                except ValueError:
                    rejected.append(stage + ":" + case)
                else:
                    raise AssertionError("changed saved review accepted: " + stage + ":" + case)
        automatic = retain("mutations/update-settings.v1", b"PNUPREF1\x00")
        for stage in ("update-B", "rollback-A"):
            for case in ("missing-updates-mode", "changed-updates-mode", "renamed-updates-mode"):
                bad = copy.deepcopy(snapshots)
                snapshot = next(row for row in bad if row["stage"] == stage)
                preference = next(row for row in snapshot["files"] if row["path"] == UPDATES_FILE)
                if case == "missing-updates-mode":
                    snapshot["files"].remove(preference)
                elif case == "changed-updates-mode":
                    preference.update(automatic)
                else:
                    preference["path"] += ".bak"
                try:
                    profile_evidence(folder, bad)
                except ValueError:
                    rejected.append(stage + ":" + case)
                else:
                    raise AssertionError("changed update policy accepted: " + stage + ":" + case)
    exact(len(rejected), 14, "saved review and update mode preservation refusal coverage")
    return rejected


def flags(value):
    for key, expected in CLAIMS.items():
        exact(value.get(key), expected, "setup claim " + key)


def terminated(row, interruption):
    for name in ("manager_exit_code", "helper_exit_code", "child_exit_code"):
        require(type(row.get(name)) is int and 0 <= row[name] < 2**32,
                "unobserved owned process exit: " + name)
    require(row["manager_exit_code"] != 0, "wizard was not interrupted")
    exact(set(interruption), {"label", "wait_timeout_ms", "before", "after"}, "interruption evidence fields")
    exact(interruption["label"], row["label"], "interrupted trial identity")
    require(type(interruption["wait_timeout_ms"]) is int and interruption["wait_timeout_ms"] == 5000,
            "owned process wait was not bounded")
    for phase in ("before", "after"):
        expected = []
        for role, pid_key in (("manager", "manager_pid"), ("helper", "helper_pid"), ("child", "pid")):
            expected.append(dict(role=role, pid=common.pid(row[pid_key]),
                exit_code=None if phase == "before" else row[role + "_exit_code"]))
        for item in interruption[phase]:
            require(type(item.get("pid")) is int, "unobserved interrupted process identity")
            if phase == "after":
                require(type(item.get("exit_code")) is int, "unobserved bounded process completion")
        exact(interruption[phase], expected, "same retained processes alive before and signalled after wizard kill")


def pins_value(value):
    exact(set(value), {"schema", "slots"}, "pin root fields")
    exact(value["schema"], "pianino.rust-setup.inputs.v1", "pin schema")
    exact(set(value["slots"]), {"A", "B"}, "two actual setup inputs")
    pins = value["slots"]
    for slot, row in pins.items():
        exact(set(row), {"commit", "portable_sha256", "run_id", "run_attempt", "sequence"}, "pin fields " + slot)
        common.identity(row["commit"], 40)
        common.identity(row["portable_sha256"])
        for key in ("run_id", "run_attempt", "sequence"):
            require(type(row[key]) is int and 0 < row[key] < 2**64, "invalid pin " + key)
    require(pins["A"]["sequence"] < pins["B"]["sequence"], "setup sequence does not increase")
    for key in ("commit", "portable_sha256", "run_id"):
        require(pins["A"][key] != pins["B"][key], "one app claimed as two inputs")
    return pins


def inputs(path, paths):
    value = common.parse_json(contract.bounded_file(path, 8192))
    pins = pins_value(value)
    packages = {}
    for slot in "AB":
        row = pins[slot]
        packages[slot] = contract.inspect_portable(contract.bounded_file(paths[slot]), row["portable_sha256"], row["commit"])
        exact(packages[slot].inventory_sha256, common.inventory(packages[slot].files, packages[slot].schema),
              "Portable inventory " + slot)
    return value, packages


def signature_inputs(pins, packages, commit):
    common.identity(commit, 40)
    values = pins_value(pins)
    packets = []
    for slot in "AB":
        item = packages[slot]
        exact(item.inventory_sha256, common.inventory(item.files, item.schema),
              "independent versioned signing inventory " + slot)
        fields = ["PNUP4", "PianinoStudio.Rust", "windows-x86_64", "internal-test", "portable",
                  "3.18.7", "RSA3072-SHA256-PKCS1", "@ANCHOR@", str(values[slot]["sequence"]),
                  item.source_commit, str(len(item.raw)), item.sha256, item.inventory_sha256, ""]
        packets.append(dict(name=slot, fields=fields))
    return dict(schema="pianino.rust-setup.signature-inputs.v1", commit=commit, pins=pins, packets=packets)


def signatures(folder, pins, packages, commit):
    value = common.parse_json(contract.bounded_file(folder / "setup-signatures.json", 16384))
    for key, expected in dict(schema="pianino.rust-setup.signatures.v1", commit=commit,
                              publisher_key_used=False, private_key_exported=False,
                              outer_packages_signed=False, release_accepted=False).items():
        exact(value.get(key), expected, "signature " + key)
    public = common.load_file(folder, value["public"], 384)
    require(len(public) == 384 and value["public"]["file"] == "setup-public.bin", "test public key differs")
    anchor = digest(public)
    expected = signature_inputs(pins, packages, commit)
    exact(common.parse_json(common.load_file(folder, value["input"])), expected, "exact signing inputs")
    exact([r["name"] for r in value["envelopes"]], ["A", "B"], "signed setup scope")
    for row, packet in zip(value["envelopes"], expected["packets"]):
        payload = "\n".join(anchor if v == "@ANCHOR@" else v for v in packet["fields"]).encode("ascii")
        raw = common.load_file(folder, row["manifest"], 1024)
        exact(raw, payload, "original signed manifest")
        common.verify_rsa(public, raw, common.load_file(folder, row["signature"], 384))
    return value


def release_fields(slot, pins, packages):
    row, item = pins[slot], packages[slot]
    return [str(row["sequence"]), row["commit"], str(len(item.raw)), row["portable_sha256"], item.inventory_sha256]


def replay(files, pins, packages):
    """Read the existing PNUP4 ledgers without trusting controller conclusions."""
    require(re.fullmatch(rb"PNPROFILE1 [0-9a-f]{64}\n", files.get("profile.identity", b"")), "profile binding missing")
    trials, updates = {s: [] for s in "AB"}, []
    for name, raw in sorted(files.items()):
        if name in ("profile.identity", "deployment.enabled", "launch.pending"):
            continue
        trial = re.fullmatch(r"([0-9a-f]{64})\.([0-3])\.trial", name)
        update = re.fullmatch(r"deployment-([0-9]{8})\.record", name)
        if trial:
            package, index = trial.groups()
            slots = [s for s in "AB" if pins[s]["portable_sha256"] == package]
            require(len(slots) == 1, "unrecognized trial release")
            match = re.fullmatch(rb"PNTRIAL1 ([0-9a-f]{64}) ([0-3]) ([1-9][0-9]*) ([0-9a-f]{32}) (Started|Ready|EarlyExit)\n", raw)
            require(match is not None, "trial record malformed")
            p, i, pid, nonce, event = [v.decode("ascii") for v in match.groups()]
            require((p, i) == (package, index) and int(nonce, 16) > 0, "trial identity differs")
            common.pid(int(pid))
            trials[slots[0]].append((int(index), int(pid), nonce, event))
        elif update:
            index = int(update[1])
            parts = raw.decode("ascii").split()
            require(len(parts) == 8 and parts[:2] == ["PNDEPLOY1", str(index)], "deployment record malformed")
            slots = [s for s in "AB" if parts[3:] == release_fields(s, pins, packages)]
            require(len(slots) == 1 and raw == (" ".join(parts) + "\n").encode("ascii"), "deployment identity differs")
            updates.append((index, parts[2], slots[0]))
        else:
            raise ValueError("unknown state member " + name)
    routes = {}
    for slot, records in trials.items():
        require([r[0] for r in records] == list(range(len(records))), "trial record gap")
        accepted, nonces = False, set()
        for index, process, nonce, event in records:
            require(not accepted, "trial appended after Ready")
            if index % 2 == 0:
                require(event == "Started" and nonce not in nonces, "invalid trial start")
                nonces.add(nonce)
            else:
                require(records[index - 1][1:3] == (process, nonce) and event in ("Ready", "EarlyExit"), "crossed trial reply")
                accepted = event == "Ready"
        routes[slot] = "Accepted" if accepted else "Waiting" if len(records) % 2 else "Trial" if not records else "RetryManually" if len(records) == 2 else "Previous"
    active = pending = None
    history, seen, floor = [], set(), 0
    require((files.get("deployment.enabled") == files.get("deployment-00000000.record") and bool(updates))
            if "deployment.enabled" in files else not updates, "partial or unbound initialization")
    for expected, (index, action, slot) in enumerate(updates):
        require(index == expected, "deployment record gap")
        if action == "Initialize":
            require(index == 0 and active is None and routes[slot] == "Accepted", "unacknowledged initial installation")
            active, floor = slot, pins[slot]["sequence"]
            seen.add(slot)
        elif action == "Offer":
            require(active is not None and pending is None and slot not in seen and pins[slot]["sequence"] > floor, "invalid update offer")
            pending, floor = slot, pins[slot]["sequence"]
            seen.add(slot)
        elif action == "Activate":
            require(slot == pending and routes[slot] == "Accepted", "activation without actual Ready")
            history.append(active)
            active, pending = slot, None
        elif action == "Reject":
            require(slot == pending and routes[slot] == "Previous", "rejection without two exits")
            pending = None
        elif action == "Rollback":
            require(slot == active and pending is None and history, "invalid explicit rollback")
            active = history.pop()
            require(routes[active] == "Accepted", "unaccepted rollback destination")
        else:
            raise ValueError("unknown installation action")
    if "launch.pending" in files:
        frame = re.fullmatch(rb"PNLAUNCH2 ([0-9a-f]{64}) ([0-9a-f]{32}) (Trial|Accepted)\n", files["launch.pending"])
        require(frame is not None and int(frame[2], 16) > 0, "launch intent malformed")
        slots = [s for s in "AB" if pins[s]["portable_sha256"] == frame[1].decode("ascii")]
        require(len(slots) == 1, "unknown launch intent")
        if frame[3] == b"Trial":
            require(trials[slots[0]] and trials[slots[0]][-1][2] == frame[2].decode("ascii"), "launch nonce differs")
    return dict(active=active, previous=history[-1] if history else None, pending=pending, floor=floor,
                events=[(action, slot) for _, action, slot in updates], trials=trials, routes=routes)


def setup_identity(raw, anchor, first, launcher):
    parts = raw.decode("ascii").split("\n")
    require(len(parts) == 6 and parts[0] == "PNSETUP1" and parts[-1] == "", "setup marker format")
    exact((parts[1], parts[3], parts[4]), (anchor, first, launcher), "immutable setup identity")
    require(re.fullmatch(r"(?:[0-9a-f]{4}){1,32767}", parts[2]), "profile path encoding")
    profile = b"".join(int(parts[2][i:i + 4], 16).to_bytes(2, "little") for i in range(0, len(parts[2]), 4))
    text = profile.decode("utf-16-le")
    require(text.startswith("\\\\?\\") and "\0" not in text, "canonical profile path differs")
    return b"PNPROFILE1 " + digest(profile).encode("ascii") + b"\n"


def compiler(raw):
    lines = raw.decode("utf-8-sig").splitlines()
    require(lines and lines[0].split()[:2] == ["rustc", "1.88.0"] and "host: x86_64-pc-windows-msvc" in lines,
            "setup compiler must be pinned Rust 1.88.0 Windows MSVC")


def native_png(raw, width, height, *, dialog=False, pixels=False):
    require(raw.startswith(b"\x89PNG\r\n\x1a\n") and (200 if dialog else 640) <= width <= 1920
            and (100 if dialog else 400) <= height <= 1080, "native setup PNG missing")
    at, kinds, compressed = 8, [], bytearray()
    while at < len(raw):
        require(at + 12 <= len(raw), "truncated PNG")
        length, = struct.unpack_from(">I", raw, at)
        require(at + length + 12 <= len(raw), "truncated PNG chunk")
        kind, body = raw[at + 4:at + 8], raw[at + 8:at + 8 + length]
        crc, = struct.unpack_from(">I", raw, at + 8 + length)
        require(zlib.crc32(kind + body) & 0xffffffff == crc, "PNG CRC differs")
        kinds.append(kind)
        if kind == b"IHDR": exact(struct.unpack(">IIBBBBB", body), (width, height, 8, 2, 0, 0, 0), "native PNG format")
        elif kind == b"IDAT": compressed.extend(body)
        elif kind == b"IEND": require(length == 0 and at + 12 == len(raw), "PNG trailing bytes")
        else: raise ValueError("unrecognized PNG chunk")
        at += length + 12
    require(kinds and kinds[0] == b"IHDR" and kinds[-1] == b"IEND" and kinds.count(b"IHDR") == kinds.count(b"IEND") == 1, "PNG structure differs")
    limit = height * (width * 3 + 1)
    decoder = zlib.decompressobj()
    data = decoder.decompress(compressed, limit + 1)
    require(len(data) == limit and decoder.eof and not decoder.unused_data and not decoder.unconsumed_tail, "PNG raster differs")
    colors, rgb = Counter(), bytearray()
    for row in range(height):
        scan = data[row * (width * 3 + 1):(row + 1) * (width * 3 + 1)]
        require(scan[0] == 0, "unexpected PNG filter")
        rgb.extend(scan[1:])
        colors.update(zip(scan[1::3], scan[2::3], scan[3::3]))
    require(len(colors) >= 16 and colors.most_common(1)[0][1] < width * height * .97, "blank native wizard image")
    background, surface, accent = (colors[c] for c in ((8, 9, 20), (20, 22, 43), (68, 255, 223)))
    require(background > width * height // (10 if dialog else 8)
            and surface > width * height // (100 if dialog else 8) and accent > 30,
            "native wizard has no actual Neon background, surface or action")
    result = dict(width=width, height=height, colors=len(colors), theme="neon",
                  background_pixels=background, surface_pixels=surface, accent_pixels=accent)
    return (result, bytes(rgb)) if pixels else result


def setup_geometry(value, dialog=False):
    common.pid(value["pid"])
    require(type(value["hwnd"]) is int and value["hwnd"] > 0, "setup HWND missing")
    exact(value["class"], "#32770" if dialog else "PianinoNativeSetup1", "setup geometry class")
    exact(value["dpi"], 96, "actual setup runner DPI")
    exact((value["monitor_dpi_changed"], value["os_high_contrast_changed"]), (False, False), "physical theme settings changed")
    width, height = value["client"]
    require(all(type(v) is int for v in value["client"] + value["origin"]), "setup physical bounds must be integer")
    controls = value["controls"]
    exact([r["id"] for r in controls], [str(i) for i in ((6, 7) if dialog else SETUP_CONTROL_IDS)], "exact native control coverage")
    for i, row in enumerate(controls):
        exact(row["pid"], value["pid"], "native child owner")
        require(type(row["hwnd"]) is int and row["hwnd"] > 0 and type(row["style"]) is int
                and type(row["enabled"]) is bool and type(row["focused"]) is bool, "native child type differs")
        x, y, w, h = row["bounds"]
        require(all(type(v) is int for v in row["bounds"]) and 0 <= x < x+w <= width and 0 <= y < y+h <= height,
                "native child escapes client: " + row["id"])
        exact(bool(row["style"] & 0x08000000), not row["enabled"], "native disabled style differs")
        identity = int(row["id"])
        expected = "button" if dialog or 201 <= identity <= 209 else "edit" if identity in (101, 102, 103, 302) else "static"
        exact(row["class"].lower(), expected, "native provider class changed")
        if expected == "button":
            require(row["style"] & 15 in (0, 1), "button replaced by owner-draw or another type")
            require(type(row["button_state"]) is int, "native button state absent")
        for prior in controls[:i]:
            a, b, c, d = prior["bounds"]
            require(x+w <= a or a+c <= x or y+h <= b or b+d <= y, "native setup controls overlap")
    selected = next((r for r in controls if int(r["id"]) == value["default_id"]), None)
    require(selected is not None and selected["class"].lower() == "button" and selected["enabled"], "native default action absent or disabled")
    return controls


def neon_controls(rgb, width, height, geometry):
    require(len(rgb) == width * height * 3 and geometry["client"] == [width, height], "setup pixels/geometry disagree")
    for row in geometry["controls"]:
        if row["class"].lower() != "button":
            continue
        x, y, w, h = row["bounds"]
        require(w > 16 and h > 12, "button text region missing")
        pixels = [rgb[((y+dy)*width+x+dx)*3:((y+dy)*width+x+dx)*3+3]
                  for dy in range(6, h-6) for dx in range(8, w-8)]
        require(sum(p in (b"\x14\x16\x2b", b"\x2b\x30\x4b") for p in pixels) > len(pixels)//2
                and sum(max(p) > 0x80 for p in pixels) > 10, "empty or non-Neon native button: " + row["id"])
        if not row["enabled"]:
            require(all(all(c <= maximum for c, maximum in zip(p, (0xa7, 0xaf, 0xd0))) for p in pixels),
                    "disabled button label contains a bright embossed pass")


def uia_json(raw):
    def unique(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, "duplicate setup UIA JSON key")
            result[key] = value
        return result
    value = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
    require(type(value) is dict, "setup UIA response is not an object")
    return value


def uia_native_control(node, native, geometry):
    require(node["id"] == native["id"] and node["hwnd"] == native["hwnd"] and node["pid"] == native["pid"]
            and node["class"].lower() == native["class"].lower() and node["framework"] == "Win32",
            "UIA/native control ownership mismatch")
    exact((node["enabled"], node["focused"]), (native["enabled"], native["focused"]), "UIA/native state disagreement")
    x, y, w, h = native["bounds"]
    expected = [geometry["origin"][0]+x, geometry["origin"][1]+y, w, h]
    require(len(node["bounds"]) == 4 and all(type(v) in (int, float) for v in node["bounds"])
            and all(abs(a-b) <= 1 for a, b in zip(node["bounds"], expected)), "UIA/native physical bounds disagree")
    if native["class"].lower() == "button":
        require(node["invoke"] is True and node["control_type"] == "ControlType.Button" and bool(node["name"].strip()),
                "native button Invoke/name absent")
    if node["id"] in ("101", "102", "103"):
        # The Microsoft WindowsEditBox proxy reports disabled controls as
        # read-only as well as controls carrying ES_READONLY. These three
        # native fields keep their editable style even while disabled.
        require(node["control_type"] == "ControlType.Edit" and node["value_pattern"] is True
                and type(node["value"]) is str and not native["style"] & 0x800
                and node["readonly"] is (not native["enabled"]), "native single-line ValuePattern state differs")
    if node["id"] == "302":
        require(node["text_pattern"] is True and node["text_readonly"] is True
                and type(node["text"]) is str and bool(node["text"].strip()), "native status TextPattern is not readable/read-only")


def uia_preflight(nodes, geometry):
    controls = {row["id"]: row for row in setup_geometry(geometry)}
    exact([node["id"] for node in nodes], list(UIA_PREFLIGHT), "owned preflight control coverage")
    for node in nodes:
        uia_native_control(node, controls[node["id"]], geometry)


def setup_appearance(folder, value, ui):
    evidence = value["accessibility"]
    ready = UIA_READY
    exact(evidence["client"], ready, "native setup external UIA API")
    require(type(evidence["exit_code"]) is int and evidence["exit_code"] == 0, "setup UIA client failed")
    lines = common.load_file(folder, evidence["transcript"], 1 << 20).splitlines(keepends=True)
    commands = evidence["commands"]
    require(0 < len(commands) < 128 and len(lines) == len(commands) + 1, "setup UIA transcript length differs")
    exact(uia_json(lines[0]), ready, "retained UIA ready line")
    before = ("ordinary_bind", "ordinary_preflight", "source_value", "profile_value", "source_focus", "source_node", "tab_source_result",
              "plan_tab_focus", "plan_tab_node", "tab_skips_disabled_result", "plan_space_focus", "plan_space_node",
              "space_baseline", "space_refusal", "enter_clear", "enter_restore", "enter_baseline",
              "source_enter_focus", "source_enter_node", "enter_refusal", "invoke_clear", "invoke_restore",
              "invoke_baseline", "invoke_plan", "invoke_refusal", "disabled_apply", "disabled_apply_state")
    labels = list(before) + [label + suffix for label in APPEARANCE for suffix in ("_bind", "_focus", "_snapshot")] + ["quit"]
    exact([r["label"] for r in commands], labels, "ordered native UIA actions and snapshots")
    responses, requests, ordinals = {}, {}, {}
    for ordinal, (row, line) in enumerate(zip(commands, lines[1:]), 1):
        exact(row["ordinal"], ordinal, "UIA ordinal")
        exact((row["response_bytes"], row["response_sha256"]), (len(line), digest(line)), "UIA response bytes")
        response = uia_json(line)
        label = row["label"]
        if label == "disabled_apply":
            require(response.get("ok") is False and response.get("error") == "System.Windows.Automation.ElementNotEnabledException",
                    "disabled Apply was not refused by native UIA")
        else:
            require(response.get("ok") is True, "failed setup UIA operation: " + label)
        responses[label], requests[label], ordinals[label] = response, row["request"], ordinal
    result = lambda label: responses[label]["result"]
    ordinary = ui["ordinary-refused"]
    root = result("ordinary_bind")
    require(root["pid"] == ordinary["pid"] and root["class"] == "PianinoNativeSetup1" and root["framework"] == "Win32",
            "ordinary UIA root differs")
    exact(requests["ordinary_bind"], dict(op="bind", hwnd=root["hwnd"], pid=root["pid"]), "owned ordinary UIA bind")
    initial = evidence["initial_geometry"]
    exact((initial["hwnd"], initial["pid"]), (root["hwnd"], root["pid"]), "preflight uses the owned ordinary HWND")
    exact(requests["ordinary_preflight"], dict(op="snapshot", ids=list(UIA_PREFLIGHT)), "preflight precedes every Value action")
    uia_preflight(result("ordinary_preflight"), initial)
    for label, identity, text in (("source_value", "101", ordinary["source"]), ("profile_value", "103", ordinary["profile"]),
                                  ("enter_clear", "101", ""), ("enter_restore", "101", ordinary["source"]),
                                  ("invoke_clear", "101", ""), ("invoke_restore", "101", ordinary["source"])):
        exact(requests[label], dict(op="set-value", id=identity, value=text), "real native Value action")
        exact(result(label), True, "Value action completed")
    for label, identity in (("source", "101"), ("plan_tab", "202"), ("plan_space", "202"), ("source_enter", "101")):
        exact(requests[label + "_focus"], dict(op="focus", id=identity), "real UIA focus action")
        exact(requests[label + "_node"], dict(op="node", id=identity), "focus observation identity")
        row = result(label + "_node")
        require(row["pid"] == root["pid"] and row["id"] == identity and row["focused"] is True and row["enabled"] is True,
                "UIA focus was not observed")
    for label, identity in (("tab_source", "201"), ("tab_skips_disabled", "206")):
        exact(requests[label + "_result"], dict(op="node", id=identity), "Tab result identity")
        require(result(label + "_result")["focused"] is True and result(label + "_result")["pid"] == root["pid"], "Tab focus result differs")
    for route in ("space", "enter", "invoke"):
        for stage, phrase in (("baseline", "Поля изменены"), ("refusal", "Доверенный издатель не задан")):
            label = route + "_" + stage
            exact(requests[label], dict(op="node", id="302"), "status baseline/refusal observation")
            row = result(label)
            require(row["id"] == "302" and row["pid"] == root["pid"] and row["text_pattern"] is True
                    and row["text_readonly"] is True and phrase in row["text"], "missing independently observed status transition")
    exact(requests["invoke_plan"], dict(op="invoke", id="202"), "real enabled Invoke action")
    exact(requests["disabled_apply"], dict(op="invoke", id="203"), "real disabled Invoke action")
    exact(requests["disabled_apply_state"], dict(op="node", id="203"), "disabled state observation")
    disabled = result("disabled_apply_state")
    require(disabled["id"] == "203" and disabled["pid"] == root["pid"] and disabled["enabled"] is False
            and disabled["invoke"] is True and disabled["framework"] == "Win32", "disabled native BUTTON contract changed")

    views = value["appearance"]
    exact([row["label"] for row in views], list(APPEARANCE), "seven actual Neon setup states")
    images = {}
    for row in views:
        label, dialog = row["label"], row["dialog"]
        exact(dialog, label == "confirmation", "owned confirmation classification")
        image = row["image"]
        geometry = image["geometry"]
        exact((row["hwnd"], row["pid"]), (geometry["hwnd"], geometry["pid"]), "appearance native binding")
        require(image["pid"] == row["pid"] and image["capture"] == "PrintWindow-owned-client", "appearance capture provenance")
        controls = setup_geometry(geometry, dialog)
        bind = dict(op="bind-dialog" if dialog else "bind", hwnd=row["hwnd"], pid=row["pid"])
        if dialog:
            bind["owner"] = images["initial-plan"]["geometry"]["hwnd"]
        exact(requests[label + "_bind"], bind, "UIA and capture use the same owned HWND")
        bound = result(label + "_bind")
        require(bound["pid"] == row["pid"] and bound["hwnd"] == row["hwnd"] and bound["class"] == geometry["class"]
                and bound["framework"] == "Win32", "native UIA provider root changed")
        identities = [str(i) for i in ((6, 7) if dialog else SETUP_CONTROL_IDS)]
        exact(requests[label + "_snapshot"], dict(op="snapshot", ids=identities), "UIA snapshot coverage")
        nodes = result(label + "_snapshot")
        exact([node["id"] for node in nodes], identities, "UIA ordered controls")
        exact(requests[label + "_focus"], dict(op="focus", id=row["focused_id"]), "captured native focus action")
        for node, native in zip(nodes, controls):
            uia_native_control(node, native, geometry)
        focused = [node["id"] for node in nodes if node["focused"]]
        exact(focused, [row["focused_id"]], "captured focus is not visible to native UIA")
        raw = common.load_file(folder, image, 8 << 20)
        pixels, rgb = native_png(raw, image["width"], image["height"], dialog=dialog, pixels=True)
        exact({key: image[key] for key in pixels}, pixels, "retained actual Neon pixels")
        neon_controls(rgb, image["width"], image["height"], geometry)
        images[label] = image
        by_id = {node["id"]: node for node in nodes}
        if label in ("ordinary-refused", "ordinary-compact"):
            require(row["pid"] == ordinary["pid"] and by_id["203"]["enabled"] is False and geometry["default_id"] == 202,
                    "ordinary setup exposed an install action")
        if label in ("initial-plan", "plan-compact"):
            require(row["pid"] == ui["initial-plan"]["pid"] and by_id["203"]["enabled"] is True and geometry["default_id"] == 203,
                    "verified plan lacks its explicit primary action")
        if label in ("ordinary-refused", "ordinary-compact", "initial-plan", "plan-compact", "after-rollback"):
            page = ui["ordinary-refused" if label.startswith("ordinary") else "initial-plan" if label in ("initial-plan", "plan-compact") else label]
            exact(by_id["302"]["text"], common.load_file(folder, page["body"]).decode("utf-8"), "UIA and retained status text differ")
            for identity, field in (("101", "source"), ("102", "destination"), ("103", "profile")):
                exact(by_id[identity]["value"], page[field], "UIA/native edit value differs")
        if label == "install-busy":
            require(row["pid"] == ui["initial-plan"]["pid"] and geometry["default_id"] == 209
                    and by_id["209"]["enabled"] is True
                    and all(by_id[str(i)]["enabled"] is False for i in (101, 102, 103, *range(201, 209))), "busy state actions differ")
        if dialog:
            exact(geometry["default_id"], 7, "confirmation default must remain No")
        if label == "after-rollback":
            require(row["pid"] == ui[label]["pid"] and geometry["default_id"] == 204 and by_id["204"]["enabled"] is True
                    and by_id["205"]["enabled"] is False, "retained launcher/rollback state differs")
    for label in ("ordinary-compact", "plan-compact"):
        exact(images[label]["geometry"]["client"], [840, 600], "actual compact setup size")
    for image in value["wizard_captures"]:
        exact({k: v for k, v in image.items() if k != "label"}, images[image["label"]], "existing wizard capture rebound")
    keys = evidence["keyboard"]
    routes = [("tab_source", "101", 9, "201", "source_node"),
              ("tab_skips_disabled", "202", 9, "206", "plan_tab_node"),
              ("space_plan", "202", 32, None, "space_baseline"),
              ("enter_plan", "101", 13, None, "source_enter_node"),
              ("escape_close", "101", 27, None, "ordinary-compact_snapshot"),
              ("enter_default_no", "7", 13, None, "confirmation_snapshot")]
    exact(len(keys), len(routes), "native keyboard route count")
    for row, (label, identity, key, target, after) in zip(keys, routes):
        parent = images["confirmation"]["geometry"] if label == "enter_default_no" else root
        closed = label == "escape_close"
        exact(row, dict(label=label, pid=parent["pid"], hwnd=parent["hwnd"], id=identity, key=key,
                        target=target, closed=closed, after_command=ordinals[after], exit_code=0 if closed else None),
              "exact native queued keyboard route")
    exact(requests["quit"], dict(op="quit"), "UIA client quit")
    return dict(states=len(views), captures=len(images), uia_commands=len(commands), keyboard_routes=len(keys),
                native_button_provider=True, disabled_invoke_refusals=1, actual_dpi=96,
                font_fixture_scales=[100, 125, 150, 200], monitor_dpi_changed=False, os_high_contrast_changed=False)


def observation(row, slot, process, library):
    expected = dict(slot=slot, pid=process, home=1, notes=0, frame=0, audio=0,
                    library_open=int(library), library_count=1 if library else -1,
                    library_rows=1 if library else -1, library_marked=1 if library else -1,
                    library_current=0 if library else -1, binding_error=0,
                    bindings=[117, 115, 114], client=[960, 600])
    exact({k: row[k] for k in expected}, expected, "real stopped application observation")


def verify(path, commit):
    folder = path.parent
    value = common.parse_json(contract.bounded_file(path, common.MAX_SMALL))
    flags(value)
    exact(value["setup_commit"], common.identity(commit, 40), "setup source identity")
    require(not value.get("process_failures"), "native cleanup failed")
    pin_document = common.parse_json(common.load_file(folder, value["pins"], 8192))
    pins = pins_value(pin_document)
    exact(value["application_commits"], {s: pins[s]["commit"] for s in "AB"}, "app sources separated from setup source")
    packages = {s: contract.inspect_portable(common.load_file(folder, value["inputs"][s], contract.MAX_ZIP),
                 pins[s]["portable_sha256"], pins[s]["commit"]) for s in "AB"}
    signed = signatures(folder / "signatures", pin_document, packages, commit)
    anchor = signed["public"]["sha256"]
    exact([r["path"] for r in value["source_manifest"]], list(SOURCE_FILES), "transitive setup source coverage")
    for row in value["source_manifest"]:
        require(row["file"] == "source/" + row["path"], "rebound source path")
        exact(common.load_file(folder, row), (ROOT / row["path"]).read_bytes(), "source " + row["path"])
    exact(common.parse_json((folder / "source/Release3187Package/rust_setup_inputs.json").read_bytes()), pin_document, "frozen setup pins")
    compiler(common.load_file(folder, value["compiler"], 16384))
    helpers = {name: common.load_file(folder, value["helpers"][name], 16 << 20) for name in ("ordinary", "internal")}
    require(all(raw.startswith(b"MZ") for raw in helpers.values()) and helpers["ordinary"] != helpers["internal"], "distinct native setup executables required")
    build = common.parse_json(common.load_file(folder, value["compile"], 8192))
    exact(build, dict(schema="pianino.rust-setup.compile.v1", setup_commit=commit, rustc="1.88.0",
                     target="x86_64-pc-windows-msvc", ordinary_cfg=["current_setup"], ordinary_anchor=None,
                     internal_cfg=["current_setup", "current_setup_test", "current_native_proof"],
                     internal_anchor=anchor, publisher_key_used=False), "native compile contract")
    exact(set(value["test_logs"]), set(HELPER_TESTS), "exact native helper log coverage")
    for name in HELPER_TESTS:
        raw = common.load_file(folder, value["test_logs"][name], 65536).decode("utf-8-sig")
        helper_test_log(name, raw)
    states, raw_states = {}, {}
    for row in value["states"]:
        require(row["stage"] not in states, "duplicate state snapshot")
        files = {r["path"]: common.load_file(folder, r, 1024) for r in row["files"]}
        require(len(files) == len(row["files"]), "duplicate state member")
        states[row["stage"]], raw_states[row["stage"]] = replay(files, pins, packages), files
    expected_stages = {label + ending for label, _, _, _, _ in TRIALS for ending in ("-waiting", "-finished")}
    expected_stages.update(label + "-ready" for label, _, _, _, terminal in TRIALS if terminal == "Accepted")
    expected_stages.update(("interrupted-recovered", "rollback-cancelled", "after-rollback", "main-final", "interrupted-final"))
    exact(set(states), expected_stages, "exact durable coverage")
    stage_roots = {label + ending: root for label, root, _, _, _ in TRIALS
                   for ending in ("-waiting", "-ready", "-finished")}
    stage_roots.update({"interrupted-recovered": "interrupted", "interrupted-final": "interrupted",
                       "rollback-cancelled": "main", "after-rollback": "main", "main-final": "main"})
    for stage, files in raw_states.items():
        final = raw_states[stage_roots[stage] + "-final"]
        for name, raw in files.items():
            if name != "launch.pending":
                exact(raw, final.get(name), "immutable record changed or disappeared: " + stage + "/" + name)
    for name, expected, active, floor in (("main-final", [("Initialize", "A"), ("Offer", "B"), ("Activate", "B"), ("Rollback", "B")], "A", pins["B"]["sequence"]),
                                        ("interrupted-final", [("Initialize", "A")], "A", pins["A"]["sequence"])):
        state = states[name]
        exact((state["events"], state["active"], state["previous"], state["pending"], state["floor"]),
              (expected, active, None, None, floor), "final retained selection " + name)
        require("launch.pending" not in raw_states[name], "owned launch still pending")
    passive_owners = []
    for root in ("main", "interrupted"):
        data = value["roots"][root]
        raw = common.load_file(folder, data["intent"], 131400)
        exact(raw, common.load_file(folder, data["identity"], 131400), "immutable root commit")
        binding = setup_identity(raw, anchor, pins["A"]["portable_sha256"], digest(helpers["internal"]))
        exact(raw_states[root + "-final"]["profile.identity"], binding, "journal bound to selected profile")
        exact(common.load_file(folder, data["launcher"], 16 << 20), helpers["internal"], "retained launcher bytes")
        wanted = "AB" if root == "main" else "A"
        exact(set(data["releases"]), set(wanted), "retained real releases")
        exact(set(data["retained_packages"]), set(wanted), "retained signed transports")
        for slot in wanted:
            rows = data["releases"][slot]
            exact([r["path"] for r in rows], sorted(common.payload_order(packages[slot].files, packages[slot].schema)),
                  "retained exact versioned inventory")
            for row in rows:
                exact(common.load_file(folder, row, 128 << 20), packages[slot].files[row["path"]], "retained payload " + slot + "/" + row["path"])
            retained = data["retained_packages"][slot]
            exact([r["path"] for r in retained], ["portable.zip", "portable.zip.key", "portable.zip.pnup4", "portable.zip.sig"], "complete retained envelope")
            envelope = next(row for row in signed["envelopes"] if row["name"] == slot)
            expected = [packages[slot].raw, common.load_file(folder / "signatures", signed["public"], 384),
                        common.load_file(folder / "signatures", envelope["manifest"], 1024),
                        common.load_file(folder / "signatures", envelope["signature"], 384)]
            for row, raw in zip(retained, expected):
                exact(common.load_file(folder, row, contract.MAX_ZIP), raw, "actual retained transport/sidecar " + row["path"])
        modes, raw_logs = Counter(), []
        expected_modes = ({"first": 1, "install-init": 1, "launch-installed": 2, "offer-installed": 1,
                           "install-first": 1, "rollback-installed": 1} if root == "main" else
                          {"first": 1, "recover": 1, "manual-retry": 1, "install-init": 1})
        for row in data["logs"]:
            match = re.fullmatch(r"([0-9]{8})-([a-z-]+)\.log", row["path"])
            require(match is not None, "unexpected helper log path")
            mode = match[2]
            raw = common.load_file(folder, row, 16384)
            lines = raw.decode("ascii").splitlines()
            require(lines and re.fullmatch(r"PNSETUP-COMMAND1 " + re.escape(mode) + r" [1-9][0-9]*", lines[0]), "helper log identity")
            require(int(match[1]) == modes[mode], "helper log sequence gap")
            modes[mode] += 1
            raw_logs.append(raw)
            verified = lambda slot: f"VERIFIED {pins[slot]['sequence']} {pins[slot]['commit']} {pins[slot]['portable_sha256']}"
            installed = lambda floor, pending="-": f"INSTALLED {pins['A']['portable_sha256']} {pins['A']['sequence']} {floor} - {pending}"
            if mode == "install-init":
                exact(lines[1:], [verified("A"), "INITIALIZATION READY " + pins["A"]["portable_sha256"], installed(pins["A"]["sequence"])], "actual initialization helper")
            elif mode == "offer-installed":
                exact(lines[1:], [verified("A"), verified("B"), installed(pins["B"]["sequence"], pins["B"]["portable_sha256"])], "actual offer helper")
            elif mode == "rollback-installed":
                exact(lines[1:], [verified("A"), verified("B"), installed(pins["B"]["sequence"])], "actual rollback helper")
            elif mode == "recover":
                exact(lines[1:], [verified("A"), "RetryManually"], "actual abandoned Job recovery helper")
        exact(dict(modes), expected_modes, "complete native helper log coverage")
        expected_owner_paths = [row["path"].removesuffix(".log") + ".pnowner"
                                for row in data["logs"] if row["path"].endswith("-launch-installed.log")]
        owner_rows = data["owner_traces"]
        exact([row["path"] for row in owner_rows], expected_owner_paths,
              "all passive owner traces are retained separately")
        for row in owner_rows:
            require(row["file"] == "owner-traces/" + root + "/" + row["path"],
                    "rebound passive owner trace path")
            command_name = row["path"].removesuffix(".pnowner") + ".log"
            command_row = next(item for item in data["logs"] if item["path"] == command_name)
            command_raw = common.load_file(folder, command_row, 16384)
            matches = [trial for trial in value["trials"] if trial["root"] == root
                       and trial["mode"] == "launch-installed"
                       and common.load_file(folder, trial["log"], 16384) == command_raw]
            require(len(matches) == 1, "passive owner trace has no unique actual launch")
            trial = matches[0]
            passive_owners.append(passive_owner_trace(common.load_file(folder, row, 65536),
                                  trial, pins[trial["slot"]]["portable_sha256"]))
        for row in value["trials"]:
            if row["root"] == root:
                require(common.load_file(folder, row["log"], 16384) in raw_logs, "trial transcript absent from actual root logs")
    require(len({files["profile.identity"] for files in raw_states.values()}) == 1, "profile rebound between roots")
    exact([(r["label"], r["root"], r["slot"], r["mode"], r["terminal"]) for r in value["trials"]], list(TRIALS), "actual setup launch sequence")
    trial_rows = {r["label"]: r for r in value["trials"]}
    nonces = set()
    for row in value["trials"]:
        label, slot = row["label"], row["slot"]
        process, helper = common.pid(row["pid"]), common.pid(row["helper_pid"])
        common.pid(row["manager_pid"])
        for name in ("helper_exit_code", "child_exit_code"):
            require(type(row.get(name)) is int and 0 <= row[name] < 2**32, "missing exact Windows process exit code")
        exact(row["image_sha256"], digest(packages[slot].files["Pianino_Studio.exe"]), "actual launched app bytes")
        raw = common.load_file(folder, row["log"], 16384)
        lines = raw.decode("ascii").splitlines()
        exact(lines[0], f"PNSETUP-COMMAND1 {row['mode']} {helper}", "actual managed helper")
        exact(lines[1], f"VERIFIED {pins[slot]['sequence']} {pins[slot]['commit']} {pins[slot]['portable_sha256']}", "pinned inner Portable")
        start = 3 if row["terminal"] == "PreviouslyAccepted" else 2
        exact(lines[start], f"STARTED {process}", "owned application PID")
        waiting, finished = states[label + "-waiting"], states[label + "-finished"]
        if row["terminal"] == "Accepted":
            records = waiting["trials"][slot]
            require(records and records[-1][1] == process and records[-1][3] == "Started", "unobserved pending launch")
            nonce = records[-1][2]
            require(nonce not in nonces, "reused process challenge")
            nonces.add(nonce)
            actual = common.load_file(folder, row["ready"], 160)
            common.ready_frame(actual, pins[slot]["portable_sha256"], process, nonce)
            exact(lines[start + 1:], [actual.decode("ascii").rstrip("\n"), "ACCEPTED", "EXIT 0"], "actual helper Ready/exit bytes")
            ready = states[label + "-ready"]
            exact(ready["trials"][slot][-1][1:], (process, nonce, "Ready"), "durable reply matches actual frame")
            if label == "update-B":
                exact((waiting["active"], waiting["pending"]), ("A", "B"), "old version retained until actual Ready")
                exact(ready["active"], "B", "accepted update activation")
            else:
                require(waiting["active"] is None and ready["active"] is None, "first install committed before app closed")
            exact(finished["active"], slot, "completed accepted version")
        elif row["terminal"] == "PreviouslyAccepted":
            exact(lines[start + 1:], ["EXIT 0"], "ordinary launcher must not forge a Ready")
            exact((waiting["active"], finished["active"]), (slot, slot), "ordinary retained choice")
        else:
            exact(lines[start + 1:], [], "interrupted wizard cannot emit Ready")
            terminated(row, value["interruption"])
            require(finished["active"] is None and finished["routes"][slot] == "Waiting", "crash invented an accepted first install")
            exact(waiting["trials"][slot][-1][1::2], (process, "Started"), "interrupted actual PID")
            exact(raw_states[label + "-finished"], raw_states[label + "-waiting"], "Job closure changed an unacknowledged trial")
        if row["terminal"] != "Interrupted":
            exact((row["helper_exit_code"], row["child_exit_code"]), (0, 0), "native helper/application completion")
            exact(row["manager_exit_code"], None, "wizard remains available after action")
    recovery = states["interrupted-recovered"]
    exact((recovery["active"], recovery["routes"]["A"]), (None, "RetryManually"), "explicit abandoned Job recovery")
    require("launch.pending" not in raw_states["interrupted-recovered"], "recovery retained stale intent")
    interrupted = states["interrupted-A-waiting"]["trials"]["A"][-1]
    exact(recovery["trials"]["A"][-1][1:], (interrupted[1], interrupted[2], "EarlyExit"), "recovery closed the exact abandoned attempt")
    exact(value["clean_exits"], [dict(label=label, slot=slot, pid=trial_rows[label]["pid"], code=0)
          for label, _, slot, _, terminal in TRIALS if terminal != "Interrupted"], "five observed clean application closes")
    expected_observations = [(label + "-" + part, label, slot, part == "library")
                             for label, _, slot, _, terminal in TRIALS
                             for part in (["home"] if terminal == "Interrupted" else ["home", "library"])]
    exact(len(value["observations"]), len(expected_observations), "owned window observation coverage")
    for row, (step, label, slot, library) in zip(value["observations"], expected_observations):
        exact(row["step"], step, "observed phase")
        observation(row, slot, trial_rows[label]["pid"], library)
    fixture = profile_evidence(folder, value["profile_inventories"])
    ui = {row["label"]: row for row in value["ui"]}
    exact(set(ui), {"ordinary-refused", "initial-plan", "confirmation-cancelled", "edited-plan-invalidated", "update-plan", "rollback-cancelled", "after-rollback", "interrupted-recovery", "retry-plan"}, "native wizard page coverage")
    for row in ui.values():
        common.pid(row["pid"])
        exact(row["class"], "PianinoNativeSetup1", "real wizard class")
        body = common.load_file(folder, row["body"], 131400).decode("utf-8")
        require(bool(body.strip()), "wizard page is empty")
    ordinary = ui["ordinary-refused"]
    require("Доверенный издатель не задан" in common.load_file(folder, ordinary["body"]).decode("utf-8")
            and ordinary["apply_enabled"] is False and ordinary["root_exists"] is False, "ordinary setup accepted a test authority")
    for label in ("initial-plan", "confirmation-cancelled", "edited-plan-invalidated"):
        require(ui[label]["root_exists"] is False, "inspection or cancelled confirmation wrote an installation")
    require(ui["initial-plan"]["apply_enabled"] is True and ui["edited-plan-invalidated"]["apply_enabled"] is False,
            "edited fields retained an executable stale plan")
    for label, slot in (("initial-plan", "A"), ("update-plan", "B"), ("retry-plan", "A")):
        body = common.load_file(folder, ui[label]["body"]).decode("utf-8")
        require(pins[slot]["commit"] in body and pins[slot]["portable_sha256"] in body, "displayed plan identity differs")
    exact(states["after-rollback"]["active"], "A", "confirmed rollback selection")
    exact(states["rollback-cancelled"]["active"], "B", "cancelled rollback retained current version")
    exact(raw_states["rollback-cancelled"], raw_states["update-B-finished"], "cancelled rollback preserves every durable byte")
    for image in value["wizard_captures"]:
        require(image["label"] in ui and image["pid"] == ui[image["label"]]["pid"], "wizard capture owner differs")
        pixels = native_png(common.load_file(folder, image, 8 << 20), image["width"], image["height"])
        exact({k: image[k] for k in pixels}, pixels, "actual wizard raster")
    exact([r["label"] for r in value["wizard_captures"]], ["ordinary-refused", "initial-plan"], "two actual wizard frames")
    appearance = setup_appearance(folder, value, ui)
    exact(len(value["captures"]), 1, "actual updated app frame")
    image = value["captures"][0]
    require(image["pid"] == trial_rows["update-B"]["pid"] and image["capture"] == "PrintWindow-owned-client", "app capture owner differs")
    pixels = common.png(common.load_file(folder, image, 8 << 20), image["width"], image["height"], "library-selected-one")
    exact({k: image[k] for k in pixels}, pixels, "real updated app scene")
    return dict(passed=True, setup_commit=commit, application_commits=value["application_commits"],
                native_launches=6, native_helper_commands=11, actual_ready_frames=3, durable_snapshots=len(states),
                profile_snapshots=len(PROFILE_STAGES), profile_files=len(fixture),
                playback_setting_preserved=True, legacy_timing_setting_preserved=True,
                saved_review_preserved=True, saved_review_id=f"{REVIEW_ID:032x}",
                saved_review_bytes=len(fixture[REVIEW_FILE]), saved_review_sha256=REVIEW_SHA256,
                update_mode_preserved=True, update_mode="Off",
                update_mode_bytes=len(UPDATES_OFF), update_mode_sha256=digest(UPDATES_OFF),
                native_pngs=8,
                tests=sum(len(names) - len(HELPER_IGNORED.get(name, ()))
                          for name, names in HELPER_TESTS.items()), neon=appearance,
                local_wizard=True, retained_launcher=True, explicit_confirmation=True,
                owned_wizard_crash_recovered=True, rollback_preserves_high_water=True,
                passive_owner_traces=len(passive_owners), owner_commands=0,
                owner_client_attached_claimed=False, full_owner_handoff=False,
                ordinary_channel_configured=False, publisher_trust=False, release_accepted=False)


def self_test():
    font_sources = {
        name: "Release3180/Overlay/files/Tower Unite Instrument Autoplayer/GUI/Assets/Fonts3180/"
        + name.removeprefix("fonts/") for name in common.FONT_PAYLOAD_ORDER
    }
    exact(set(font_sources), set(contract.FONT_ASSETS), "all seven include_bytes source assets")
    exact(len(SOURCE_FILES), len(set(SOURCE_FILES)), "unique transitive setup sources")
    for name, path in font_sources.items():
        require(path in common.SOURCE_FILES and path in SOURCE_FILES,
                "missing compiled font source binding: " + name)
        raw = (ROOT / path).read_bytes()
        exact((len(raw), digest(raw)),
              (contract.FONT_ASSETS[name]["bytes"], contract.FONT_ASSETS[name]["sha256"]),
              "compiled font source bytes " + name)
    fixture = fixture_files()
    exact(len(fixture), 9, "nine-file synthetic profile")
    require(REVIEW_FIXTURE in SOURCE_FILES, "saved review fixture source binding missing")
    exact(fixture[common.PROFILE + "/legacy-timing-settings.v1"], b"PNTIME1\0\x01",
          "explicit legacy-tempo setting fixture")
    review_controls = profile_self_test()
    owner_controls = passive_owner_self_test()
    pins = {s: dict(sequence=i, commit=s.lower()*40, portable_sha256=s.lower()*64,
                    run_id=i, run_attempt=1) for i, s in enumerate("AB", 1)}
    packages = {s: SimpleNamespace(raw=b"fixture-only", inventory_sha256="f"*64) for s in "AB"}
    files = {"profile.identity": b"PNPROFILE1 " + b"f"*64 + b"\n"}
    for i, slot in enumerate("AB", 1):
        for index, event in enumerate(("Started", "Ready")):
            package = pins[slot]["portable_sha256"]
            files[f"{package}.{index}.trial"] = f"PNTRIAL1 {package} {index} {i} {i:032x} {event}\n".encode()
    for i, (action, slot) in enumerate((("Initialize", "A"), ("Offer", "B"), ("Activate", "B"), ("Rollback", "B"))):
        files[f"deployment-{i:08}.record"] = (f"PNDEPLOY1 {i} {action} " + " ".join(release_fields(slot, pins, packages)) + "\n").encode()
    files["deployment.enabled"] = files["deployment-00000000.record"]
    exact((replay(files, pins, packages)["active"], replay(files, pins, packages)["floor"]), ("A", 2), "valid bounded rollback fixture")
    controls = []
    for name, before, after in (("deployment-00000002.record", b"Activate", b"ResetFloor"),
                                (pins["B"]["portable_sha256"] + ".1.trial", b"Ready", b"EarlyExit"),
                                (pins["B"]["portable_sha256"] + ".1.trial", b" 2 000000", b" 99 000000")):
        bad = dict(files); bad[name] = bad[name].replace(before, after)
        controls.append(lambda bad=bad: replay(bad, pins, packages))
    bad = dict(files); del bad["deployment-00000001.record"]
    controls.append(lambda: replay(bad, pins, packages))
    for field in ("ordinary_channel_configured", "publisher_signature_verified", "production_installer"):
        changed = dict(CLAIMS, **{field: True})
        controls.append(lambda changed=changed: flags(changed))
    controls.append(lambda: compiler(b"rustc 1.88.1\nhost: x86_64-pc-windows-msvc\n"))
    controls.append(lambda: compiler(b"rustc 1.88.0\nhost: x86_64-unknown-linux-gnu\n"))
    interrupted = dict(label="interrupted-A", manager_pid=1, helper_pid=2, pid=3,
                       manager_exit_code=1, helper_exit_code=0, child_exit_code=0)
    lifecycle = dict(label="interrupted-A", wait_timeout_ms=5000,
        before=[dict(role=role, pid=i, exit_code=None) for i, role in enumerate(("manager", "helper", "child"), 1)],
        after=[dict(role=role, pid=i, exit_code=1 if role == "manager" else 0)
               for i, role in enumerate(("manager", "helper", "child"), 1)])
    terminated(interrupted, lifecycle)
    for field, invalid in (("manager_exit_code", True), ("helper_exit_code", None), ("child_exit_code", "0"),
                           ("manager_exit_code", 0)):
        changed = dict(interrupted, **{field: invalid})
        controls.append(lambda changed=changed: terminated(changed, lifecycle))
    for phase, field, invalid in (("before", "exit_code", 0), ("after", "pid", 99), ("after", "exit_code", False)):
        changed = copy.deepcopy(lifecycle); changed[phase][-1][field] = invalid
        controls.append(lambda changed=changed: terminated(interrupted, changed))

    def log(name):
        names, ignored = HELPER_TESTS[name], HELPER_IGNORED.get(name, ())
        rows = [f"running {len(names)} tests"]
        for case in reversed(names):
            status = "ignored" if case in ignored else "ok"
            output = HELPER_OUTPUT.get(case)
            rows.append(f"test {case} ... " + (output + "\n" + status if output else status))
        filtered = 0 if name == "current" else SETUP_TEST_COUNT - len(names)
        rows.append(f"test result: ok. {len(names)-len(ignored)} passed; 0 failed; "
                    f"{len(ignored)} ignored; 0 measured; {filtered} filtered out; finished in 0.01s")
        return ("\n".join(rows) + "\n").replace("\n", "\r\n")

    logs = {name: log(name) for name in HELPER_TESTS}
    for name, raw in logs.items():
        helper_test_log(name, raw)
    archive, current, ui = logs["archive"], logs["current"], logs["ui"]
    first, second = HELPER_TESTS["archive"][:2]
    for name, changed in (
        ("archive", archive.replace(f"{len(HELPER_TESTS['archive'])} passed", "3 passed")),
        ("archive", archive.replace("0 failed", "1 failed")),
        ("archive", archive.replace("0 ignored", "1 ignored")),
        ("archive", archive.replace(f"{SETUP_TEST_COUNT-len(HELPER_TESTS['archive'])} filtered out", "40 filtered out")),
        ("archive", archive.replace(f"running {len(HELPER_TESTS['archive'])} tests", "running 8 tests")),
        ("archive", archive.replace(first, "setup::zip::tests::different_test")),
        ("archive", archive.replace(second, first)),
        ("archive", archive.replace(f"test {first} ... ok\r\n", "")),
        ("archive", archive.replace(f"test {first} ... ok", f"test {first} ... ignored")),
        ("archive", archive + archive),
        ("current", current.replace(f"{len(HELPER_TESTS['current'])-1} passed", "19 passed")),
        ("current", current.replace("selector::tests::child ... ignored", "selector::tests::child ... ok")),
        ("ui", ui.replace("clipped-labels=0", "clipped-labels=1")),
    ):
        controls.append(lambda name=name, changed=changed: helper_test_log(name, changed))
    for index, run in enumerate(controls):
        try: run()
        except (ValueError, UnicodeError): pass
        else: raise AssertionError("false setup claim accepted: " + str(index))
    return dict(passed=True, negative_controls=len(controls) + len(review_controls) + owner_controls,
                passive_owner_negative_controls=owner_controls,
                synthetic_profile_files=9,
                saved_review_negative_controls=[case for case in review_controls if "updates-mode" not in case],
                update_mode_negative_controls=[case for case in review_controls if "updates-mode" in case],
                scope="bounded-reader-only-no-native-claim")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--signature-inputs", action="store_true")
    for name in ("pins", "a-zip", "b-zip", "output", "proof"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--commit")
    args = parser.parse_args()
    if args.self_test:
        result = self_test()
    elif args.signature_inputs:
        require(args.pins and args.a_zip and args.b_zip and args.output, "signature input paths missing")
        pins, packages = inputs(args.pins, {"A": args.a_zip, "B": args.b_zip})
        value = signature_inputs(pins, packages, args.commit)
        with args.output.open("xb") as stream:
            stream.write((json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode())
        return
    else:
        require(args.proof is not None, "readback proof missing")
        result = verify(args.proof, args.commit)
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
