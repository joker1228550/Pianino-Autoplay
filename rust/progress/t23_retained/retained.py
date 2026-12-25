"""Bind retained M0 Portables to the unchanged internal Full/Update trial.

Only data preparation and detached readback live here. Native launch, signing,
recovery, profile preservation and all acceptance assertions remain in the
existing rust_candidate and Current helper sources. No publisher is involved.
"""
import argparse
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / ".github/scripts"))
sys.path.insert(0, str(ROOT / "Release3187Package"))
import portable_lessons_retained as retained_input
import rust_candidate as builder
import rust_candidate_receipt as proof

REPOSITORY = "joker1228550/Pianino-Autoplay"
PIN_FILE = "rust/progress/t23_retained/input.json"
CI_FILES = retained_input.CI_FILES
# The unchanged candidate reader binds all runtime imports and native helper
# modules for these cfgs. Keep its closure, including fonts and fixture bytes.
LEGACY_FILES = (*proof.SOURCE_FILES, proof.EXPLICIT_WORKFLOW)
IMPORT_DIRS = (".github/scripts", "Release3187Package", "rust/baseline/tools",
               "rust/progress/t23_retained")
# The existing metadata test imports the Portable reader and its receipt
# modules. Bind a deterministic superset of every Python import in the three
# old helper directories, rather than silently omitting those test dependencies.
CONTROL_FILES = tuple(sorted({p.relative_to(ROOT).as_posix()
    for directory in IMPORT_DIRS[:3] for p in (ROOT / directory).rglob("*.py")
    if p.relative_to(ROOT).as_posix() not in {*LEGACY_FILES, *CI_FILES}}))
