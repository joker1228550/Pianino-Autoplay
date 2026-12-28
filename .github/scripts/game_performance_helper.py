#!/usr/bin/env python3
"""Exercise fixed/adaptive Game Assist and retain exact returned observations.

The native receiver belongs to the fixture. Current G9F4 is a result observation,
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
from attempt_review_receipt import SELF_FIXTURE, decode_detail, decode_plan, encode_test_detail

PREFIX = "acapella::input::game_supervisor::performance::"
NATIVE = PREFIX + "native_tests::native_performance_helper_preserves_results_and_cleans_up_independently"
LAUNCHER = PREFIX + "native_tests::native_launcher_fixture"
TIMER = PREFIX + "worker::poll_wait::tests::native_poll_wait_keeps_control_priority_and_owned_handles"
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
    "adaptive_guidance_uses_child_decisions_and_hides_unfrozen_future",
    "adaptive_progress_rejects_foreign_cues_unbounded_horizons_and_old_versions",
    "adaptive_terminal_requires_the_retained_exact_plan_contract",
    "retired_performance_flags_include_all_previous_wire_versions",
)}
ADAPTIVE_CASES = ("adaptive", "adaptive-partial")
CASES = ("normal", "partial", "cancel", "focus-loss", "source-change", "watchdog", "pre-arm", "stale-arm", *ADAPTIVE_CASES)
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


def historical_v3_final(raw):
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
    return dict(protocol="G9F3", evidence_scope="historical-only", generation=generation, document=document, binding=source_binding, sequence=sequence,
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


MAX_REVIEW = 8 * 1024 * 1024
MAX_SOURCE_FRAMES = 44_100 * 4 * 3600
MAX_PREROLL = 2_890_094
MAX_ADMITTED_AHEAD = 187_430  # 4.25 seconds plus the admitted five-frame integer-rounding envelope.
CUES = (None, "BeforeMidi", "Current", "Upcoming", "Rest", "Completed")


def current_body(raw, kind, size=None):
    require(isinstance(raw, (bytes, bytearray)) and 16 <= len(raw) <= 2064 + MAX_REVIEW
            and raw[:4] == b"G9F4" and int.from_bytes(raw[4:8], "little") == len(raw) - 16
            and raw[8] == kind and raw[9:16] == bytes(7), "invalid bounded current G9F4 frame")
    body = raw[16:]
    require(size is None or len(body) == size, "wrong current G9F4 body size")
    return body


def raw_binding(raw):
    """Read the exact Prepared frame retained before ARM, not a JSON summary."""
    body = current_body(raw, 1, 492)
    generation, window, pid, thread = struct.unpack_from("<QQII", body)
    require(min(generation, window, pid, thread) > 0, "empty prepared target identity")
    layout = [(body[at], body[at + 1]) for at in range(24, 280, 2)]
    keys = [pair for pair in layout if pair != (0, 0)]
    require(keys and len(set(keys)) == len(keys)
            and all(code in SCANS - {42, 54} and shift in (0, 1) for code, shift in keys),
            "invalid exact prepared piano mapping")
    digests = [body[at:at + 32].hex() for at in range(280, 440, 32)]
    require(all(value != "00" * 32 for value in digests), "empty prepared source/context/plan")
    document = struct.unpack_from("<Q", body, 440)[0]
    level, speed, adaptive, reserved = body[448:452]
    original, human, accompaniment, expected, program = struct.unpack_from("<5I", body, 452)
    duration = struct.unpack_from("<Q", body, 472)[0]
    phrases, maximum_expected, maximum_program = struct.unpack_from("<3I", body, 480)
    require(document > 0 and level <= 4 and speed in (50, 70, 85, 100)
            and adaptive in (0, 1) and reserved == 0
            and 2 <= original <= 250_000 and human > 0 and accompaniment > 0
            and human + accompaniment == original and 0 < expected <= human
            and 2 <= program <= maximum_program <= 1_000_000
            and expected <= maximum_expected <= original and 0 < phrases <= original
            and 0 < duration <= MAX_SOURCE_FRAMES, "invalid bounded prepared musical contract")
    require(adaptive or (phrases == 1 and maximum_expected == expected and maximum_program == program),
            "fixed source claims adaptive bounds")
    return dict(protocol="G9F4", generation=generation, target_window=window, target_pid=pid,
                target_thread=thread, layout=layout,
                allowed_mask=sum(1 << code for code in set(code for code, _ in keys) | {42, 54}),
                binding=digests[0], context=dict(zip(("source", "project", "input"), digests[1:4])),
                initial_plan_sha256=digests[4], document=document, level=level, speed=speed,
                adaptive=bool(adaptive), original_notes=original, human_notes=human,
                accompaniment_notes=accompaniment, expected_attacks=expected, program_edges=program,
                source_duration_frames=duration, phrase_count=phrases,
                maximum_expected_attacks=maximum_expected, maximum_program_edges=maximum_program)


def progress_body(body, binding=None):
    require(len(body) == 156, "truncated current progress observation")
    generation, document = struct.unpack_from("<QQ", body)
    source_binding = body[16:48].hex()
    sequence, frame, points, combo, best_combo = struct.unpack_from("<QqqQQ", body, 48)
    frame = None if frame == -(1 << 63) else frame
    results = list(struct.unpack_from("<5I", body, 88))
    perfect, great, good, miss, wrong = results
    expected, horizon = struct.unpack_from("<IQ", body, 108)
    kind, reserved = body[120], body[121:124]
    ordinal, total, pitches, onset, end = struct.unpack_from("<IIQQQ", body, 124)
    require(generation > 0 and document > 0 and sequence > 0 and source_binding != "00" * 32,
            "missing exact current observation identity")
    duration = binding["source_duration_frames"] if binding else MAX_SOURCE_FRAMES
    maximum_expected = binding["maximum_expected_attacks"] if binding else 250_000
    require(frame is None or -MAX_PREROLL <= frame <= duration + 44_100,
            "unbounded child musical position")
    hits = perfect + great + good
    weight = 100 * perfect + 75 * great + 50 * good
    require(0 < expected <= maximum_expected and hits + miss <= expected
            and 0 <= weight <= points <= 4 * weight and combo <= best_combo <= hits,
            "impossible child score or actual Human total")
    require(frame is not None or (points == combo == best_combo == hits == miss == wrong == 0),
            "unstarted child observation already scored")
    require(0 <= kind <= 5 and reserved == bytes(3) and horizon <= duration,
            "invalid child cue kind, reserved bytes or admitted horizon")
    if binding:
        require((generation, document, source_binding) ==
                (binding["generation"], binding["document"], binding["binding"]),
                "observation source differs from Prepared")
        require(binding["adaptive"] or expected == binding["expected_attacks"],
                "fixed expected attacks changed")
        require(not binding["adaptive"] or horizon <= max(frame or 0, 0) + MAX_ADMITTED_AHEAD,
                "adaptive guide admitted beyond the child lookahead")
    if kind == 0:
        require(ordinal == total == pitches == onset == end == 0, "absent cue retains fields")
    else:
        require(frame is not None and horizon > 0 and 0 < total <= expected
                and ordinal <= total and pitches >> 61 == 0, "invalid child cue envelope")
        if kind <= 3:
            require(ordinal < total and pitches > 0 and onset < end <= duration and onset < horizon,
                    "cue is outside the admitted Human part")
            require((kind == 1 and frame < 0 and ordinal == 0)
                    or (kind == 2 and 0 <= onset <= frame < end)
                    or (kind == 3 and 0 <= frame < onset), "child cue clock disagrees")
        else:
            require(frame >= 0 and pitches == onset == end == 0, "silent cue contains notes")
            if binding:
                require((kind == 5 and frame >= duration and ordinal == total)
                        or (kind == 4 and frame < duration), "rest/completion cue clock disagrees")
            elif kind == 5:
                require(ordinal == total, "completed cue retains remaining onsets")
    return dict(protocol="G9F4", generation=generation, document=document, binding=source_binding,
                sequence=sequence, musical_frame=frame, score=dict(points=points, combo=combo,
                best_combo=best_combo, results=results), score_hits=hits, score_miss=miss,
                score_wrong=wrong, expected_attacks=expected, admitted_horizon=horizon,
                cue_kind=kind, cue_position=CUES[kind], cue_ordinal=ordinal, cue_total=total,
                cue_pitches=pitches, cue_onset=onset, cue_end=end)


def raw_progress(raw, binding):
    return progress_body(current_body(raw, 4, 156), binding)


def raw_final(raw, binding=None):
    """Admit only current G9F4. Historical G9F3 has a separate explicit reader."""
    body = current_body(raw, 5)
    require(len(body) >= 236, "truncated current final")
    progress = progress_body(body[:156], binding)
    epoch = struct.unpack_from("<Q", body, 156)[0]
    flags = body[164:172]
    require(epoch > 0 and 1 <= flags[0] <= 8 and all(value in (0, 1) for value in flags[1:6])
            and flags[6:] == bytes(2), "invalid current final flags/epoch")
    remaining, total, processed, delivered, skipped, restored, lag = struct.unpack_from("<7Q", body, 172)
    maximum = binding["maximum_program_edges"] if binding else 1_000_000
    allowed = binding["allowed_mask"] if binding else ALLOWED_MASK
    require(2 <= total <= maximum and processed <= total and delivered <= total
            and skipped == restored == 0 and remaining & ~allowed == 0,
            "invalid scheduler totals or retained ownership")
    if binding:
        require(binding["adaptive"] or total == binding["program_edges"], "fixed scheduler plan changed")
    at, texts = 228, []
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
    size = int.from_bytes(body[at:at + 4], "little")
    at += 4
    require(size <= MAX_REVIEW and at + size == len(body), "game review size/trailing data")
    review_raw = bytes(body[at:])
    review = decode_detail(review_raw) if size else None
    complete, clean_lease, storage_error = map(bool, flags[1:4])
    require(not (remaining and (clean_lease or storage_error)) and not (clean_lease and storage_error),
            "incoherent cleanup facts")
    require(complete is (flags[0] == 1), "cause invents completion")
    frame = progress["musical_frame"]
    if complete:
        require(remaining == 0 and clean_lease and not storage_error and texts[0] is None
                and processed == delivered == total and flags[5] == 0 and frame is not None
                and frame >= (binding["source_duration_frames"] if binding else 0)
                and progress["score_hits"] + progress["score_miss"] == progress["expected_attacks"],
                "unfinished source/output/score promoted to completion")
    require(not (flags[4] == 1 and remaining == 0 and clean_lease and not storage_error
                 and texts[1] is None and review is None), "captured journal silently dropped")
    if review:
        snapshot, plan = review["snapshot"], review["snapshot"]["plan"]
        reached = -snapshot["reached_before_source"] if snapshot.get("reached_before_source") else snapshot["reached_frame"]
        require(flags[4] == 1 and remaining == 0 and clean_lease and not storage_error and texts[1] is None,
                "game review without confirmed cleanup or complete archive")
        require(plan["mode"] in (4, 5) and snapshot["outcome"] == (1 if complete else 2)
                and reached == frame and snapshot["score"] == progress["score"]
                and sum(target["human"] for target in plan["targets"]) == progress["expected_attacks"],
                "detailed journal disagrees with actual terminal observations")
        if binding:
            require(plan["mode"] == (5 if binding["adaptive"] else 4)
                    and {key: value.hex() for key, value in review["context"].items()} == binding["context"],
                    "review mode/source/context differs from Prepared")
            require(binding["adaptive"] or review["plan_sha256"] == binding["initial_plan_sha256"],
                    "fixed review plan differs from Prepared")
    return dict(progress, epoch=epoch, completed=complete, cause=CAUSES[flags[0]],
                program_clean=remaining == 0, lease_clean=clean_lease, storage_error=storage_error,
                output_possible=remaining, scheduler_total=total, scheduler_processed=processed,
                scheduler_delivered=delivered, scheduler_skipped=skipped, scheduler_restored=restored,
                max_due_lag_frames=lag, deadline_failed=bool(flags[5]), detail_captured=bool(flags[4]),
                failure=texts[0] is not None, failure_text=texts[0], archive_error=texts[1],
                detail_available=review is not None,
                review_sha256=hashlib.sha256(review_raw).hexdigest() if review else None,
                review_context={key: value.hex() for key, value in review["context"].items()} if review else None,
                review_plan_sha256=review["plan_sha256"] if review else None,
                review_mode=review["snapshot"]["plan"]["mode"] if review else None,
                review_id=review["id"] if review else None,
                review_created_ms=review["created_ms"] if review else None,
                review_snapshot_sha256=snapshot_digest(review["snapshot"]) if review else None)


def progress_stream(raw, binding):
    """Every retained record is an actual encoded child Progress frame."""
    require(isinstance(raw, bytes) and 0 < len(raw) <= 4 * 1024 * 1024, "bounded child progress stream missing")
    rows, at = [], 0
    while at < len(raw):
        require(at + 16 <= len(raw), "truncated child progress header")
        size = int.from_bytes(raw[at + 4:at + 8], "little") + 16
        require(size == 172 and at + size <= len(raw), "invalid child progress stream frame")
        row = raw_progress(raw[at:at + size], binding)
        if rows:
            previous = rows[-1]
            require(row["sequence"] > previous["sequence"] and row["musical_frame"] is not None
                    and (previous["musical_frame"] is None or row["musical_frame"] >= previous["musical_frame"])
                    and row["admitted_horizon"] >= previous["admitted_horizon"],
                    "child progress sequence, clock or admitted prefix rewound")
        rows.append(row)
        at += size
    return rows


def payload_contract(raw, binding):
    """Bind retained native fixture preparation to exact source and conditions."""
    require(isinstance(raw, bytes) and 340 <= len(raw) <= 16 * 1024 * 1024
            and raw[:4] == (b"G9P2" if binding["adaptive"] else b"G9P1")
            and int.from_bytes(raw[4:8], "little") == len(raw) - 8
            and hashlib.sha256(raw[:-32]).digest() == raw[-32:]
            and raw[-32:].hex() == binding["binding"], "native payload/source binding differs")
    h = raw[8:308]
    document, offset, timing = struct.unpack_from("<QdQ", h)
    lead, late = struct.unpack_from("<HH", h, 24)
    level, speed, hints, adaptive = h[28:32]
    project_size, skill_size, count = struct.unpack_from("<3I", h, 32)
    require(document == binding["document"] and level == binding["level"] and speed == binding["speed"]
            and adaptive == int(binding["adaptive"]) and hints in (0, 1)
            and offset == 0.0 and timing == 0 and lead == 400 and late == 40 and skill_size == 0
            and count == binding["original_notes"] and 0 < project_size <= 8 * 1024 * 1024
            and 308 + project_size + skill_size + (count + 7) // 8 + 32 == len(raw),
            "native fixture preparation settings changed")
    require([(h[at], h[at + 1]) for at in range(44, 300, 2)] == binding["layout"],
            "payload mapping differs from retained Prepared")
    project = raw[308:308 + project_size]
    require(len(project) >= 92 and project[:12] == b"PNPROJ01MIDI"
            and hashlib.sha256(project[:-32]).digest() == project[-32:], "invalid retained native source project")
    version, name_size, source_size, edits = struct.unpack_from("<4I", project, 12)
    require(version == 1 and edits == 0 and name_size == len(b"game-assist-source")
            and source_size > 0 and 60 + name_size + source_size + 32 == len(project)
            and project[60:60 + name_size] == b"game-assist-source", "native source project altered")
    source = project[60 + name_size:-32]
    source_digest = hashlib.sha256(source).digest()
    require(source_digest == project[28:60] and source_digest.hex() == binding["context"]["source"],
            "original native source differs from Prepared")
    review_project = (b"PNPROJ01MIDI" + struct.pack("<4I", 1, len(b"review"), source_size, 0)
                      + source_digest + b"review" + source)
    review_project += hashlib.sha256(review_project).digest()
    require(hashlib.sha256(review_project).hexdigest() == binding["context"]["project"],
            "review project context differs from actual native source")
    skill = raw[308 + project_size:308 + project_size + skill_size]
    input_bytes = b"Pianino.GameAttemptInput.v1\0" + h[44:] + h[8:28] + struct.pack("<I", skill_size) + skill
    require(hashlib.sha256(input_bytes).hexdigest() == binding["context"]["input"],
            "review input context differs from native timing/mapping")
    mask = raw[308 + project_size + skill_size:-32]
    require(count % 8 == 0 or mask[-1] >> (count % 8) == 0, "assignment contains unused bits")
    assigned = [bool(mask[index // 8] & (1 << (index % 8))) for index in range(count)]
    require(sum(assigned) == binding["human_notes"], "original Human assignment count changed")
    return dict(hints=bool(hints), offset_ms=offset, timing_identity=timing, assignment=assigned,
                source_sha256=source_digest.hex(), source_bytes=len(source), payload_sha256=hashlib.sha256(raw).hexdigest())


def plan_contract(raw, binding, payload):
    """Read canonical admitted variants; no result plan may invent new notes."""
    require(isinstance(raw, bytes) and 0 < len(raw) <= 8 * 1024 * 1024, "native plan variants missing or oversized")
    value = json.loads(raw, object_pairs_hook=distinct)
    require(set(value) == {"schema", "plans_hex", "program_edges"}
            and value["schema"] == "pianino.game-performance-plan-variants.v1"
            and isinstance(value["plans_hex"], list)
            and len(value["plans_hex"]) == (binding["level"] + 1 if binding["adaptive"] else 1),
            "wrong exact plan-variant schema or level coverage")
    plans, hashes = [], []
    for text in value["plans_hex"]:
        require(isinstance(text, str) and 0 < len(text) <= 2 * 1024 * 1024
                and len(text) % 2 == 0 and re.fullmatch("[0-9a-f]+", text), "invalid canonical plan encoding")
        raw_plan = bytes.fromhex(text)
        plan = decode_plan(raw_plan)
        # Validate an isolated plan using one explicitly synthetic Wrong event;
        # this is a structural control, never accepted native scoring evidence.
        from attempt_review_receipt import validate_detail
        validate_detail(dict(id=1, created_ms=1, title="plan structural control",
            context={key: bytes.fromhex(v) for key, v in binding["context"].items()}, snapshot=dict(
                plan=plan, outcome=2, reached_frame=0,
                score=dict(points=0, combo=0, best_combo=0, results=[0, 0, 0, 0, 1]),
                events=[dict(id=1, grade=4, attack_id=None, expected_frame=None, actual_frame=0,
                             expected_pitch=None, actual_pitch=60, error_ms=None)])))
        plans.append(plan)
        hashes.append(hashlib.sha256(raw_plan).hexdigest())
    initial = plans[binding["level"] if binding["adaptive"] else 0]
    require(hashes[binding["level"] if binding["adaptive"] else 0] == binding["initial_plan_sha256"]
            and initial["mode"] == (5 if binding["adaptive"] else 4)
            and initial["ceiling"] == initial["level"] == binding["level"]
            and initial["speed"] == binding["speed"] and initial["virtual_keys"]
            and initial["hints"] is payload["hints"]
            and struct.pack("<d", initial["offset_ms"]) == struct.pack("<d", payload["offset_ms"])
            and initial["timing_identity"] == payload["timing_identity"]
            and scaled(initial["source_duration"], initial["speed"]) == binding["source_duration_frames"]
            and len(initial["mapping"]) == len(payload["assignment"])
            and len(initial["phrases"]) == binding["phrase_count"], "initial canonical plan differs from Prepared/payload")
    require(all(target["human"] == payload["assignment"][target["id"]] for target in initial["targets"])
            and sum(target["human"] for target in initial["targets"]) == binding["expected_attacks"],
            "initial folded Human mask differs from exact payload")
    counts = value["program_edges"]
    if binding["adaptive"]:
        require(isinstance(counts, list) and len(counts) == len(initial["phrases"])
                and all(isinstance(row, list) and len(row) == 5
                        and all(type(count) is int and 0 <= count <= 1_000_000 for count in row) for row in counts)
                and sum(row[binding["level"]] for row in counts) == binding["program_edges"]
                and sum(max(row[:binding["level"] + 1]) for row in counts) == binding["maximum_program_edges"],
                "adaptive program-edge variants differ from Prepared bounds")
    else:
        require(counts is None, "fixed source claims adaptive edge variants")
    contract = dict(initial=initial, plans=plans, plan_sha256=hashes, program_edges=counts, binding=binding)
    for plan in plans:
        validate_game_plan(plan, contract)
    if binding["adaptive"]:
        maximum_expected = sum(max(sum(target["human"] for target in plan["targets"][phrase["start"]:phrase["end"]])
                                   for plan in plans) for phrase in initial["phrases"])
        require(maximum_expected == binding["maximum_expected_attacks"],
                "adaptive Human bounds differ from canonical admitted variants")
    return contract


def scaled(frame, speed):
    return (frame * 100 + speed // 2) // speed


def validate_game_plan(plan, contract):
    initial, binding = contract["initial"], contract["binding"]
    if not binding["adaptive"]:
        require(plan == initial and struct.pack("<d", plan["offset_ms"]) == struct.pack("<d", initial["offset_ms"]),
                "fixed result changed the admitted exact plan")
        return binding["expected_attacks"], binding["program_edges"]
    for key in ("source_duration", "start", "end", "speed", "ceiling", "mode", "virtual_keys", "hints",
                "timing_identity", "mapping", "windows"):
        require(plan[key] == initial[key], "adaptive result changed immutable plan field: " + key)
    require(struct.pack("<d", plan["offset_ms"]) == struct.pack("<d", initial["offset_ms"])
            and 0 <= plan["level"] <= initial["ceiling"]
            and len(plan["targets"]) == len(initial["targets"])
            and len(plan["phrases"]) == len(initial["phrases"]), "adaptive plan timing/shape changed")
    require(all(all(target[key] == original[key] for key in ("id", "pitch", "start", "end"))
                for target, original in zip(plan["targets"], initial["targets"])),
            "adaptive result invented source target geometry")
    total = 0
    for index, (phrase, original) in enumerate(zip(plan["phrases"], initial["phrases"])):
        require((phrase["start"], phrase["end"]) == (original["start"], original["end"])
                and 0 <= phrase["level"] <= initial["ceiling"], "adaptive phrase identity/ceiling changed")
        start, end, level = phrase["start"], phrase["end"], phrase["level"]
        if index == 0 or scaled(initial["targets"][start]["start"], initial["speed"]) <= 187_425:
            require(level == original["level"], "adaptive result rewrote initially admitted phrase")
        variant = contract["plans"][level]
        require([target["human"] for target in plan["targets"][start:end]] ==
                [target["human"] for target in variant["targets"][start:end]],
                "adaptive result does not match an admitted phrase variant")
        total += contract["program_edges"][index][level]
    require(any(phrase["level"] == plan["level"] for phrase in plan["phrases"]),
            "adaptive current level is absent from actual phrases")
    expected = sum(target["human"] for target in plan["targets"])
    require(0 < expected <= binding["maximum_expected_attacks"] and 2 <= total <= binding["maximum_program_edges"],
            "actual adaptive assignment exceeds exact admitted bounds")
    return expected, total


def human_groups(plan):
    groups = []
    for target in plan["targets"]:
        if not target["human"]:
            continue
        onset, end = scaled(target["start"], plan["speed"]), scaled(target["end"], plan["speed"])
        require(36 <= target["pitch"] <= 96, "game Human pitch outside physical piano")
        bit = 1 << (target["pitch"] - 36)
        if groups and onset == groups[-1][0]:
            groups[-1] = (onset, max(end, groups[-1][1]), bit | groups[-1][2])
        else:
            groups.append((onset, end, bit))
    return groups


def allowed_progress_totals(contract):
    """Finite totals from actual phrase variants, including mixed future levels."""
    initial, binding = contract["initial"], contract["binding"]
    if not binding["adaptive"]:
        return {(binding["expected_attacks"], len(human_groups(initial)))}
    totals = {(0, 0)}
    for index, phrase in enumerate(initial["phrases"]):
        start, end = phrase["start"], phrase["end"]
        require(index == 0 or initial["targets"][start - 1]["start"] < initial["targets"][start]["start"],
                "native adaptive phrase divides a simultaneous onset")
        levels = [phrase["level"]] if index == 0 or scaled(initial["targets"][start]["start"], initial["speed"]) <= 187_425 else range(binding["level"] + 1)
        choices = set()
        for level in levels:
            humans = [target for target in contract["plans"][level]["targets"][start:end] if target["human"]]
            choices.add((len(humans), len({scaled(target["start"], initial["speed"]) for target in humans})))
        totals = {(left[0] + right[0], left[1] + right[1]) for left in totals for right in choices}
        require(len(totals) <= 65_536, "native adaptive total-state control exceeds bound")
    return totals


def verify_child_cues(rows, terminal_plan, contract):
    groups = human_groups(terminal_plan)
    totals = allowed_progress_totals(contract)
    duration = contract["binding"]["source_duration_frames"]
    observed = 0
    for row in rows:
        frame, horizon = row["musical_frame"], row["admitted_horizon"]
        if frame is None or not groups or horizon == 0:
            expected = None
        elif frame < 0:
            expected = (1, 0, groups[0]) if groups[0][0] < horizon else None
        elif frame >= duration:
            expected = (5, len(groups), None)
        else:
            next_index = sum(onset <= frame for onset, _, _ in groups)
            if next_index and frame < groups[next_index - 1][1]:
                expected = (2, next_index - 1, groups[next_index - 1])
            elif next_index < len(groups) and groups[next_index][0] < horizon:
                expected = (3, next_index, groups[next_index])
            else:
                expected = (4, next_index, None)
        require((row["cue_kind"] == 0) is (expected is None), "actual child guide availability differs from admitted prefix")
        if expected is None:
            continue
        kind, ordinal, group = expected
        onset, end, pitches = group or (0, 0, 0)
        require((row["cue_kind"], row["cue_ordinal"], row["cue_pitches"], row["cue_onset"], row["cue_end"]) ==
                (kind, ordinal, pitches, onset, end), "actual child cue differs from its immutable admitted Human prefix")
        require((row["expected_attacks"], row["cue_total"]) in totals,
                "child expected/onset totals cannot come from admitted phrase variants")
        observed += 1
    require(observed > 0 and any(row["cue_kind"] in (1, 2, 3) for row in rows),
            "actual child Human guidance was never observed")
    return dict(observed_cues=observed, musical_cues=sum(row["cue_kind"] in (1, 2, 3) for row in rows),
                allowed_expected_and_onset_totals=sorted(totals))


def native_program_edges(plan, binding):
    """Independently order the retained exercise's unshifted Program edges.

    Its exact source hash and admitted phrase variants are checked by the caller.
    This deliberately refuses folded targets or Shift; it is not an oracle for
    arbitrary game schedules. Source start/end and physical mapping stay exact.
    """
    require(plan["mapping"] == list(range(len(plan["targets"]))) and plan["speed"] == 100,
            "native exercise projection requires original distinct targets at its exact tempo")
    keys = dict(zip((*range(2, 12), *range(16, 26), *range(30, 39), *range(44, 51)),
                    map(ord, "1234567890QWERTYUIOPASDFGHJKLZXCVBNM")))
    events = []
    for target in plan["targets"]:
        if target["human"]:
            continue
        code, shift = binding["layout"][target["pitch"]]
        require(code in keys and shift == 0 and target["start"] < target["end"],
                "native exercise Program projection is not an unshifted mapped note")
        events.extend(((target["start"], 1, keys[code], target["id"], code),
                       (target["end"], 0, keys[code], target["id"], code)))
    # Equal-time releases precede attacks; existing Virtual Piano ties use
    # the legacy key value and then original identity, never scan ordering.
    return [(code, down) for _, down, _, _, code in sorted(events)]


def adaptive_cancel_observation(raw, binding, observations, returned, timing, edges, plan):
    """Bind a normal cancellation to the first actually observed changed child plan.

    The caller has already validated the full raw result, saved plan and native
    timing. This record cannot create a level decision or advance the child clock.
    """
    trigger = raw_progress(raw, binding)
    require(binding["adaptive"] and len(observations) >= 2 and trigger == observations[-1]
            and all(row["expected_attacks"] == binding["expected_attacks"] for row in observations[:-1]),
            "adaptive cancel was not the first retained changed child observation")
    require(0 < trigger["expected_attacks"] == returned["expected_attacks"] < binding["expected_attacks"]
            and trigger["score_hits"] == trigger["score_wrong"] == 0
            and 0 < trigger["score_miss"] == returned["score_miss"] < trigger["expected_attacks"]
            and trigger["score"] == returned["score"],
            "adaptive cancel did not preserve a partial Human score after a real future change")
    require(trigger["sequence"] < returned["sequence"]
            and trigger["musical_frame"] is not None and returned["musical_frame"] is not None
            and 0 <= trigger["musical_frame"] <= returned["musical_frame"] < binding["source_duration_frames"]
            and trigger["admitted_horizon"] <= returned["admitted_horizon"],
            "adaptive cancellation did not follow the changed live child position")
    require(returned["cause"] == "Cancelled" and not returned["completed"]
            and returned["program_clean"] and returned["lease_clean"] and not returned["storage_error"]
            and returned["output_possible"] == 0 and not returned["failure"] and not returned["deadline_failed"]
            and returned["detail_captured"] and returned["detail_available"] and returned["review_mode"] == 5
            and returned["review_plan_sha256"] != binding["initial_plan_sha256"]
            and timing["replacements"] > 0, "adaptive partial result lost its changed plan or clean cancellation")
    delivered = returned["scheduler_delivered"]
    require(0 < delivered == returned["scheduler_processed"] < returned["scheduler_total"]
            and returned["scheduler_total"] != binding["program_edges"] and delivered <= len(edges),
            "adaptive interruption did not retain a changed incomplete Program prefix")
    planned = native_program_edges(plan, binding)
    require(len(planned) == returned["scheduler_total"] and edges[:delivered] == planned[:delivered],
            "native interrupted Program prefix differs from the exact changed plan and physical layout")
    held = 0
    for code, down in edges[:delivered]:
        bit = 1 << code
        require(bool(held & bit) != bool(down), "invalid interrupted Program prefix")
        held = held | bit if down else held & ~bit
    pending = held
    for code, down in edges[delivered:]:
        bit = 1 << code
        require(not down and held & bit, "adaptive cancellation added output beyond pending releases")
        held &= ~bit
    require(held == 0 and len(edges) == delivered + pending.bit_count(),
            "adaptive cancellation did not close the exact native held prefix")
    return dict(trigger_sequence=trigger["sequence"], trigger_frame=trigger["musical_frame"],
                initial_expected_attacks=binding["expected_attacks"], changed_expected_attacks=trigger["expected_attacks"],
                resolved_human=trigger["score_miss"], remaining_human=trigger["expected_attacks"] - trigger["score_miss"],
                final_frame=returned["musical_frame"], delivered_edges=delivered,
                cleanup_edges=len(edges) - delivered, actual_replacements=timing["replacements"],
                changed_plan_sha256=returned["review_plan_sha256"], normal_cancellation=True)


def check_tests(text, expected):
    names = re.findall(r"^test (\S+) \.\.\.", text, re.M)
    require(len(names) == len(expected) and set(names) == expected, "unexpected exact test selection")
    require(re.findall(r"^running (\d+) tests?$", text, re.M) == [str(len(expected))], "empty test selection")
    require(re.findall(r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured;",
                       text, re.M) == [(str(len(expected)), "0", "0", "0")], "incomplete test execution")


TIMING_FIELDS = (
    "version wait_mode cause observed elapsed_ns polls max_poll_gap_ns max_poll_call_ns max_poll_work_ns "
    "waits poll_wakes max_wait_ns wait_failed progress max_progress_ns start_at_ns "
    "last_watermark_ns last_clock_ns next_event_frame max_due_lag_frames max_frontier_step_ns "
    "max_capture_age_ns observations max_observe_ns max_capture_drain_ns max_score_ns max_emit_ns "
    "max_plan_work_ns last_plan_work_ns replacements"
).split()


def child_timing(text):
    """Read diagnostics only; no timing observation grants scheduler authority."""
    prefix = "GAME_ASSIST_CHILD_TIMING "
    require(text.count(prefix) == 1 and text.strip().startswith(prefix)
            and len(text.splitlines()) == 1 and len(text) <= 4096, "missing/duplicated child timing")
    pairs = [part.split("=", 1) for part in text.strip()[len(prefix):].split()]
    require(all(len(pair) == 2 for pair in pairs), "invalid child timing field")
    require([key for key, _ in pairs] == TIMING_FIELDS, "changed child timing field order/scope")
    fields = dict(pairs)
    require(fields["version"] == "1" and fields["cause"] in CAUSES[1:]
            and fields["wait_mode"] in ("high_resolution", "legacy_timeout")
            and fields["observed"] == "true" and fields["wait_failed"] == "false",
            "child timing lacks an observed live poll or successful wait")
    textual = {"wait_mode", "cause", "observed", "wait_failed", "next_event_frame"}
    for key in fields.keys() - textual:
        value = fields[key]
        require(re.fullmatch(r"0|[1-9][0-9]{0,19}", value) and int(value) <= (1 << 64) - 1,
                "unbounded child timing count")
        fields[key] = int(value)
    require(re.fullmatch(r"None|Some\((0|[1-9][0-9]{0,19})\)", fields["next_event_frame"]),
            "invalid next musical event observation")
    if fields["next_event_frame"] != "None":
        require(int(fields["next_event_frame"][5:-1]) <= (1 << 64) - 1, "unbounded next event")
    require(fields["polls"] > 0 and fields["waits"] in (fields["polls"]-1, fields["polls"])
            and 0 < fields["poll_wakes"] <= fields["waits"]
            and 0 < fields["progress"] <= fields["polls"]
            and fields["observations"] >= fields["polls"], "incoherent child poll/wake counts")
    require(fields["max_poll_call_ns"] >= fields["max_poll_work_ns"] > 0
            and fields["max_plan_work_ns"] >= fields["last_plan_work_ns"]
            and fields["max_observe_ns"] >= max(fields["max_capture_drain_ns"], fields["max_score_ns"])
            and fields["max_wait_ns"] > 0 and fields["max_progress_ns"] > 0
            and fields["last_clock_ns"] >= fields["last_watermark_ns"] >= fields["start_at_ns"] > 0,
            "incoherent child work/frontier observations")
    require(all(fields[key] <= fields["elapsed_ns"] for key in (
        "max_poll_gap_ns", "max_poll_call_ns", "max_poll_work_ns", "max_wait_ns", "max_progress_ns",
        "max_observe_ns", "max_capture_drain_ns", "max_score_ns", "max_emit_ns",
        "max_plan_work_ns", "last_plan_work_ns")), "work duration exceeds whole child run")
    fields["observed"], fields["wait_failed"] = True, False
    return fields


def native_child_timing(text, returned):
    timing = child_timing(text)
    require(timing["wait_mode"] == "high_resolution", "current Windows native gate requires actual high-resolution waits")
    require(timing["cause"] == returned["cause"] and timing["progress"]+1 == returned["sequence"]
            and timing["max_due_lag_frames"] == returned["max_due_lag_frames"],
            "child timing differs from its actual final observation")
    return timing


def timer_observation(text):
    check_tests(text, {TIMER})
    pattern = (r"GAME_ASSIST_POLL_WAIT high_resolution=true interval_ms=2 tick_ns=(\d+) "
               r"cancel_ns=(\d+) parent_ns=(\d+) control_indices=1,2,3,0 "
               r"handles_before=(\d+) handles_after=(\d+) create_drop=128 inherited=false "
               r"legacy_timeout_ns=(\d+) legacy_control_indices=1,2,3,0 fallback_error=87 "
               r"other_creation_errors_refused=true old_windows_acceptance=false")
    rows = re.findall(pattern, text)
    require(len(rows) == 1 and text.count("GAME_ASSIST_POLL_WAIT") == 1, "missing/duplicated native timer receipt")
    tick, cancel, parent, before, after, legacy = map(int, rows[0])
    require(0 < tick < 1_000_000_000 and 0 <= cancel < 1_000_000_000 and 0 <= parent < 1_000_000_000
            and 0 < legacy < 1_000_000_000 and before == after and before > 0,
            "native timer responsiveness or handle ownership failed")
    return dict(high_resolution=True, interval_ms=2, tick_ns=tick, cancel_ns=cancel, parent_ns=parent,
                control_indices=[1, 2, 3, 0], handles_before=before, handles_after=after,
                create_drop=128, inherited=False, legacy_timeout_ns=legacy,
                legacy_control_indices=[1, 2, 3, 0], fallback_error=87,
                other_creation_errors_refused=True, old_windows_acceptance=False)


def timing_reader_self_test():
    values = dict(zip(TIMING_FIELDS, (
        "1 high_resolution Completed true 1000 10 200 40 30 9 8 100 false 2 8 1000 2000 2010 "
        "None 2 300 10 20 10 3 4 5 3 2 1"
    ).split()))
    require(len(values) == len(TIMING_FIELDS), "child timing reader fixture")
    def encoded(fields):
        return "GAME_ASSIST_CHILD_TIMING " + " ".join(key+"="+value for key, value in fields.items()) + "\n"
    sample = encoded(values)
    require(child_timing(sample)["poll_wakes"] == 8, "positive child timing fixture")
    final = dict(cause="Completed", sequence=3, max_due_lag_frames=2)
    require(native_child_timing(sample, final)["wait_mode"] == "high_resolution", "current native wait mode")
    marker = ("GAME_ASSIST_POLL_WAIT high_resolution=true interval_ms=2 tick_ns=2000000 "
              "cancel_ns=1000 parent_ns=1200 control_indices=1,2,3,0 "
              "handles_before=20 handles_after=20 create_drop=128 inherited=false legacy_timeout_ns=15000000 "
              "legacy_control_indices=1,2,3,0 fallback_error=87 other_creation_errors_refused=true old_windows_acceptance=false\n")
    def native(text):
        return (f"running 1 test\ntest {TIMER} ... ok\n" + text
                + "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;\n")
    require(timer_observation(native(marker))["create_drop"] == 128, "positive native timer fixture")
    rejected = 0
    def refuse(reader, text):
        nonlocal rejected
        try:
            reader(text)
        except ValueError:
            rejected += 1
        else:
            raise AssertionError("invalid helper timing accepted")
    for raw in ("", sample+sample, sample+"extra\n", sample.replace(" version=1", " version=1 version=1"),
                sample.replace(" replacements=1", ""), sample.replace(" polls=10", " polls=010")):
        refuse(child_timing, raw)
    for key, bad in (("version", "2"), ("wait_mode", "unknown"), ("cause", "Unobserved"), ("observed", "false"),
        ("wait_failed", "true"), ("polls", "0"), ("waits", "8"), ("poll_wakes", "0"),
        ("poll_wakes", "10"), ("progress", "11"), ("observations", "9"),
        ("max_poll_work_ns", "41"), ("max_plan_work_ns", "1"), ("max_wait_ns", "0"),
        ("last_clock_ns", "1999"), ("last_watermark_ns", "999"), ("start_at_ns", "0"),
        ("max_observe_ns", "1001"), ("max_capture_drain_ns", "11"), ("max_score_ns", "11"),
        ("max_emit_ns", "1001"), ("elapsed_ns", "18446744073709551616"),
        ("max_progress_ns", "nan"), ("next_event_frame", "Some(-1)"),
        ("next_event_frame", "Some(18446744073709551616)")):
        refuse(child_timing, encoded(dict(values, **{key: bad})))
    for key, bad in (("wait_mode", "legacy_timeout"), ("cause", "Coordinator"),
                     ("progress", "3"), ("max_due_lag_frames", "3")):
        refuse(lambda raw: native_child_timing(raw, final), encoded(dict(values, **{key: bad})))
    for raw in ("", marker+marker, marker.replace("high_resolution=true", "high_resolution=false"),
        marker.replace("interval_ms=2", "interval_ms=40"), marker.replace("tick_ns=2000000", "tick_ns=0"),
        marker.replace("parent_ns=1200", "parent_ns=1000000000"),
        marker.replace("control_indices=1,2,3,0", "control_indices=1,2,3,4"),
        marker.replace("handles_after=20", "handles_after=21"), marker.replace("inherited=false", "inherited=true"),
        marker.replace("legacy_control_indices=1,2,3,0", "legacy_control_indices=1,2,3,4"),
        marker.replace("fallback_error=87", "fallback_error=5"),
        marker.replace("old_windows_acceptance=false", "old_windows_acceptance=true")):
        refuse(timer_observation, native(raw))
    return dict(passed=True, negatives_rejected=rejected, timing_is_not_deadline_authority=True)


def native_cases(base):
    require(sorted(path.name for path in base.iterdir()) == sorted(CASES), "native cases changed")
    results = {}
    for name in CASES:
        folder = base / name
        row = json.loads((folder / "result.json").read_text(encoding="utf-8"), object_pairs_hook=distinct)
        require(row["schema"] == "pianino.game-performance-helper-native.v4", "wrong current native schema")
        for field in ("physical_input", "physical_game", "production_ui_launch"):
            require(row[field] is False, "native fixture scope promoted")
        receiver = int((folder / "receiver-pid.txt").read_text())
        for field in ("launcher_pid", "child_pid"):
            require(type(row[field]) is int and row[field] > 0, "invalid process identity")
        require(receiver > 0 and len({receiver, row["launcher_pid"], row["child_pid"]}) == 3,
                "helper is not an independent process")
        caps = list(map(int, (folder / "caps").read_text().split()))
        require(len(caps) == 3 and caps[0] == row["child_pid"] and min(caps) > 0, "retained capabilities differ")
        require((folder / "continue").read_bytes() == b"1", "ARM preparation barrier missing")
        binding = raw_binding((folder / "binding.bin").read_bytes())
        require(binding["target_pid"] == receiver and binding["document"] == 77
                and binding["adaptive"] is (name in ADAPTIVE_CASES), "Prepared did not retain the exact owned native target/policy")
        binding_text = (folder / "source-binding.txt").read_text().split()
        require(binding_text == [str(binding["document"]), binding["binding"],
                str(binding["source_duration_frames"]), *binding["context"].values(), binding["initial_plan_sha256"]],
                "source summary differs from retained exact Prepared bytes")
        payload = payload_contract((folder / "payload.bin").read_bytes(), binding)
        contract = plan_contract((folder / "plan-variants.json").read_bytes(), binding, payload)
        if name in ADAPTIVE_CASES:
            require(payload["source_sha256"] == digest(ROOT / "rust/fixtures/p09/assist-adaptive-exercise.mid"),
                    "adaptive source differs from the retained technical exercise")
        else:
            require(binding["source_duration_frames"] == 251414 and binding["original_notes"] == 9
                    and binding["human_notes"] == binding["expected_attacks"] == 1
                    and binding["program_edges"] == 16, "fixed technical exercise changed")
        check_tests((folder / "launcher.stdout.log").read_text(encoding="utf-8"), {LAUNCHER})
        require(not (folder / "launcher.stderr.log").read_text(encoding="utf-8").strip(), "launcher failed")
        require(not (folder / "other-received.txt").read_bytes(), "output reached a different window")
        edges, held = [], 0
        for line in (folder / "received.txt").read_text().splitlines():
            require(re.fullmatch(r"[0-9]+,[01]", line), "invalid receiver edge")
            code, down = map(int, line.split(","))
            require(code in SCANS and binding["allowed_mask"] & (1 << code)
                    and bool(held & (1 << code)) != bool(down), "unmapped or repeated native edge")
            held = held | (1 << code) if down else held & ~(1 << code)
            edges.append((code, down))
        exit_code = int((folder / "helper-exit.txt").read_text())
        marker = folder / "profile/active-session.p09"
        common = dict(receipt=row, binding=binding, payload=payload, plan_variant_sha256=contract["plan_sha256"],
                      receiver_pid=receiver, native_edges=edges, child_exit=exit_code)
        if name != "adaptive-partial":
            require(not (folder / "adaptive-cancel-progress.bin").exists(), "unexpected adaptive cancellation trigger")
        if name in ("pre-arm", "stale-arm"):
            require(row["pre_arm_refused"] is True and row["output_possible"] is False
                    and row["terminal_claimed"] is False, "pre-arm refusal fabricated a terminal result")
            require(not edges and not marker.exists() and not (folder / "result.bin").exists()
                    and not (folder / "progress.bin").exists() and not (folder / "Practice").exists()
                    and exit_code == 72, "pre-arm refusal started output, progress, journal or lease")
            require(not (folder / "child-timing.log").read_text(), "pre-arm refusal entered the live polling loop")
            results[name] = common
            continue
        returned = raw_final((folder / "result.bin").read_bytes(), binding)
        timing = native_child_timing((folder / "child-timing.log").read_text(), returned)
        require(returned["cue_kind"] == 0, "native terminal unexpectedly carries live guidance")
        require(type(row["source_duration_frames"]) is int and row["source_duration_frames"] == binding["source_duration_frames"],
                "original end marker changed")
        require(type(row["musical_frame"]) is int and row["musical_frame"] <= row["source_duration_frames"] + 44100,
                "child musical position absent or beyond terminal envelope")
        observations = progress_stream((folder / "progress.bin").read_bytes(), binding)
        positions = [(entry["sequence"], entry["musical_frame"]) for entry in observations]
        expected_text = "".join(f"{sequence},{frame if frame is not None else 'null'}\n" for sequence, frame in positions)
        require((folder / "progress.txt").read_text(encoding="utf-8") == expected_text,
                "formatted child positions differ from the raw retained observations")
        require(any(frame is not None and frame < 0 for _, frame in positions)
                and positions[-1][0] < returned["sequence"] and positions[-1][1] is not None
                and positions[-1][1] <= returned["musical_frame"]
                and observations[-1]["admitted_horizon"] <= returned["admitted_horizon"],
                "real child preroll/progress/terminal ordering missing")
        for field in ("generation", "document", "epoch", "output_possible", "scheduler_total",
                      "scheduler_processed", "scheduler_delivered", "scheduler_skipped", "scheduler_restored",
                      "score_hits", "score_miss"):
            require(type(row[field]) is int and row[field] >= 0, "invalid returned counter")
        for field in ("completed", "program_clean", "lease_clean", "storage_error", "deadline_failed",
                      "detail_captured", "detail_available", "failure"):
            require(type(row[field]) is bool, "invalid returned boolean")
        for field in set(row) & set(returned):
            require(row[field] == returned[field], f"summary differs from actual G9F4 final: {field}")
        completed = name in ("normal", "adaptive")
        has_detail = completed or name in ("partial", "adaptive-partial")
        require(row["document"] == 77 and row["score_hits"] == returned["score_wrong"] == 0
                and row["detail_available"] is has_detail, "wrong source, self-scoring or invented detailed review")
        terminal_plan = contract["initial"]
        if returned["detail_available"]:
            saved = list((folder / "Practice/AttemptReviews").glob("*.pnreview"))
            require(len(saved) == 1, "game review not published exactly once")
            detail = decode_detail(saved[0].read_bytes())
            terminal_plan = detail["snapshot"]["plan"]
            expected, total = validate_game_plan(terminal_plan, contract)
            require((returned["expected_attacks"], returned["scheduler_total"]) == (expected, total),
                    "actual game Human/program totals differ from exact accepted variants")
            require(detail["plan_sha256"] == returned["review_plan_sha256"]
                    and {key: value.hex() for key, value in detail["context"].items()} == returned["review_context"]
                    and detail["snapshot"]["outcome"] == (1 if completed else 2)
                    and detail["id"] == returned["review_id"] and detail["created_ms"] == returned["review_created_ms"]
                    and snapshot_digest(detail["snapshot"]) == returned["review_snapshot_sha256"]
                    and detail["title"] == "Game Assist native exercise", "published game review differs")
            if name in ADAPTIVE_CASES:
                require(detail["plan_sha256"] != binding["initial_plan_sha256"]
                        and any(phrase["level"] < terminal_plan["ceiling"] for phrase in terminal_plan["phrases"]),
                        "native adaptive take never made an actual future phrase decision")
        else:
            require(not (folder / "Practice").exists(), "empty prefix created history")
        cues = verify_child_cues(observations, terminal_plan, contract)
        require(not (folder / "Practice/Records").exists() and not (folder / "Practice/practice.pnh").exists(),
                "game review modified local records or summaries")
        require(row["detail_captured"] is has_detail, "empty interrupted prefix became a journal")
        if name != "adaptive-partial":
            require(row["score_miss"] == (returned["expected_attacks"] if completed else int(has_detail)),
                    "future Human attack scored after interruption or completed score lost attacks")
        expected_cause = {"normal": "Completed", "adaptive": "Completed", "partial": "Cancelled",
            "adaptive-partial": "Cancelled", "cancel": "Cancelled", "focus-loss": "Coordinator",
            "source-change": "Cancelled", "watchdog": "Watchdog"}[name]
        require(row["cause"] == expected_cause and row["completed"] is completed, "wrong terminal cause")
        cancelled_adaptation = None
        if completed:
            require(exit_code == 0 and len(edges) == row["scheduler_delivered"] == row["scheduler_total"]
                    and len(edges) > 0 and sum(down for _, down in edges) * 2 == len(edges)
                    and not row["failure"] and row["musical_frame"] >= row["source_duration_frames"],
                    "normal source/output did not complete")
            if name == "normal":
                require(len(edges) == 16, "fixed native program changed")
        elif name == "partial":
            require(exit_code == 72 and len(edges) == 16 and row["scheduler_delivered"] == 16
                    and row["musical_frame"] < row["source_duration_frames"] and not row["failure"],
                    "partial journal lost interruption before source end")
        elif name == "adaptive-partial":
            require(exit_code == 72, "adaptive partial helper changed its interrupted exit status")
            cancelled_adaptation = adaptive_cancel_observation(
                (folder / "adaptive-cancel-progress.bin").read_bytes(), binding, observations, returned, timing, edges,
                terminal_plan)
        elif name == "focus-loss":
            require(exit_code == 73 and len(edges) == 1 and row["scheduler_delivered"] == 1
                    and held == row["output_possible"] != 0 and row["failure"]
                    and not row["lease_clean"] and marker.read_bytes() == b"PNP09S01A",
                    "focus loss invented safe cleanup")
        else:
            require(exit_code == 72, "interrupted helper did not preserve its exit status")
            if name == "watchdog":
                require(len(edges) >= 2 and row["failure"], "watchdog did not retain actual interrupted output")
            else:
                require(len(edges) == 2 and row["scheduler_delivered"] == 1 and not row["failure"],
                        "cancel/source replacement changed actual accepted output")
        if name != "focus-loss":
            require(held == row["output_possible"] == 0 and row["program_clean"] and row["lease_clean"]
                    and not row["storage_error"] and marker.read_bytes() == b"PNP09S01C",
                    "final cleanup was not confirmed before fixture teardown")
        results[name] = dict(common, raw_result=returned, receiver_held_before_fixture_teardown=held,
                             child_progress_positions=positions, child_progress_observations=observations,
                             actual_child_cues=cues, child_timing=timing)
        if cancelled_adaptation is not None:
            results[name]["cancelled_adaptation"] = cancelled_adaptation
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
        for filename in ("helper-exit.txt", "received.txt", "other-received.txt", "launcher.stderr.log", "child-timing.log"):
            path = folder / filename
            if path.is_file():
                row[filename] = path.read_text(encoding="utf-8", errors="replace")[-8192:]
        facts[name] = row
    return facts


def historical_v3_self_test():
    body = (struct.pack("<QQ", 1, 77) + bytes([3]) * 32 + struct.pack("<QqqQQ5IQ", 1, 251414, 0, 0, 0, 0, 0, 0, 1, 0, 7)
            + bytes((1, 1, 1, 0, 0, 0, 0, 0)) + struct.pack("<7Q", 0, 16, 16, 16, 0, 0, 0) + bytes(8))
    sample = bytearray(b"G9F3" + struct.pack("<I", len(body)) + bytes((5,)) + bytes(7) + body)
    require(historical_v3_final(sample)["completed"] is True, "positive final reader fixture")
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
            historical_v3_final(bad)
        except (ValueError, UnicodeError, struct.error):
            rejected += 1
        else:
            raise AssertionError(f"corrupt final accepted at {at}")
    for end in range(len(sample)):
        try:
            historical_v3_final(sample[:end])
        except (ValueError, UnicodeError, struct.error):
            pass
        else:
            raise AssertionError(f"truncated final accepted at {end}")
    return dict(valid=1, corruptions_rejected=rejected, truncations_rejected=len(sample),
                detailed_journal=historical_v3_review_self_test())


def historical_v3_review_self_test():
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
    require(historical_v3_final(finished)["detail_available"] and historical_v3_final(interrupted)["musical_frame"] == -220,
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
            historical_v3_final(bad)
        except (ValueError, UnicodeError, struct.error):
            pass
        else:
            raise AssertionError("corrupt detailed final accepted")
    for end in range(len(finished)):
        try:
            historical_v3_final(finished[:end])
        except (ValueError, UnicodeError, struct.error):
            pass
        else:
            raise AssertionError(f"truncated detailed final accepted at {end}")
    return dict(valid=4, rehashed_and_transport_negatives=len(bad_values),
                truncated_finals_rejected=len(finished), legacy_sha256=hashlib.sha256(legacy).hexdigest())


def test_frame(kind, body, magic=b"G9F4"):
    """Synthetic reader-control frame; never written as a native observation."""
    return magic + struct.pack("<I", len(body)) + bytes((kind,)) + bytes(7) + body


def test_binding(detail=None, adaptive=False):
    plan = detail["snapshot"]["plan"] if detail else None
    expected = sum(t["human"] for t in plan["targets"]) if plan else 1
    original = len(plan["targets"]) if plan else 9
    mapping = bytearray(256)
    mapping[36 * 2] = 30
    mapping[60 * 2] = 16
    contexts = [detail["context"][key] for key in ("source", "project", "input")] if detail else [bytes((n,)) * 32 for n in (4, 5, 6)]
    plan_digest = bytes.fromhex(decode_detail(encode_test_detail(detail))["plan_sha256"]) if detail else bytes((7,)) * 32
    body = (struct.pack("<QQII", 1, 41, 101, 102) + mapping + bytes((3,)) * 32
            + b"".join(contexts) + plan_digest + struct.pack("<Q4B5IQ3I", 77,
                plan["ceiling"] if plan else 1, plan["speed"] if plan else 100, int(adaptive), 0,
                original, expected, original - expected, expected, 16,
                plan["source_duration"] if plan else 251414,
                len(plan["phrases"]) if plan else 1, original if adaptive else expected,
                32 if adaptive else 16))
    return test_frame(1, body)


def test_observation(binding, frame, score=None, cue=None, expected=None, horizon=None, sequence=1):
    score = score or dict(points=0, combo=0, best_combo=0, results=[0] * 5)
    expected = binding["expected_attacks"] if expected is None else expected
    if horizon is None:
        horizon = min(binding["source_duration_frames"], max(frame or 0, 0) + MAX_ADMITTED_AHEAD) if binding["adaptive"] else binding["source_duration_frames"]
    kind, ordinal, total, pitches, onset, end = cue or (0, 0, 0, 0, 0, 0)
    return (struct.pack("<QQ", binding["generation"], binding["document"]) + bytes.fromhex(binding["binding"])
            + struct.pack("<QqqQQ5IIQB3xIIQQQ", sequence, frame if frame is not None else -(1 << 63),
                score["points"], score["combo"], score["best_combo"], *score["results"],
                expected, horizon, kind, ordinal, total, pitches, onset, end))


def test_final(binding, detail=None, detail_raw=None):
    snapshot = detail["snapshot"] if detail else None
    completed = snapshot["outcome"] == 1 if snapshot else True
    frame = (-snapshot["reached_before_source"] if snapshot.get("reached_before_source") else snapshot["reached_frame"]) if snapshot else binding["source_duration_frames"]
    score = snapshot["score"] if snapshot else dict(points=0, combo=0, best_combo=0,
                                                      results=[0, 0, 0, binding["expected_attacks"], 0])
    review = (encode_test_detail(detail) if detail_raw is None else detail_raw) if detail else b""
    total = binding["program_edges"]
    body = (test_observation(binding, frame, score) + struct.pack("<Q", 7)
            + bytes((1 if completed else 2, int(completed), 1, 0, int(detail is not None), 0, 0, 0))
            + struct.pack("<7Q", 0, total, total if completed else 1, total if completed else 1, 0, 0, 0)
            + bytes(4) + struct.pack("<I", len(review)) + review)
    return test_frame(5, body)


def contract_self_test():
    """Synthetic source/variant/cue mutation controls, never native acceptance."""
    from attempt_review_receipt import fixture_bytes
    detail = decode_detail((ROOT / SELF_FIXTURE).read_bytes())
    initial = detail["snapshot"]["plan"]
    initial.update(mode=5, virtual_keys=True)
    initial["phrases"] = [dict(start=0, end=8, level=1), dict(start=8, end=9, level=1)]
    lowered = copy.deepcopy(initial)
    lowered["targets"][-1]["human"] = False
    lowered["phrases"][-1]["level"] = lowered["level"] = 0

    def plan_bytes(plan):
        value = copy.deepcopy(detail)
        value["snapshot"]["plan"] = plan
        raw = encode_test_detail(value)
        at = 35 + int.from_bytes(raw[33:35], "little") + 96
        size = int.from_bytes(raw[at:at + 4], "little")
        return raw[at + 4:at + 4 + size]

    binding_bytes = bytearray(test_binding(detail, adaptive=True))
    struct.pack_into("<I", binding_bytes, 16 + 468, 2)
    struct.pack_into("<I", binding_bytes, 16 + 484, 8)
    struct.pack_into("<I", binding_bytes, 16 + 488, 4)
    layout = binding_bytes[16 + 24:16 + 280]
    source = fixture_bytes()
    source_digest = hashlib.sha256(source).digest()
    project = (b"PNPROJ01MIDI" + struct.pack("<4I", 1, len(b"game-assist-source"), len(source), 0)
               + source_digest + b"game-assist-source" + source)
    project += hashlib.sha256(project).digest()
    header = struct.pack("<QdQHH4B3I", 77, 0., 0, 400, 40, 1, 100, 1, 1, len(project), 0, 9) + layout
    body = header + project + bytes((0xfe, 1))
    payload = b"G9P2" + struct.pack("<I", len(body) + 32) + body
    payload += hashlib.sha256(payload).digest()
    review_project = b"PNPROJ01MIDI" + struct.pack("<4I", 1, 6, len(source), 0) + source_digest + b"review" + source
    review_project += hashlib.sha256(review_project).digest()
    input_digest = hashlib.sha256(b"Pianino.GameAttemptInput.v1\0" + layout + header[8:28] + bytes(4)).digest()
    binding_bytes[16 + 280:16 + 312] = payload[-32:]
    binding_bytes[16 + 312:16 + 344] = source_digest
    binding_bytes[16 + 344:16 + 376] = hashlib.sha256(review_project).digest()
    binding_bytes[16 + 376:16 + 408] = input_digest
    binding = raw_binding(binding_bytes)
    context = payload_contract(payload, binding)
    variants = dict(schema="pianino.game-performance-plan-variants.v1",
                    plans_hex=[plan_bytes(lowered).hex(), plan_bytes(initial).hex()],
                    program_edges=[[2, 2, 2, 2, 2], [2, 0, 0, 0, 0]])
    encoded = lambda value: json.dumps(value, separators=(",", ":")).encode()
    contract = plan_contract(encoded(variants), binding, context)
    require(validate_game_plan(initial, contract) == (8, 2)
            and validate_game_plan(lowered, contract) == (7, 4), "exact mixed adaptive variant control")
    rejected = 0

    def refuse(function, *args):
        nonlocal rejected
        try:
            function(*args)
        except (ValueError, UnicodeError, struct.error, KeyError, IndexError):
            rejected += 1
        else:
            raise AssertionError("forged source/variant/cue control accepted")

    for change in ("target_pitch", "target_start", "target_end", "target_identity", "offset", "negative_zero",
                   "speed", "mode", "hints", "mapping", "windows", "phrase_shape", "frozen_prefix",
                   "foreign_assignment", "level_without_variant", "wrong_current_level"):
        bad = copy.deepcopy(lowered)
        if change == "target_pitch": bad["targets"][0]["pitch"] += 1
        elif change == "target_start": bad["targets"][1]["start"] += 1
        elif change == "target_end": bad["targets"][1]["end"] += 1
        elif change == "target_identity": bad["targets"][1]["id"] = 0
        elif change == "offset": bad["offset_ms"] = 1.
        elif change == "negative_zero": bad["offset_ms"] = -0.
        elif change == "speed": bad["speed"] = 70
        elif change == "mode": bad["mode"] = 4
        elif change == "hints": bad["hints"] = False
        elif change == "mapping": bad["mapping"][0] = 1
        elif change == "windows": bad["windows"][0]["end"] -= 1
        elif change == "phrase_shape": bad["phrases"][0]["end"] -= 1
        elif change == "frozen_prefix": bad["phrases"][0]["level"] = 0
        elif change == "foreign_assignment": bad["targets"][1]["human"] = False
        elif change == "level_without_variant": bad["phrases"][-1]["level"] = 1
        else: bad["level"] = 2
        refuse(validate_game_plan, bad, contract)
    for change in ("missing_level", "initial_plan", "edge_total", "edge_ceiling", "missing_count", "unknown_field"):
        bad = copy.deepcopy(variants)
        if change == "missing_level": bad["plans_hex"].pop()
        elif change == "initial_plan": bad["plans_hex"][1] = bad["plans_hex"][0]
        elif change == "edge_total": bad["program_edges"][0][1] += 2
        elif change == "edge_ceiling": bad["program_edges"][0][0] += 2
        elif change == "missing_count": bad["program_edges"][0].pop()
        else: bad["native_accepted"] = True
        refuse(plan_contract, encoded(bad), binding, context)
    bad_context = dict(context, assignment=[True] * 9)
    refuse(plan_contract, encoded(variants), binding, bad_context)
    bad_binding = dict(binding, maximum_expected_attacks=9)
    refuse(plan_contract, encoded(variants), bad_binding, context)
    for at, replacement in ((3, b"1"), (8, bytes(8)), (8 + 24, struct.pack("<H", 401)),
                            (8 + 31, b"\x00"), (8 + 44 + 36 * 2, b"\x1f"),
                            (308 + 60, b"X"), (len(payload) - 33, b"\xff")):
        bad = bytearray(payload)
        bad[at:at + len(replacement)] = replacement
        bad[-32:] = hashlib.sha256(bad[:-32]).digest()
        different = dict(binding, binding=bad[-32:].hex())
        refuse(payload_contract, bytes(bad), different)
    for field in ("source", "project", "input"):
        bad = copy.deepcopy(binding)
        bad["context"][field] = "ab" * 32
        refuse(payload_contract, payload, bad)
    pitch = 1 << (60 - 36)
    observed = [raw_progress(test_frame(4, test_observation(binding, -100,
                    cue=(1, 0, 8, pitch, 22050, 26460), sequence=1)), binding),
                raw_progress(test_frame(4, test_observation(binding, 188000,
                    score=dict(points=0, combo=0, best_combo=0, results=[0, 0, 0, 7, 0]),
                    expected=7, cue=(4, 7, 7, 0, 0, 0), sequence=2)), binding)]
    cues = verify_child_cues(observed, lowered, contract)
    require(cues["allowed_expected_and_onset_totals"] == [(7, 7), (8, 8)], "mixed future totals control")
    for field, replacement in (("cue_pitches", pitch | 1), ("cue_onset", 22051),
                                ("cue_end", 26461), ("cue_ordinal", 1), ("cue_kind", 0),
                                ("expected_attacks", 7), ("cue_total", 9)):
        bad = copy.deepcopy(observed)
        bad[0][field] = replacement
        refuse(verify_child_cues, bad, lowered, contract)
    return dict(passed=True, source_context_binding=True, exact_mixed_variants=True,
                actual_child_cue_controls=True, negative_controls=rejected)


def adaptive_cancel_self_test():
    """Synthetic cross-record refusal controls, never a native cancellation."""
    detail = decode_detail((ROOT / SELF_FIXTURE).read_bytes())
    detail["snapshot"]["plan"].update(mode=5, virtual_keys=True)
    binding = raw_binding(test_binding(detail, adaptive=True))
    initial = binding["expected_attacks"]
    require(initial > 2, "partial cancellation control needs unresolved Human attacks")
    score = dict(points=0, combo=0, best_combo=0, results=[0, 0, 0, 1, 0])
    first = test_frame(4, test_observation(binding, -100, sequence=1))
    changed = test_frame(4, test_observation(binding, 40000, score=score, expected=initial - 1,
                                            sequence=2, horizon=187430))
    observed = progress_stream(first + changed, binding)
    final = dict(observed[-1], sequence=3, musical_frame=40020, admitted_horizon=187450,
                 cause="Cancelled", completed=False, program_clean=True, lease_clean=True,
                 storage_error=False, output_possible=0, failure=False, deadline_failed=False,
                 detail_captured=True, detail_available=True, review_mode=5, review_plan_sha256="ab" * 32,
                 scheduler_delivered=3, scheduler_processed=3, scheduler_total=binding["program_edges"] + 2)
    timing = dict(replacements=1)
    edges = [(30, 1), (30, 0), (16, 1), (16, 0)]
    # An isolated synthetic edge-projection control, not a saved/native take.
    targets = [dict(id=i+1, pitch=36 if i % 2 == 0 else 60, human=False,
                    start=0 if i == 0 else 40000 + (i - 1) * 20000,
                    end=10000 if i == 0 else 50000 + (i - 1) * 20000) for i in range(9)]
    plan = dict(speed=100, targets=targets, mapping=list(range(len(targets))))
    args = (changed, binding, observed, final, timing, edges, plan)
    positive = adaptive_cancel_observation(*args)
    require(positive["resolved_human"] == positive["cleanup_edges"] == 1
            and positive["remaining_human"] == initial - 2, "adaptive partial cross-record control")
    rejected = 0

    def refuse(values):
        nonlocal rejected
        try:
            adaptive_cancel_observation(*values)
        except (ValueError, UnicodeError, struct.error, KeyError, IndexError, TypeError):
            rejected += 1
        else:
            raise AssertionError("forged adaptive partial cancellation accepted")

    for raw in (b"", changed[:-1], changed + changed, first):
        refuse((raw, *args[1:]))
    for rows in ([], [observed[-1]], list(reversed(observed)), [*observed, observed[-1]]):
        refuse((changed, binding, rows, *args[3:]))
    for field, value in (("adaptive", False), ("initial_plan_sha256", final["review_plan_sha256"]),
                         ("expected_attacks", initial - 1), ("source_duration_frames", 40020),
                         ("program_edges", final["scheduler_total"])):
        refuse((changed, dict(binding, **{field: value}), *args[2:]))
    for field, value in (("cause", "Completed"), ("completed", True), ("program_clean", False),
                         ("lease_clean", False), ("storage_error", True), ("output_possible", 1),
                         ("failure", True), ("deadline_failed", True), ("detail_captured", False),
                         ("detail_available", False), ("review_mode", 4),
                         ("review_plan_sha256", binding["initial_plan_sha256"]),
                         ("expected_attacks", initial), ("score_miss", 2),
                         ("sequence", 2), ("musical_frame", 39999),
                         ("musical_frame", binding["source_duration_frames"]), ("admitted_horizon", 187429),
                         ("scheduler_delivered", 0), ("scheduler_processed", 2),
                         ("scheduler_total", 3), ("scheduler_total", binding["program_edges"])):
        refuse((*args[:3], dict(final, **{field: value}), *args[4:]))
    wrong_score = copy.deepcopy(final)
    wrong_score["score"]["results"][3] = 2
    refuse((*args[:3], wrong_score, *args[4:]))
    refuse((*args[:4], dict(replacements=0), edges, plan))
    for actual in ([], edges[:2], edges[:3], [*edges, (30, 1)],
                   [*edges[:3], (30, 0)], [*edges[:3], (16, 1)],
                   [(30, 1), (30, 1), (16, 1), (16, 0)],
                   [(16 if code == 30 else 30, down) for code, down in edges]):
        refuse((*args[:5], actual, plan))
    bad = copy.deepcopy(plan)
    bad["targets"][0]["pitch"] = 60
    refuse((*args[:6], bad))
    bad = copy.deepcopy(plan)
    bad["mapping"][0] = 1
    refuse((*args[:6], bad))
    bad = copy.deepcopy(binding)
    bad["layout"][36] = (30, 1)
    refuse((changed, bad, *args[2:]))
    return dict(passed=True, negative_controls=rejected, synthetic_only=True,
                current_native_case_requires_actual_changed_child_progress=True)


def self_test():
    """Current version admission plus explicitly historical format controls."""
    binding_raw = test_binding()
    binding = raw_binding(binding_raw)
    sample = test_final(binding)
    require(raw_final(sample, binding)["completed"] is True, "positive G9F4 final reader fixture")
    rejected = []

    def refuse(label, function, *args):
        try:
            function(*args)
        except (ValueError, UnicodeError, struct.error):
            rejected.append(label)
        else:
            raise AssertionError("invalid G9F4 control accepted: " + label)

    corruptions = (("historical_v3", 3, b"3"), ("wrong_type", 8, b"\x04"),
        ("reserved_header", 9, b"\x01"), ("generation", 16, bytes(8)),
        ("different_document", 24, struct.pack("<Q", 78)), ("different_binding", 32, bytes(32)),
        ("sequence", 64, bytes(8)), ("absent_scored_clock", 72, struct.pack("<q", -(1 << 63))),
        ("negative_clock_bound", 72, struct.pack("<q", -MAX_PREROLL - 1)),
        ("terminal_before_end", 72, struct.pack("<q", 251413)), ("unearned_points", 80, struct.pack("<q", 1)),
        ("unresolved_human", 116, bytes(4)), ("zero_expected", 124, bytes(4)),
        ("fixed_expected_changed", 124, struct.pack("<I", 2)),
        ("horizon_past_source", 128, struct.pack("<Q", 251415)), ("unknown_cue", 136, b"\x06"),
        ("cue_reserved", 137, b"\x01"), ("absent_cue_fields", 140, b"\x01"),
        ("epoch", 172, bytes(8)), ("invalid_cause", 180, b"\x00"),
        ("completion_downgrade", 181, b"\x00"), ("unclean_completed_lease", 182, b"\x00"),
        ("final_reserved", 186, b"\x01"), ("unmapped_remaining", 188, struct.pack("<Q", 1)),
        ("fixed_total_changed", 196, struct.pack("<Q", 18)),
        ("processed_exceeds", 204, struct.pack("<Q", 17)),
        ("delivered_exceeds", 212, struct.pack("<Q", 17)),
        ("skipped", 220, struct.pack("<Q", 1)), ("restored", 228, struct.pack("<Q", 1)),
        ("oversized_review", 248, struct.pack("<I", MAX_REVIEW + 1)))
    for label, at, replacement in corruptions:
        bad = bytearray(sample)
        bad[at:at + len(replacement)] = replacement
        refuse(label, raw_final, bad, binding)
    for end in range(len(sample)):
        refuse("truncated_final_" + str(end), raw_final, sample[:end], binding)
    for end in range(len(binding_raw)):
        refuse("truncated_binding_" + str(end), raw_binding, binding_raw[:end])
    for label, at, replacement in (("empty_target", 24, bytes(8)), ("mapping_modifier", 16 + 24 + 36 * 2 + 1, b"\x02"),
        ("empty_source", 16 + 312, bytes(32)), ("unknown_policy", 16 + 450, b"\x02"),
        ("fixed_adaptive_bound", 16 + 484, struct.pack("<I", 2))):
        bad = bytearray(binding_raw)
        bad[at:at + len(replacement)] = replacement
        refuse(label, raw_binding, bad)
    cue_controls = ((None, None), (-100, (1, 0, 1, 1, 22050, 26460)),
                    (23000, (2, 0, 1, 1, 22050, 26460)), (1000, (3, 0, 1, 1, 22050, 26460)),
                    (27000, (4, 1, 1, 0, 0, 0)), (251414, (5, 1, 1, 0, 0, 0)))
    for frame, cue in cue_controls:
        raw_progress(test_frame(4, test_observation(binding, frame, cue=cue)), binding)
    for label, frame, cue in (("current_in_future", 1000, (2, 0, 1, 1, 22050, 26460)),
        ("upcoming_in_past", 23000, (3, 0, 1, 1, 22050, 26460)),
        ("preroll_after_start", 1, (1, 0, 1, 1, 22050, 26460)),
        ("invalid_pitch", -1, (1, 0, 1, 1 << 61, 22050, 26460)),
        ("invented_onset_count", -1, (1, 0, 2, 1, 22050, 26460)),
        ("rest_with_pitch", 1000, (4, 0, 1, 1, 0, 0)),
        ("completed_early", 251413, (5, 1, 1, 0, 0, 0))):
        refuse(label, raw_progress, test_frame(4, test_observation(binding, frame, cue=cue)), binding)
    adaptive_binding = raw_binding(test_binding(adaptive=True))
    refuse("beyond_adaptive_horizon", raw_progress,
           test_frame(4, test_observation(adaptive_binding, 0, horizon=MAX_ADMITTED_AHEAD + 1)), adaptive_binding)
    refuse("cue_not_yet_admitted", raw_progress, test_frame(4, test_observation(adaptive_binding, -1,
           horizon=22050, cue=(1, 0, 1, 1, 22050, 26460))), adaptive_binding)
    first = test_frame(4, test_observation(binding, -100, sequence=1))
    second = test_frame(4, test_observation(binding, 100, sequence=2))
    require(len(progress_stream(first + second, binding)) == 2, "current progress stream fixture")
    for label, raw in (("repeated_sequence", first + first), ("rewound_sequence", second + first),
                       ("truncated_stream", first + second[:-1]), ("final_as_progress", first + sample)):
        refuse(label, progress_stream, raw, binding)
    legacy = (ROOT / SELF_FIXTURE).read_bytes()
    journals = []
    for adaptive in (False, True):
        detail = decode_detail(legacy)
        detail["snapshot"]["plan"].update(mode=5 if adaptive else 4, virtual_keys=True)
        if adaptive:
            detail["snapshot"]["plan"]["phrases"] = [dict(start=0, end=4, level=1), dict(start=4, end=9, level=0)]
        from test_attempt_review_game_formats import signed_fixture
        for signed in (False, True):
            value = signed_fixture(5 if adaptive else 4) if signed else detail
            bound = raw_binding(test_binding(value, adaptive))
            packet = test_final(bound, value)
            accepted = raw_final(packet, bound)
            require(accepted["review_mode"] == (5 if adaptive else 4)
                    and accepted["musical_frame"] == (-220 if signed else value["snapshot"]["reached_frame"]),
                    "current signed/unsigned game review fixture")
            journals.append(dict(mode=accepted["review_mode"], signed=signed,
                                 sha256=accepted["review_sha256"]))
            for field in ("source", "project", "input"):
                bad = copy.deepcopy(value)
                bad["context"][field] = bytes((19,)) * 32
                refuse("changed_context_" + field, raw_final,
                       test_final(bound, value, encode_test_detail(bad)), bound)
            bad = copy.deepcopy(value)
            bad["snapshot"]["plan"]["mode"] = 4 if adaptive else 5
            refuse("changed_game_mode", raw_final, test_final(bound, value, encode_test_detail(bad)), bound)
            review = encode_test_detail(value)
            payload = (b"PNREVIEW3" if adaptive else b"PNREVIEW4") + review[9:-32]
            refuse("rehash_game_version", raw_final,
                   test_final(bound, value, payload + hashlib.sha256(payload).digest()), bound)
            bad = bytearray(packet)
            bad[182] = 0
            refuse("detail_before_durable_cleanup", raw_final, bad, bound)
            for end in range(len(packet)):
                refuse("truncated_detailed_" + str(end), raw_final, packet[:end], bound)
    historical = historical_v3_self_test()
    return dict(protocol="G9F4", current_candidate=True, passed=True, valid_journals=journals,
                valid_cue_positions=len(cue_controls), negatives_rejected=len(rejected),
                child_timing=timing_reader_self_test(),
                exact_source_and_variants=contract_self_test(),
                adaptive_partial=adaptive_cancel_self_test(),
                historical_v3=dict(scope="historical-only; never current-candidate admission", **historical))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--native", action="store_true")
    parser.add_argument("--self-test-only", action="store_true")
    args = parser.parse_args()
    reader_tests = self_test()
    if args.self_test_only:
        print("G9F4_READER_PASS", json.dumps(reader_tests, sort_keys=True))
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
    paths += sorted((ROOT / "rust/crates/neon/src/session/attempt_review").rglob("*.rs"))
    paths += [ROOT / "rust/crates/neon/src/main.rs", ROOT / "rust/crates/neon/src/acapella.rs",
              ROOT / "rust/crates/neon/src/keys.rs", ROOT / "rust/crates/neon/src/lib.rs",
              ROOT / "rust/crates/neon/src/session/attempt_review.rs",
              ROOT / "rust/baseline/tools/attempt_review_receipt.py", Path(__file__),
              ROOT / "rust/baseline/tools/test_attempt_review_game_formats.py",
              ROOT / "rust/baseline/tools/accessibility_receipt.py",
              ROOT / "rust/baseline/tools/appearance_receipt.py",
              ROOT / "rust/baseline/tools/browser_receipt.py",
              ROOT / "rust/baseline/tools/midi_output_receipt.py",
              ROOT / "rust/scripts/check_performance_import.py", ROOT / SELF_FIXTURE,
              ROOT / "rust/fixtures/p09/assist-adaptive-exercise.mid",
              ROOT / ".github/workflows/pianino-game-assist-supervisor.yml"]
    before = {str(path.relative_to(ROOT)): digest(path) for path in paths}
    evidence = dict(schema="pianino.game-performance-helper.v4", protocol="G9F4", source_commit=args.commit,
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
            timer = run([*base, TIMER, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"],
                        "timer.log", {TIMER})
            evidence["timer_observation"] = timer_observation(timer)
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
                          ("--game-performance-owner-v3",),
                          ("--game-performance-owner-v4", "unexpected"),
                          ("--game-performance-owner-v4", "--game-input-owner-v1")):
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