# Original helper status manifest independently admitted by 51253f24.
# The ignored process entry point is counted as ignored, never as a passing test.
CHILD = "selector::tests::child"
PARENT = "selector::tests::interrupted_pointer_and_rollback_recover_from_the_ledger"
HELPER_TESTS = {
    "deployment::tests::existing_pair_selection_requires_a_separate_explicit_transition": "ok",
    "deployment::tests::identities_and_fallback_are_exact_and_unacknowledged_candidates_never_activate": "ok",
    "deployment::tests::interrupted_initial_intent_resumes_only_the_same_reauthenticated_release": "ok",
    "deployment::tests::lost_post_receipt_selection_is_recovered_without_relaunching_the_trial": "ok",
    "deployment::tests::malformed_or_partial_state_never_reopens_the_legacy_update_path": "ok",
    "deployment::tests::two_confirmed_failures_consume_identity_without_changing_the_working_version": "ok",
    "deployment::tests::two_successive_upgrades_and_rollback_preserve_the_sequence_floor": "ok",
    "journal::tests::intent_cannot_reference_an_arbitrary_job_or_noncanonical_nonce": "ok",
    "journal::tests::lease_is_exclusive_and_a_journal_cannot_silently_switch_profiles": "ok",
    "liveness::this_process_is_alive_and_zero_is_not_an_attempt": "ok",
    "process::tests::native_x64_abi_and_bounded_unicode_arguments": "ok",
    "selector::tests::child": "ignored",
    "selector::tests::interrupted_pointer_and_rollback_recover_from_the_ledger": "ok",
    "selector::tests::second_upgrade_keeps_the_last_acknowledged_binary": "ok",
    "signed::manifest::tests::current_build_and_browser_payloads_have_separate_bounded_contract": "ok",
    "signed::manifest::tests::exact_sets_select_a_schema_and_historical_six_needs_explicit_reading": "ok",
    "signed::manifest::tests::fonts_require_exact_metadata_and_cannot_masquerade_as_legacy": "ok",
    "signed::manifest::tests::independent_font_pins_include_licenses_and_provenance": "ok",
    "signed::manifest::tests::schema_purpose_key_sequence_and_exact_bytes_are_not_interchangeable": "ok",
    "trial::abandoned_staging_bytes_do_not_turn_into_a_receipt_or_consume_an_attempt": "ok",
    "trial::only_a_matched_handshake_can_commit": "ok",
    "trial::uncertain_process_status_does_not_modify_the_journal": "ok",
    "trial_receipt::trial_reply_is_bound_to_one_build_process_and_nonce": "ok",
    "update_owner::channel::tests::absence_and_legacy_policies_are_read_only_revision_zero": "ok",
    "update_owner::channel::tests::cancelled_or_foreign_delayed_responses_cannot_publish_an_offer": "ok",
    "update_owner::channel::tests::channel_frames_roundtrip_and_are_never_valid_old_owner_frames": "ok",
    "update_owner::channel::tests::channel_identity_counters_and_offer_bounds_are_canonical": "ok",
    "update_owner::channel::tests::channel_return_uses_the_unchanged_old_codec_in_a_distinct_envelope": "ok",
    "update_owner::channel::tests::dormant_return_client_requires_real_status_and_retains_replay_counters": "ok",
    "update_owner::channel::tests::explicit_saves_advance_epoch_even_when_a_previous_mode_returns": "ok",
    "update_owner::channel::tests::failed_fetch_retires_available_and_requires_new_observation": "ok",
    "update_owner::channel::tests::notification_and_manual_checks_never_become_automatic_install_consent": "ok",
    "update_owner::channel::tests::progress_is_bound_to_one_download_and_return_ready_is_not_close_consent": "ok",
    "update_owner::channel::tests::retired_prepare_return_only_creates_a_dormant_status_consumer": "ok",
    "update_owner::channel::tests::saved_policy_change_retires_download_even_if_automatic_is_selected_again": "ok",
    "update_owner::channel::tests::scheduler_waits_for_owner_ack_and_off_never_sends_automatic_work": "ok",
    "update_owner::channel::tests::unknown_noncanonical_and_exhausted_policy_bytes_are_refused": "ok",
    "update_owner::tests::all_message_variants_round_trip_and_no_frame_accepts_a_prefix_or_suffix": "ok",
    "update_owner::tests::busy_missing_and_wrong_offers_never_grant_consent": "ok",
    "update_owner::tests::cancellation_revokes_a_ticket_and_ordinary_exit_cannot_apply_a_saved_offer": "ok",
    "update_owner::tests::cancelled_close_guard_cannot_commit_on_a_later_ordinary_close": "ok",
    "update_owner::tests::client_requires_exact_initial_status_and_rejects_stale_status_without_changes": "ok",
    "update_owner::tests::client_requires_same_page_idle_app_and_every_graceful_finalization_condition": "ok",
    "update_owner::tests::commit_is_consent_only_and_every_native_completion_boundary_is_required": "ok",
    "update_owner::tests::delayed_grant_for_a_closed_page_can_only_be_cancelled": "ok",
    "update_owner::tests::early_disconnect_revokes_consent_but_post_commit_eof_is_not_process_exit": "ok",
    "update_owner::tests::fixed_wire_golden_keeps_both_full_width_nonces_current_and_target_separate": "ok",
    "update_owner::tests::foreign_stale_and_replayed_owner_requests_never_mutate_the_session": "ok",
    "update_owner::tests::foreign_stale_and_wrong_ticket_replies_cannot_change_client_state": "ok",
    "update_owner::tests::request_sequence_never_wraps_and_terminal_states_cannot_be_reused": "ok",
    "update_owner::tests::show_stays_pending_until_the_actual_owned_window_is_observed": "ok",
    "update_owner::tests::tickets_and_close_permits_never_cross_launch_boundaries": "ok",
    "update_owner::tests::unavailable_status_and_show_failure_never_attach_a_ready_owner": "ok",
    "update_owner::tests::unknown_versions_tags_reserved_bytes_and_unused_payload_are_rejected": "ok",
    "update_owner::tests::zero_identifiers_nonces_duplicate_pids_and_invalid_offers_are_rejected": "ok",
    "update_owner_transport::tests::software_owner_bad_bootstrap_does_not_claim_or_close_an_unrelated_handle": "ok",
    "update_owner_transport::tests::software_owner_cancels_and_joins_a_stalled_pipe_writer": "ok",
    "update_owner_transport::tests::software_owner_optional_channel_declaration_is_exact_and_absent_for_old_peers": "ok",
    "update_owner_transport::tests::software_owner_partial_final_frame_remains_an_error_after_write_side_closes": "ok",
    "update_owner_transport::tests::software_owner_pipe_roundtrip_keeps_exact_frames_and_joins": "ok"
}
need, exact, digest = proof.require, proof.exact, proof.digest


def read_json(path, maximum=2 << 20):
    row = retained_input.record(path)
    need(0 < row["bytes"] <= maximum, "JSON size bound")
    return proof.parse_json(path.read_bytes())


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    retained_input.write(path, value)


def pins(value):
    need(type(value) is dict and value.get("binding_state") == "bound",
         "Retained inputs are UNBOUND; bind both actual M0 artifacts and reviewed package bytes before artifact access")
    need(set(value) == {"schema", "binding_state", "scope", "repository", "proof_base", "slots", "packages"},
         "Unexpected retained pin fields")
    exact({k: value[k] for k in ("schema", "scope", "repository")},
          dict(schema="pianino.t23-retained.inputs.v2", scope="internal-test-only",
               repository=REPOSITORY), "retained pin identity")
    need(type(value["slots"]) is dict and set(value["slots"]) == {"A", "B"}, "Expected A and B")
    for pin in value["slots"].values():
        need(type(pin) is dict and set(pin) == {"source_commit", "source_tree", "sequence", "producer", "portable"},
             "Unexpected retained slot fields")
        retained_input.pins(dict(schema="pianino.retained-lessons.inputs.v2", binding_state="bound",
            repository=REPOSITORY, **{k: pin[k] for k in ("source_commit", "source_tree", "producer", "portable")}))
        need(type(pin["sequence"]) is int and 0 < pin["sequence"] < 1 << 63, "Invalid internal sequence")
    a, b = value["slots"]["A"], value["slots"]["B"]
    retained_input.identity(value["proof_base"], 40)
    need(value["proof_base"] == b["source_commit"], "Proof base differs from the exact current product")
    need(a["sequence"] + 1 == b["sequence"], "Internal sequences are not consecutive")
    need(a["source_commit"] != b["source_commit"] and a["producer"]["run_id"] != b["producer"]["run_id"],
         "Repeated application source or producer")
    need(a["portable"]["sha256"] != b["portable"]["sha256"], "Repeated Portable input")
    need(a["portable"]["exe_sha256"] != b["portable"]["exe_sha256"], "Repeated application executable")
    package_pins = value["packages"]
    need(type(package_pins) is dict
         and set(package_pins) == {*proof.PACKAGE_NAMES.values(), "rust-candidate-receipt.json"},
         "Missing exact locally reviewed package pins")
    for row in package_pins.values():
        need(type(row) is dict and set(row) == {"bytes", "sha256"}
             and type(row["bytes"]) is int and 0 < row["bytes"] <= 256 << 20, "Invalid package byte pin")
        retained_input.identity(row["sha256"], 64)
    return value


def application_pins(pin, commit):
    document = dict(schema=proof.EXPLICIT_PINS_SCHEMA, scope="internal-test-only", proof_commit=commit,
                    slots={slot: dict(commit=p["source_commit"], portable_sha256=p["portable"]["sha256"],
                                      run_id=p["producer"]["run_id"], sequence=p["sequence"])
                           for slot, p in pin["slots"].items()})
    proof.validate_application_pins(json.dumps(document).encode(), commit)
    return document


def producer(value, pin, commit, slot):
    p = pin["producer"]
    need(type(value) is dict and set(value) == {"schema", "repository", "proof_commit", "slot", "run", "jobs", "artifact"},
         "Unexpected producer API envelope")
    exact({k: value[k] for k in ("schema", "repository", "proof_commit", "slot")},
          dict(schema="pianino.t23-retained.producer.v1", repository=REPOSITORY, proof_commit=commit, slot=slot),
          "producer envelope identity")
    exact(value["run"], dict(id=p["run_id"], run_attempt=p["run_attempt"], head_sha=pin["source_commit"],
          tree_id=pin["source_tree"], path=p["workflow_path"], status="completed", conclusion="success",
          repository=REPOSITORY, head_repository=REPOSITORY), "producer run")
    jobs = value["jobs"]
    need(type(jobs) is list and 0 < len(jobs) <= 100, "Unbounded or absent producer jobs")
    ids = set()
    for job in jobs:
        need(type(job) is dict and set(job) == {"id", "name", "status", "conclusion"}, "Malformed producer job")
        need(type(job["id"]) is int and 0 < job["id"] < 1 << 53 and job["id"] not in ids,
             "Invalid or duplicate producer job id")
        ids.add(job["id"])
        need(type(job["name"]) is str and 0 < len(job["name"]) <= 200, "Invalid producer job name")
        need(job["status"] == "completed" and job["conclusion"] in ("success", "skipped"),
             "Incomplete or failed producer job")
    exact([job for job in jobs if job["name"] == "verify"],
          [dict(id=p["native_job_id"], name="verify", status="completed", conclusion="success")],
          "actual native M0 job")
    exact(value["artifact"], dict(id=p["artifact_id"], name=p["artifact_name"], size_in_bytes=p["artifact_bytes"],
          digest="sha256:" + p["artifact_sha256"], expired=False,
          workflow_run=dict(id=p["run_id"], head_sha=pin["source_commit"])), "producer artifact")
    return value


def source_binding(root, commit, pin):
    proof.identity(commit, 40)
    git = lambda *args: retained_input.git(root, *args)
    need(git("rev-parse", "HEAD").decode().strip() == commit, "Proof HEAD differs")
    retained_input.clean_inputs(root)
    product = pin["slots"]["B"]["source_commit"]
    git("merge-base", "--is-ancestor", product, commit)
    changed = set(git("diff", "--name-only", product, commit).decode().splitlines())
    need(changed == set(CI_FILES), "Proof changes more or fewer than its nine CI files")
    for slot, selected in pin["slots"].items():
        need(git("rev-parse", selected["source_commit"] + "^{tree}").decode().strip() == selected["source_tree"],
             "Wrong retained source tree " + slot)
    lesson_pin = retained_input.pins(read_json(root / retained_input.PIN_FILE, 8192))
    exact({k: lesson_pin[k] for k in ("source_commit", "source_tree", "producer", "portable")},
          {k: pin["slots"]["B"][k] for k in ("source_commit", "source_tree", "producer", "portable")},
          "same current Portable in both retained consumers")
    legacy = retained_input.source_files(root, product, LEGACY_FILES)
    exact(retained_input.source_files(root, commit, LEGACY_FILES), legacy, "unchanged native helper/import closure")
    controls = retained_input.source_files(root, product, CONTROL_FILES)
    exact(retained_input.source_files(root, commit, CONTROL_FILES), controls, "unchanged package controls/input reader")
    return dict(product_source_commit=product, proof_base=product, proof_commit=commit,
                proof_tree=git("rev-parse", "HEAD^{tree}").decode().strip(), clean_inputs=True,
                import_directories=list(IMPORT_DIRS), legacy_sources=legacy, control_sources=controls,
                ci_sources=retained_input.source_files(root, commit, CI_FILES))


def inspect_portable(raw, pin):
    portable = builder.inspect_portable(raw, pin["portable"]["sha256"], pin["source_commit"],
                                       schema=builder.CURRENT_SCHEMA)
    need(len(portable.files) == 15 and len(raw) == pin["portable"]["bytes"]
         and portable.inventory_sha256 == pin["portable"]["inventory_sha256"]
         and digest(portable.files["Pianino_Studio.exe"]) == pin["portable"]["exe_sha256"],
         "Retained Portable payload or executable differs")
    return portable


def package_manifest(directory):
    names = {*proof.PACKAGE_NAMES.values(), "rust-candidate-receipt.json"}
    need({p.name for p in directory.iterdir()} == names, "Incomplete or extra package output")
    return {name: retained_input.record(directory / name) for name in sorted(names)}


def prepare(work, commit):
    pin = pins(read_json(ROOT / PIN_FILE, 8192))
    source = source_binding(ROOT, commit, pin)
    output = work / "binding"
    need(not output.exists() and not (work / "portables").exists() and not (work / "packages").exists(),
         "Retained preparation output already exists")
    producers, portables = {}, {}
    for slot, selected in pin["slots"].items():
        producers[slot] = producer(read_json(work / ("producer-" + slot + ".json")), selected, commit, slot)
        portables[slot] = inspect_portable(retained_input.portable_bytes(work / ("source-" + slot + ".zip"), selected), selected)
    # Both immutable inputs are checked before creating any package output.
    output.mkdir()
    (work / "portables").mkdir()
    for slot, portable in portables.items():
        (work / "portables" / (slot + ".zip")).write_bytes(portable.raw)
        write_json(output / ("producer-" + slot + ".json"), producers[slot])
    explicit = application_pins(pin, commit)
    write_json(output / "application-pins.json", explicit)
    a, b = pin["slots"]["A"], pin["slots"]["B"]
    builder.build(work / "portables/A.zip", a["portable"]["sha256"], a["source_commit"],
                  work / "portables/B.zip", b["portable"]["sha256"], b["source_commit"],
                  a["sequence"], b["sequence"], work / "packages")
    exact(package_manifest(work / "packages"), pin["packages"], "locally reviewed deterministic package bytes")
    rows = [*source["legacy_sources"], *source["control_sources"], *source["ci_sources"]]
    need(len({row["path"] for row in rows}) == len(rows), "Duplicate source closure path")
    for row in rows:
        target = output / "source" / row["path"]
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes((ROOT / row["path"]).read_bytes())
    binding = dict(schema="pianino.t23-retained.binding.v1", scope="internal-test-only",
                   proof_commit=commit, pins=pin, source=source, packages=package_manifest(work / "packages"),
                   original_artifact_sha_and_crc_verified=True, portable_count=2, payload_files_per_portable=15,
                   application_rebuilt=False, native_execution_here=False, production_acceptance=False)
    write_json(output / "binding.json", binding)
    verify_binding(work, commit, source)
    return binding


def verify_binding(work, commit, source=None):
    pin = pins(read_json(ROOT / PIN_FILE, 8192))
    source = source_binding(ROOT, commit, pin) if source is None else source
    output = work / "binding"
    binding = read_json(output / "binding.json")
    exact(package_manifest(work / "packages"), pin["packages"], "independently pinned package bytes")
    wanted = dict(schema="pianino.t23-retained.binding.v1", scope="internal-test-only", proof_commit=commit,
                  pins=pin, source=source, packages=package_manifest(work / "packages"),
                  original_artifact_sha_and_crc_verified=True, portable_count=2, payload_files_per_portable=15,
                  application_rebuilt=False, native_execution_here=False, production_acceptance=False)
    exact(binding, wanted, "independent retained binding")
    exact(read_json(output / "application-pins.json", 8192), application_pins(pin, commit), "independent explicit pins")
    for slot, selected in pin["slots"].items():
        producer(read_json(output / ("producer-" + slot + ".json")), selected, commit, slot)
    rows = [*source["legacy_sources"], *source["control_sources"], *source["ci_sources"]]
    for row in rows:
        path = output / "source" / row["path"]
        exact(retained_input.record(path), {key: row[key] for key in ("bytes", "sha256")}, "retained source bytes")
        need(path.read_bytes() == (ROOT / row["path"]).read_bytes(), "Retained source differs from checked-out HEAD")
    # Use the original explicit-pin admission contract. No monkey-patched pins,
    # expected counts, signatures, source list or native receipt assertions.
    proof.configure_application_pins(output / "application-pins.json", commit)
    packages = proof.package_inputs({role: work / "packages" / name for role, name in proof.PACKAGE_NAMES.items()})
    for slot, role in (("A", "previous_full"), ("B", "full")):
        inspect_portable(packages[role].portable.raw, pin["slots"][slot])
    return binding


def native_test_summary(raw):
    text = raw.decode("utf-8-sig")
    summaries = re.findall(r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;", text, re.M)
    exact(summaries, [("59", "0", "1", "0", "0")], "exact native helper coverage")
    rows = re.findall(r"^test (\S+) \.\.\. (ok|ignored|FAILED)\r?$", text, re.M)
    status_lines = [line for line in text.splitlines() if line.startswith("test ") and not line.startswith("test result:")]
    need(len(rows) == len(dict(rows)) == len(status_lines) == 60, "Missing or duplicate native helper test row")
    exact(dict(rows), HELPER_TESTS, "exact native helper names/statuses")
    need(dict(rows).get(PARENT) == "ok" and dict(rows).get(CHILD) == "ignored", "Native child/parent scope differs")
    return dict(passed=59, failed=0, ignored=1, ignored_tests=[CHILD], required_parent_passed=True,
                child_ignored_counted_as_pass=False, separate_child_stdout_retained=False)


def verify(work, commit):
    binding = verify_binding(work, commit)
    paths = {role: work / "packages" / name for role, name in proof.PACKAGE_NAMES.items()}
    summary = proof.verify(work / "proof/rust-candidate-check.json", paths, commit)
    exact(summary, read_json(work / "proof/rust-candidate-summary.json"), "unchanged native reader result")
    expected = dict(native_trials=13, observations=21, raw_states=37, job_crash_boundaries=3,
                    native_frames=3, clean_exits=10, profile_inventories=9, protected_profile_files=5)
    exact({k: summary[k] for k in expected}, expected, "required actual native coverage")
    helper_tests = native_test_summary((work / "helpers/native-tests.log").read_bytes())
    return dict(schema="pianino.t23-retained.delivery.v1", scope="internal-test-only", passed=True,
                proof_commit=commit, source=binding["source"], application_pins=application_pins(binding["pins"], commit),
                summary=summary, helper_tests=helper_tests, packages_before_after_unchanged=True,
                source_before_after_unchanged=True, detached_readback=True, application_rebuilt=False,
                publisher_key_used=False, private_key_exported=False, publisher_release_accepted=False,
                physical_input=False, physical_audio=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "prepare", "verify"))
    parser.add_argument("--proof-commit", required=True)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.mode == "preflight":
        pin = pins(read_json(ROOT / PIN_FILE, 8192))
        result = source_binding(ROOT, args.proof_commit, pin)
    else:
        need(args.work is not None, "Retained work directory required")
        result = prepare(args.work, args.proof_commit) if args.mode == "prepare" else verify(args.work, args.proof_commit)
    if args.output is not None:
        write_json(args.output, result)
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
