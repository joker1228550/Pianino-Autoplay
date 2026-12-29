"""Fresh context-feature/source-decision diagnostics, never release approval.

One native inference retains the ordinary baseline and a separately decoded
instrument candidate. The reference still transcribes the complete WAV in an
independent process. A successful measurement is distinct from either strict
quality gate, and local features are never described as whole-source features.
"""
from collections import Counter
import argparse
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import time
import wave

import dettato_eval as ev

SCHEMA = "pianino-dettato-instrument-scope-evaluation-v1"
SCOPE = "context-features/source-decision-v1"
MIXED_SCOPE = "context-features/source-clock-decision-v2"
LOCAL_SCOPE = "context-features/local-partition-owner-v1"
LOCAL_ARCHIVE_SCOPE = "context-features/local-partition-owner-lossless-v1"
LOCAL_ARCHIVE_ROUTE = "candidate-only-fifo-lanes-v1"
LOCAL_PROGRAMS = frozenset([0,4,6,7,46,8,9,10,11,12,13,14,15,108,112,114,16,19,20,21,22,24,26,104,105,106,107,32,33,38,40,41,42,44,50,52,54,56,57,58,60,61,62,64,65,66,67,68,69,70,71,109,111,72,73,74,75,76,77,78,79,55,80,88,96,47,113,115,116,117,118,119,120])
COHORT = {
    "three-segments-22k": (
        "c8c5bb677b9518a5e64d667e99e24532dc565227e92e33ebb58fbf1ed5f20733", 738675),
    "disjoint-timbres-22k": (
        "ff3fdb2985280f355f38e9621dd2a616a6a9a3672d7971e2d0069bee15783bb2", 463050),
    "dual-timbres-22k": (
        "e09fd7c5ce2df647ac14c302ee557af74081dfc3129bebdd4f8a2d95899baba7", 463050),
}
TRUTH_IDENTITIES = {
    "three-segments-22k": "d0fa4a151c89c618fad4e13ac4a5570642c8fbc57a83051e0d542c99bef4acb8",
    "disjoint-timbres-22k": "eff6f435e7c4ce6b437f407e25c5f94c06a2fa1c1a9cff57c88200f31f0709f8",
    "dual-timbres-22k": "aa922efacc379a3f81bb1f910a6f8e3c2b001e015b65ddaff4abb3299d5240f3",
}
ORDINARY_CONTROL = "dual-timbres-22k"
MAX_RECEIPT = 8 * 1024 * 1024
LIMITS = dict(seconds=128, contexts=8, captured_rows=16384, owned_notes=8192,
              window_visits=32768, trace_rows=65536, capture_bytes=64 * 1024 * 1024)
DECODER = dict(ev.dettato_context_parity.DECODE_DEFAULTS, protect_distinct=False)
REFUSALS = frozenset((
    "trace-row-limit", "capture-allocation",
    "lineage-not-bijective", "missing-context", "context-limit", "mixed-tuning-ratios",
    "capture-limit", "owned-note-limit", "incompatible-context-predictions",
    "invalid-projected-time", "invalid-prediction", "invalid-window",
    "noncontiguous-window-owners", "window-visit-limit", "uncovered-owned-note",
    "decoder-refused", "invalid-instrument", "invalid-ratio",
    "owner-outside-core", "local-lineage-refused", "candidate-output-limit",
    "midi-pairing-ambiguity",
))


def require(value, message):
    ev.require(value, message)


def keys(value, fields, label):
    require(isinstance(value, dict) and set(value) == set(fields), "Invalid " + label + " fields")


def integer(value, low, high, label):
    require(type(value) is int and low <= value <= high, "Invalid " + label)
    return value


def clean_environment(source):
    # Unknown future experiments are also excluded. Only these diagnostic
    # switches are introduced; ordinary and scope processes use the same map.
    result = {k: v for k, v in source.items() if not k.startswith("PIANINO_DETTATO_")}
    result.update(PYTHONDONTWRITEBYTECODE="1", HF_HUB_OFFLINE="1",
                  OMP_NUM_THREADS="2", MKL_NUM_THREADS="2", OPENBLAS_NUM_THREADS="2",
                  PIANINO_DETTATO_LAYER_PROFILE="1")
    return result


def environment_binding(env):
    return {key: env[key] for key in sorted(env)
            if key in ("PYTHONDONTWRITEBYTECODE", "HF_HUB_OFFLINE", "OMP_NUM_THREADS",
                       "MKL_NUM_THREADS", "OPENBLAS_NUM_THREADS")
            or key.startswith("PIANINO_DETTATO_")}


def configuration_binding(diagnostic):
    value = {field: diagnostic.get(field) for field, _ in ev.EXACT_SWITCHES.values()}
    require(all(v is not None for v in value.values()) and value["dense_kernel"] in ("wide", "split"),
            "Incomplete native CPU configuration")
    value.update(kernel_mode=diagnostic["kernel_mode"], wide_median_ns=diagnostic["wide_median_ns"],
                 split_median_ns=diagnostic["split_median_ns"])
    return value


def strict_scores(reference, notes):
    """The existing full-composition thresholds, without a new tolerance."""
    pitch = ev.compare(reference, notes)
    program = ev.compare(reference, notes, True)
    return dict(pitch=pitch, program=program,
                passed=pitch["onset_f1"] >= .95 and pitch["offset_f1"] >= .90
                and program["onset_f1"] >= .90)


def event_key(note, program=False):
    value = (note["drum"], note["pitch"], round(note["on"] * 9600),
             round(note["off"] * 9600), note["velocity"])
    return value + (note["program"],) if program else value


def compare_candidate(case, baseline, candidate, reference):
    # Both lists come from actual canonical SMF bytes. Timing identity is on
    # the writer's integer tick clock, never an onset matching tolerance.
    require(Counter(event_key(n) for n in baseline) == Counter(event_key(n) for n in candidate),
            "Instrument scope changed pitch, timing, velocity or event multiplicity")
    require(Counter(event_key(n, True) for n in baseline if n["drum"])
            == Counter(event_key(n, True) for n in candidate if n["drum"]),
            "Instrument scope changed drum events")
    return dict(identity_exact=True, drum_events_exact=True,
                upstream=ev.instrument_candidate_metrics(baseline, candidate, reference),
                annotation_partition=ev.program_partition_metrics(case["truth"], baseline, candidate),
                upstream_partition=ev.program_partition_metrics(reference, baseline, candidate),
                source_instrument_quality=ev.source_instrument_quality(case, candidate, reference),
                strict=strict_scores(reference, candidate))


def parse_json(text):
    def nonfinite(value):
        raise ValueError("Nonfinite JSON number: " + value)
    def finite_float(value):
        parsed = float(value)
        require(math.isfinite(parsed), "Nonfinite JSON number: " + value)
        return parsed
    def unique(pairs):
        result = {}
        for name, value in pairs:
            require(name not in result, "Duplicate JSON key: " + name)
            result[name] = value
        return result
    return json.loads(text, parse_constant=nonfinite, parse_float=finite_float, object_pairs_hook=unique)


def read_json(path, limit=MAX_RECEIPT):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= limit,
            "Missing or oversized scope evidence")
    return parse_json(path.read_text(encoding="utf-8"))


def scope_receipt(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 32 * 1024 * 1024,
            "Missing or oversized native scope log")
    receipts = []
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            if not line.startswith("{"):
                continue
            require(len(line) <= MAX_RECEIPT, "Oversized native JSON receipt")
            row = parse_json(line)
            if isinstance(row, dict) and "instrument_scope" in row:
                receipts.append(row)
    require(len(receipts) == 1, "Expected exactly one native source-decision receipt")
    return receipts[0]


def ratio_value(value):
    require(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{16}", value), "Invalid tuning ratio bits")
    ratio = struct.unpack(">d", bytes.fromhex(value))[0]
    require(math.isfinite(ratio) and .9 <= ratio <= 1.1, "Invalid captured tuning ratio")
    return ratio


def same_constants(actual, expected, label):
    keys(actual, expected, label)
    for key, value in expected.items():
        if type(value) is float:
            require(type(actual[key]) in (int, float) and math.isfinite(actual[key]) and actual[key] == value,
                    label + " changed " + key)
        else:
            require(type(actual[key]) is type(value) and actual[key] == value, label + " changed " + key)


def fifo_route_counts(notes):
    """Independent minimum ordered-release lane count by program."""
    groups = {}
    for note in notes:
        key = (note["drum"], note["program"], note["pitch"])
        groups.setdefault(key, []).append((round(note["on"] * 9600), note["velocity"],
                                          round(note["off"] * 9600)))
    result = Counter()
    for (drum, program, _), rows in groups.items():
        ends = []
        for _, _, end in sorted(rows):
            valid = [i for i, last in enumerate(ends) if last <= end]
            if valid:
                ends[max(valid, key=lambda i: ends[i])] = end
            else:
                ends.append(end)
        result[drum, program] = max(result[drum, program], len(ends))
    return result


def validate_scope(row, baseline_bytes, frames, rate, diagnostic, *, local_owner=False,
                   local_archive=False):
    """Independent geometry/lineage/window checks against the actual SMF.

    Capture byte counts are bounded native observations, not reconstructed
    allocation sizes or process RSS. The retained feature tensors themselves
    are not exported, and this reader does not claim to verify their values.
    """
    require(type(local_archive) is bool and (not local_archive or local_owner),
            "Archive validation requires explicit local owner mode")
    fields = ("instrument_scope", "status", "reason", "feature_scope", "decision_scope",
              "source_rate", "source_frames", "source_decisions", "ratio_bits", "decoder_config",
              "limits", "retained", "contexts", "lineage", "windows", "stitch", "changed_notes",
              "drum_notes", "identity_preserved", "midi_hex")
    mixed = isinstance(row, dict) and (row.get("instrument_scope") == MIXED_SCOPE
                                       or (local_owner and "base_window_seconds" in row))
    local_fields = ("local_policy", "local_owner_programs") if local_owner else ()
    archive_fields = ("archive_route",) if local_archive else ()
    keys(row, fields + local_fields + archive_fields + (("base_window_seconds",) if mixed else ()),
         "instrument scope")
    allowed_schema = (LOCAL_ARCHIVE_SCOPE,) if local_archive else (LOCAL_SCOPE,) if local_owner else (SCOPE, MIXED_SCOPE)
    if local_archive:
        require(row["archive_route"] == LOCAL_ARCHIVE_ROUTE, "Unknown archive route")
    require(row["instrument_scope"] in allowed_schema and row["feature_scope"] == "context"
            and row["decision_scope"] == ("local-owner" if local_owner else "source"),
            "Instrument scope claims different feature/decision provenance")
    if local_owner:
        require(row["local_policy"] == "distinct-evidence-v1"
                and isinstance(row["local_owner_programs"], list),
                "Unknown local partition policy or labels")
    require(row["status"] in ("candidate", "refused"), "Unknown instrument-scope status")
    # Empty ordinary output has exit 3 and no SMF. It cannot become a
    # successful nonempty-baseline measurement by supplying a refusal row.
    require(row["reason"] != "no-result", "Empty no-result is not a completed nonempty-MIDI measurement")
    integer(row["source_rate"], 8000, 192000, "source rate")
    # Known source/probe preflight failures do not run inference or publish a
    # baseline; only dynamic candidate refusals can reach this CLI receipt.
    integer(row["source_frames"], 1, LIMITS["seconds"] * rate, "source frames")
    require(row["source_rate"] == rate and row["source_frames"] == frames, "Scope source clock differs")
    same_constants(row["limits"], LIMITS, "scope limits")
    same_constants(row["decoder_config"], DECODER, "original decoder")
    integer(row["source_decisions"], 0, LIMITS["contexts"] if local_owner else 1, "source decision count")
    baseline = ev.inspect_native_smf(baseline_bytes, frames / rate)["notes"]
    ev.validate_source_geometry(diagnostic, frames, rate, len(baseline))
    integer(row["drum_notes"], 0, len(baseline), "drum count")
    require(row["drum_notes"] == sum(n["drum"] for n in baseline), "Scope drum count differs from MIDI")
    integer(row["changed_notes"], 0, len(baseline), "changed note count")
    retained = row["retained"]
    keys(retained, ("contexts", "captured_rows", "windows", "window_visits", "capture_bytes",
                    "decoder_rows", "decoder_windows", "decoder_window_visits"), "retained capture")
    for key, maximum in (("contexts", LIMITS["contexts"]), ("captured_rows", LIMITS["captured_rows"]),
                         ("windows", LIMITS["window_visits"]), ("window_visits", LIMITS["window_visits"]),
                         ("capture_bytes", LIMITS["capture_bytes"]), ("decoder_rows", LIMITS["owned_notes"]),
                         ("decoder_windows", LIMITS["window_visits"]),
                         ("decoder_window_visits", LIMITS["window_visits"])):
        integer(retained[key], 0, maximum, "retained " + key)
    require(retained["windows"] <= retained["window_visits"]
            and retained["decoder_windows"] <= retained["decoder_window_visits"], "Invalid window visit accounting")
    stitch = row["stitch"]
    keys(stitch, ("raw_rows", "created", "duplicates", "continuations", "dropped"), "stitch lineage")
    for key in stitch:
        integer(stitch[key], 0, 200000 * len(diagnostic["segment_receipts"]), "stitch " + key)
    require(stitch["created"] == len(baseline)
            and stitch["raw_rows"] == stitch["created"] + stitch["duplicates"] + stitch["dropped"]
            and stitch["continuations"] <= stitch["dropped"]
            and stitch["duplicates"] == diagnostic["stitch_receipt"]["duplicates"]
            and stitch["continuations"] == diagnostic["stitch_receipt"]["continuations"],
            "Scope stitch accounting differs from the baseline")
    require(isinstance(row["contexts"], list) and len(row["contexts"]) == retained["contexts"]
            and isinstance(row["lineage"], list) and isinstance(row["windows"], list),
            "Invalid context/lineage/window collections")
    if row["status"] == "refused":
        refusals = REFUSALS | ({"local-partition-refused", "local-ambiguous-owner"} if local_owner else set())
        if local_archive:
            refusals = refusals | {"lossless-archive-not-needed"}
        require(isinstance(row["reason"], str) and row["reason"] in refusals and row["midi_hex"] is None
                and row["identity_preserved"] is False and row["changed_notes"] == 0,
                "Refused scope supplied a candidate or omitted its reason")
        # A refusal before projection deliberately releases its partial
        # capture. Counters may describe that discarded capture; no tensors,
        # owner map or candidate are invented for it.
        if not row["contexts"]:
            require(row["source_decisions"] == 0 and row["ratio_bits"] is None
                    and not row["lineage"] and not row["windows"]
                    and retained["decoder_rows"] == retained["decoder_windows"]
                        == retained["decoder_window_visits"] == 0,
                    "Pre-projection refusal retains an unexplained decision")
            require(not mixed, "Early refusal cannot claim a mixed-clock projection")
            require(not local_owner or row["local_owner_programs"] == [], "Early refusal invented local labels")
            return dict(row), None, None
    else:
        require(row["reason"] is None and row["source_decisions"] == (len(row["contexts"]) if local_owner else 1)
                and row["identity_preserved"] is True and frames <= LIMITS["seconds"] * rate
                and stitch["raw_rows"] <= LIMITS["trace_rows"], "Invalid candidate decision or bound")

    ratio = ratio_value(row["ratio_bits"])
    base_seconds = row.get("base_window_seconds")
    if mixed:
        require(row["ratio_bits"] == "3ff0000000000000"
                and type(base_seconds) in (int, float) and 1 <= base_seconds <= 24,
                "Invalid mixed physical source clock")
    geometry = ev.source_geometry(frames, rate)
    require(len(row["contexts"]) == len(geometry), "Incomplete captured context geometry")
    for i, (context, expected) in enumerate(zip(row["contexts"], geometry)):
        keys(context, ("segment", "core", "context", "ratio_bits", "rows", "windows"), "captured context")
        require(type(context["segment"]) is int and context["segment"] == i
                and context["core"] == expected["core"] and context["context"] == expected["context"]
                and all(type(v) is int for k in ("core", "context") for v in context[k]),
                "Captured context source geometry differs")
        ratio_value(context["ratio_bits"])
        require(mixed or context["ratio_bits"] == row["ratio_bits"], "Context tuning ratios differ")
        integer(context["rows"], 0, LIMITS["captured_rows"], "context rows")
        integer(context["windows"], 0, LIMITS["window_visits"], "context windows")
    require(not mixed or len({c["ratio_bits"] for c in row["contexts"]}) > 1,
            "Mixed clock requires distinct tuning ratios")
    require(sum(c["rows"] for c in row["contexts"]) == retained["captured_rows"]
            and sum(c["windows"] for c in row["contexts"]) == retained["windows"],
            "Captured context counters do not account for the retained data")
    if local_owner:
        local = row["local_owner_programs"]
        if row["status"] == "candidate" or local:
            require(len(local) == len(row["contexts"])
                    and all(isinstance(labels, list) and len(labels) == c["rows"]
                            and all(type(v) is int and v in LOCAL_PROGRAMS for v in labels)
                            for labels, c in zip(local, row["contexts"])),
                    "Incomplete or noncanonical local partition labels")
    require(len(row["lineage"]) == len(baseline) and retained["capture_bytes"] > 0,
            "Missing final-event lineage or retained capture")
    origins, context_rows, lineage_baseline, lineage_candidate, pitched = set(), set(), [], [], []
    for event, link in enumerate(row["lineage"]):
        keys(link, ("event", "segment", "track", "row", "context_row", "onset", "offset", "pitch",
                    "velocity", "drum", "baseline_program", "candidate_program"), "event lineage")
        require(type(link["event"]) is int and link["event"] == event, "Lineage IDs are not complete and ordered")
        segment = integer(link["segment"], 0, len(geometry) - 1, "lineage segment")
        integer(link["track"], 0, 128, "lineage track")
        integer(link["row"], 0, 199999, "lineage row")
        origin = (segment, link["track"], link["row"])
        require(origin not in origins, "Duplicate original event owner")
        origins.add(origin)
        integer(link["pitch"], 0, 127, "lineage pitch")
        integer(link["velocity"], 1, 127, "lineage velocity")
        integer(link["baseline_program"], 0, 127, "baseline program")
        integer(link["candidate_program"], 0, 127, "candidate program")
        require(type(link["drum"]) is bool and all(type(link[k]) in (int, float) and math.isfinite(link[k])
                for k in ("onset", "offset")), "Invalid lineage event values")
        left, right = geometry[segment]["core"]
        require(left / rate <= link["onset"] < right / rate
                and link["onset"] < link["offset"] <= frames / rate
                and round(link["onset"] * 9600) < round(link["offset"] * 9600),
                "Event lies outside its source owner or duration")
        if link["drum"]:
            require(link["context_row"] is None
                    and link["candidate_program"] == link["baseline_program"] == 0,
                    "Scope relabeled a drum or assigned it a pitched prediction")
        else:
            index = integer(link["context_row"], 0, row["contexts"][segment]["rows"] - 1,
                            "owned context prediction row")
            require((segment, index) not in context_rows, "One context prediction owns multiple final events")
            context_rows.add((segment, index))
            pitched.append(event)
            if local_owner and row["status"] == "candidate":
                require(link["candidate_program"] == row["local_owner_programs"][segment][index],
                        "Candidate label differs from the original local owner row")
        value = ev.note(link["onset"], link["offset"], link["pitch"], link["baseline_program"],
                        link["drum"], link["velocity"])
        lineage_baseline.append(value)
        lineage_candidate.append(dict(value, program=link["candidate_program"]))
    require(Counter(event_key(n, True) for n in lineage_baseline)
            == Counter(event_key(n, True) for n in baseline), "Lineage does not describe the actual baseline MIDI")
    require(retained["decoder_rows"] == len(pitched) and len(pitched) <= LIMITS["owned_notes"],
            "Projected prediction row count differs from owned pitched events")
    selected = sorted(pitched, key=lambda i: (row["lineage"][i]["onset"] / ratio,
                      row["lineage"][i]["pitch"], row["lineage"][i]["segment"],
                      row["lineage"][i]["context_row"]))
    decoder_ids = {event: i for i, event in enumerate(selected)}
    covered, visits, per_context = set(), 0, Counter()
    for window in row["windows"]:
        keys(window, ("segment", "origin", "events", "local_origin", "seconds") if mixed
             else ("segment", "origin", "events"), "projected window")
        segment = integer(window["segment"], 0, len(geometry) - 1, "window segment")
        origin = window["origin"]
        require(type(origin) in (int, float) and math.isfinite(origin), "Invalid projected window source origin")
        if mixed:
            local, duration = window["local_origin"], window["seconds"]
            local_ratio = ratio_value(row["contexts"][segment]["ratio_bits"])
            require(type(local) in (int, float) and 0 <= local <= 25.021
                    and type(duration) in (int, float) and math.isfinite(duration)
                    and origin == geometry[segment]["context"][0] / rate + local * local_ratio
                    and duration == base_seconds * local_ratio,
                    "Invalid mixed window clock")
        else:
            require(geometry[segment]["context"][0] / rate / ratio <= origin
                    <= geometry[segment]["context"][0] / rate / ratio + 25.021,
                    "Invalid projected window source origin")
        events = window["events"]
        require(isinstance(events, list) and 1 <= len(events) <= 4096
                and all(type(e) is int and e in decoder_ids and row["lineage"][e]["segment"] == segment
                        for e in events), "Window contains a foreign or nonpitched owner")
        ids = [decoder_ids[e] for e in events]
        require(ids == list(range(ids[0], ids[0] + len(ids))), "Window owners are not contiguous decoder rows")
        covered.update(events)
        visits += len(events)
        per_context[segment] += 1
    require(covered == set(pitched) and visits == retained["decoder_window_visits"]
            and len(row["windows"]) == retained["decoder_windows"]
            and len(row["windows"]) <= retained["windows"] and visits <= retained["window_visits"]
            and all(per_context[i] <= c["windows"] for i, c in enumerate(row["contexts"])),
            "Projected windows do not cover owned predictions exactly as counted")
    changed = sum(a["program"] != b["program"] for a, b in zip(lineage_baseline, lineage_candidate))
    require(changed == row["changed_notes"], "Changed-note count differs from the event lineage")
    if row["status"] == "refused":
        require(row["source_decisions"] == (len(row["contexts"]) if local_owner else 1)
                and changed == 0, "Post-projection refusal changed programs")
        return dict(row), None, None
    encoded = row["midi_hex"]
    require(isinstance(encoded, str) and 0 < len(encoded) <= 1024 * 1024 and len(encoded) % 2 == 0
            and re.fullmatch(r"[0-9a-f]+", encoded), "Invalid candidate MIDI encoding")
    data = bytes.fromhex(encoded)
    parsed = ev.inspect_native_smf(data, frames / rate, allow_repeated_programs=local_archive)
    candidate = parsed["notes"]
    if local_archive:
        required = fifo_route_counts(lineage_candidate)
        require(any(count > 1 for (drum, _), count in required.items() if not drum)
                and all(count == 1 for (drum, _), count in required.items() if drum),
                "Archive did not require pitched FIFO repair or had ambiguous drums")
        actual_routes = Counter((t["kind"] == "drum", t["program"])
                                for t in parsed["tracks"] if t["kind"] != "conductor")
        require(actual_routes == required, "Archive MIDI route counts differ from minimal FIFO lanes")
    require(Counter(event_key(n, True) for n in lineage_candidate)
            == Counter(event_key(n, True) for n in candidate), "Candidate programs differ from actual MIDI")
    require(Counter(event_key(n) for n in baseline) == Counter(event_key(n) for n in candidate),
            "Candidate MIDI changed musical events")
    report = {key: value for key, value in row.items() if key != "midi_hex"}
    report.update(candidate_midi_sha256=ev.sha256(data).hexdigest(),
                  capture_budget_is_process_rss=False, feature_tensor_values_verified=False,
                  source_lineage_and_projected_coverage_verified=True,
                  independent_timing_identity="canonical-smf-9600hz-ticks",
                  raw_float_identity_independently_verified=False)
    return report, data, candidate


def process_succeeded(result, label):
    require(isinstance(result, dict) and type(result.get("exit_code")) is int and result["exit_code"] == 0
            and result.get("timeout") is False
            and type(result.get("wall_seconds")) in (int, float)
            and math.isfinite(result["wall_seconds"]) and result["wall_seconds"] > 0
            and type(result.get("peak_rss_kib")) is int and result["peak_rss_kib"] > 0,
            label + " process did not complete with real wall/RSS measurements")


def checked_corpus(work):
    corpus = read_json(work / "evidence" / "corpus.json")
    require(isinstance(corpus, list) and len(corpus) == len(COHORT)
            and all(isinstance(c, dict) for c in corpus)
            and [c.get("id") for c in corpus] == list(COHORT), "Wrong instrument-scope cohort")
    for case in corpus:
        name = case["id"]
        checksum, frames = COHORT[name]
        keys(case, ("id", "file", "source_sha256", "rate", "seconds", "kind", "truth", "velocity_truth"),
             "fixed synthetic case")
        require(case["file"] == name + ".wav" and case["source_sha256"] == checksum
                and type(case["rate"]) is int and case["rate"] == 22050
                and type(case["seconds"]) in (int, float) and case["seconds"] == frames / 22050
                and case["kind"] == "synthetic" and case["velocity_truth"] == "annotation",
                "Instrument-scope fixture identity differs")
        truth_bytes = json.dumps(case["truth"], sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")
        require(ev.sha256(truth_bytes).hexdigest() == TRUTH_IDENTITIES[name], "Pinned synthetic annotation differs")
        path = work / "corpus" / case["file"]
        require(path.is_file() and not path.is_symlink() and ev.digest(path) == checksum,
                "Instrument-scope WAV differs from pinned fixture")
        with wave.open(str(path), "rb") as source:
            require(source.getparams()[:5] == (1, 2, 22050, frames, "NONE"),
                    "Instrument-scope WAV geometry differs")
    return corpus


def native_result(evidence, label, stdout, midi, case, process, frames=None):
    process_succeeded(process, label)
    status = parse_json(stdout)
    keys(status, ("status", "engine", "source_rate", "segments", "notes"), "native status")
    frames = COHORT[case["id"]][1] if frames is None else frames
    geometry = ev.source_geometry(frames, case["rate"])
    require(status["status"] == "completed" and status["engine"] == "dettato-native"
            and type(status["source_rate"]) is int and status["source_rate"] == case["rate"]
            and type(status["segments"]) is int and status["segments"] == len(geometry),
            "Native instrument-scope process returned the wrong source")
    require(midi.is_file() and not midi.is_symlink(), "Native instrument-scope MIDI is missing")
    notes = ev.midi_events(midi, case["seconds"])
    require(type(status["notes"]) is int and status["notes"] == len(notes), "Native note count differs")
    diagnostic = ev.native_diagnostics(evidence / (label + ".stderr.txt"))
    coverage = ev.validate_source_geometry(diagnostic, frames, case["rate"], len(notes))
    return notes, diagnostic, coverage


def ordinary_control(work, host, case, env, baseline, diagnostic, timeout, frames=None):
    label = case["id"] + ".ordinary"
    path = work / "evidence" / (label + ".mid")
    require(diagnostic["dense_kernel"] in ("wide", "split"), "Missing ordinary-control kernel")
    ordinary_env = dict(env, PIANINO_DETTATO_DENSE_KERNEL=diagnostic["dense_kernel"])
    process, stdout = ev.measured(
        [host, "--dettato-native", work / "models", work / "corpus" / case["file"], path],
        work / "evidence", label, timeout, ordinary_env)
    _, observed, coverage = native_result(work / "evidence", label, stdout, path, case, process, frames)
    require(ev.exact_config_matches(diagnostic, observed, {}), "Ordinary-control CPU configuration differs")
    require(observed["segment_receipts"] == diagnostic["segment_receipts"]
            and observed["stitch_receipt"] == diagnostic["stitch_receipt"],
            "Ordinary and scope paths changed source ownership or upstream stages")
    require(path.read_bytes() == baseline.read_bytes(), "Instrument scope changed ordinary baseline MIDI bytes")
    require(not any('"instrument_scope"' in line for line in
                    (work / "evidence" / (label + ".stderr.txt")).read_text(encoding="utf-8").splitlines()),
            "Ordinary path emitted an experimental scope result")
    return dict(case=case["id"], passed=True, midi_sha256=ev.digest(path),
                process=process, environment=environment_binding(ordinary_env), source_geometry=coverage,
                native_configuration=configuration_binding(observed),
                purpose="fresh-ordinary-vs-scope-byte-equality", production_speedup_claimed=False)


def summarize(results):
    require(isinstance(results, list) and len(results) == len(COHORT)
            and all(isinstance(r, dict) for r in results)
            and [r.get("case") for r in results] == list(COHORT), "Incomplete or reordered scope results")
    measured = [r for r in results if r.get("measured") is True]
    require(all(isinstance(r.get("scope"), dict) and r["scope"].get("status") in ("candidate", "refused")
                and type(r.get("baseline_strict_gate_pass")) is bool
                and type(r.get("candidate_strict_gate_pass")) is bool for r in measured),
            "Measured case has an invalid scope or quality gate")
    require(all(r["scope"]["status"] != "refused" or (r["candidate_strict_gate_pass"] is False
                and isinstance(r["scope"].get("reason"), str) and r["scope"]["reason"] in REFUSALS)
                for r in measured), "Refused case cannot pass the candidate quality gate")
    complete = len(measured) == len(COHORT)
    control = next((r.get("ordinary_control") for r in results if r["case"] == ORDINARY_CONTROL), None)
    complete = complete and isinstance(control, dict) and control.get("passed") is True
    refusals = [dict(case=r["case"], reason=r["scope"]["reason"]) for r in measured
                if r["scope"]["status"] == "refused"]
    return dict(measurement_complete=complete, requested_cases=len(COHORT), measured_cases=len(measured),
                baseline_strict_gate_pass=complete and all(r["baseline_strict_gate_pass"] for r in measured),
                candidate_strict_gate_pass=complete and not refusals
                    and all(r["candidate_strict_gate_pass"] for r in measured),
                candidate_refusals=refusals, ordinary_baseline_bytes_verified=complete,
                accepted=False, promoted=False, real_recordings_accepted=False,
                release_accepted=False, production_default_changed=False)


def evaluate_scope(work, host, source, timeout):
    integer(timeout, 60, 24 * 3600, "instrument-scope timeout")
    evidence = work / "evidence"
    corpus = checked_corpus(work)
    corpus_sha = ev.digest(evidence / "corpus.json")
    models = ev.verify_models(work / "models")
    require(read_json(evidence / "graph-verification.json").get("passed") is True,
            "Original graph verification did not pass")
    require(host.is_file() and not host.is_symlink(), "Missing regular native host")
    binary_sha = ev.digest(host)
    source_files = (Path(__file__).resolve(), Path(ev.__file__).resolve(),
                    Path(ev.dettato_context_parity.__file__).resolve())
    helper_bindings = {path.name: ev.digest(path) for path in source_files}
    require(subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD"], text=True).strip()
            == ev.SOURCE, "Unexpected pinned upstream revision")
    env = clean_environment(os.environ)
    results = []
    for case in corpus:
        name = case["id"]
        frames = COHORT[name][1]
        row = dict(case=name, source_sha256=case["source_sha256"], source_seconds=case["seconds"],
                   source_frames=frames, source_rate=case["rate"], kind=case["kind"], measured=False)
        label = name + ".instrument-scope"
        midi = evidence / (label + ".baseline.mid")
        try:
            reference_process, _ = ev.measured(
                [sys.executable, Path(ev.__file__).resolve(), "reference-child", "--work", work,
                 "--source", source, "--case", name], evidence, name + ".reference", timeout, env)
            process_succeeded(reference_process, "Whole-source upstream")
            reference = read_json(evidence / (name + ".reference.json"))
            require(reference.get("engine") == "upstream-2.0.1" and reference.get("source_commit") == ev.SOURCE
                    and reference.get("input_sha256") == case["source_sha256"]
                    and reference.get("device") == "cpu" and type(reference.get("threads")) is int
                    and reference["threads"] == 2 and type(reference.get("seconds")) in (int, float)
                    and abs(reference["seconds"] - case["seconds"]) <= 1 / case["rate"],
                    "Fresh whole-source reference binding differs")
            process, stdout = ev.measured(
                [host, "--dettato-native-instrument-scope", work / "models",
                 work / "corpus" / case["file"], midi], evidence, label, timeout, env)
            row.update(reference=reference_process, native=process)
            notes, diagnostic, coverage = native_result(evidence, label, stdout, midi, case, process)
            checksum = ev.digest(midi)
            require(checksum == ev.INSTRUMENT_REGRESSIONS[case["source_sha256"]][0],
                    "Instrument scope changed the archived synthetic baseline MIDI")
            scope, candidate_bytes, candidate_notes = validate_scope(
                scope_receipt(evidence / (label + ".stderr.txt")), midi.read_bytes(),
                frames, case["rate"], diagnostic)
            upstream = reference["notes"]
            baseline_scores = strict_scores(upstream, notes)
            seams = ev.seam_report(case["truth"], notes, case["seconds"])
            truth = ev.annotation_comparison(case, notes)
            seam_pass = ((seams["expected_crossings"] > 0 or name == "disjoint-timbres-22k")
                         and seams["all_observed_seams_clean"] and truth["missed"] == 0 and truth["false_positive"] == 0)
            row.update(scope=scope, baseline_midi_sha256=checksum, source_geometry=coverage,
                       native_configuration=configuration_binding(diagnostic),
                       baseline_strict=baseline_scores, baseline_synthetic_seams=seams,
                       baseline_synthetic_seam_pass=seam_pass,
                       baseline_strict_gate_pass=baseline_scores["passed"] and seam_pass,
                       baseline_source_quality=ev.source_instrument_quality(case, notes, upstream),
                       candidate_strict_gate_pass=False, candidate=None)
            if candidate_bytes is not None:
                candidate_path = evidence / (label + ".candidate.mid")
                with candidate_path.open("xb") as stream:
                    stream.write(candidate_bytes)
                require(ev.midi_events(candidate_path, case["seconds"]) == candidate_notes,
                        "Independent candidate SMF readers disagree")
                candidate = compare_candidate(case, notes, candidate_notes, upstream)
                candidate["midi_sha256"] = ev.digest(candidate_path)
                row.update(candidate=candidate, candidate_strict_gate_pass=candidate["strict"]["passed"] and seam_pass)
            if name == ORDINARY_CONTROL:
                row["ordinary_control"] = ordinary_control(work, host, case, env, midi, diagnostic, timeout)
            require(ev.digest(host) == binary_sha and ev.digest(work / "corpus" / case["file"]) == case["source_sha256"],
                    "Host or input changed during instrument-scope inference")
            row["measured"] = True
        except (ValueError, KeyError, OSError) as exc:
            row["failure"] = str(exc)
        results.append(row)
        ev.write_json(evidence / (label + ".json"), row)
        print("M1_DETTATO_INSTRUMENT_SCOPE_CASE", json.dumps(row, allow_nan=False), flush=True)
    require(ev.verify_models(work / "models") == models and ev.digest(evidence / "corpus.json") == corpus_sha,
            "Weights or corpus manifest changed during scope evaluation")
    require({path.name: ev.digest(path) for path in source_files} == helper_bindings,
            "Scope evaluator source changed during measurement")
    summary = summarize(results)
    result = dict(schema=SCHEMA, scope=SCOPE, **summary, results=results,
                  model_lock_sha256=ev.LOCK, original_source_commit=ev.SOURCE,
                  native_sha256=binary_sha, corpus_sha256=corpus_sha, model_files=models,
                  evaluator_sources=helper_bindings,
                  environment=environment_binding(env),
                  feature_scope="context", decision_scope="source", whole_source_feature_parity=False,
                  original_full_composition_gate_unchanged=True,
                  strict_thresholds=dict(pitch_onset_f1=.95, pitch_offset_f1=.90, program_onset_f1=.90,
                                         synthetic_seams_required=True),
                  performance=ev.performance_summary(results),
                  performance_scope="combined-baseline-and-experimental-decision-process",
                  execution_plan=dict(whole_source_reference=3, scope_native=3, ordinary_control=1,
                                      partition_probe=0, global_probe=0, reference_context=0),
                  cooperative_cancellation_measured=False, process_timeout_is_cancellation_proof=False)
    ev.write_json(evidence / "instrument-scope-evaluation.json", result)
    require(summary["measurement_complete"], "Instrument-scope measurement/readback is incomplete")
    print("M1_DETTATO_INSTRUMENT_SCOPE_MEASUREMENT_PASS", flush=True)


PREFLIGHT_REASONS = {
    "source-limit": "source-limit",
    "incompatible-probe": "incompatible-probe",
    "missing-model-directory": "Нет каталога модели Dettato dettato",
}


def inspect_cli_preflight(expected, process, stdout_path, stderr_path, midi, models):
    """Require the actual CLI's ordering witness, not merely a nonzero exit."""
    require(expected in PREFLIGHT_REASONS, "Unknown preflight expectation")
    require(type(process.get("exit_code")) is int and process["exit_code"] != 0
            and process.get("timeout") is False, "Preflight process did not return a controlled error")
    for path in (stdout_path, stderr_path):
        require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 65536,
                "Missing or oversized preflight process output")
    stdout = stdout_path.read_text(encoding="utf-8")
    stderr = stderr_path.read_text(encoding="utf-8")
    require(parse_json(stdout) == {"status": "error"}, "Preflight CLI did not report an error status")
    require(stderr.strip() == PREFLIGHT_REASONS[expected], "CLI did not fail at the expected preflight boundary")
    # Exact error-only stderr also excludes stage/decision output. Keep
    # explicit observations in the receipt so consumers need not infer this.
    require('"instrument_scope"' not in stdout + stderr and '"models_ready"' not in stdout + stderr,
            "Preflight emitted a model/decision receipt")
    partial = midi.with_name(midi.name + ".partial")
    require(all(not p.exists() and not p.is_symlink() for p in (midi, partial)),
            "Failed preflight wrote a MIDI or partial output")
    require(not models.exists() and not models.is_symlink(), "Preflight created the absent model directory")
    return dict(observed_reason=expected, observed_message=stderr.strip(),
                scope_receipt_observed=False, models_ready_observed=False,
                output_exists=False, partial_output_exists=False, models_directory_exists=False,
                scope_preflight_passed=expected == "missing-model-directory")


def cli_preflight(host, output):
    """Run three small real CLI failures after a native release build.

    The absent model root is intentional. The 128-second boundary must reach
    the existing asset preflight, whose stable message has no OS errno/path.
    No weights are fetched and no neural inference is possible on this route.
    """
    host = Path(host).resolve(strict=True)
    output = Path(output)
    require(host.is_file() and not host.is_symlink(), "Missing regular preflight host")
    require(not output.exists() and not output.is_symlink(), "Use a new CLI-preflight output directory")
    output.mkdir(parents=True)
    output = output.resolve()
    models = output / "intentionally-missing-models"
    host_sha = ev.digest(host)
    host_bytes = host.stat().st_size
    cases = (("source-over-limit", 129, None, "source-limit"),
             ("incompatible-probe", 1, "PIANINO_DETTATO_PARTITION_PROBE", "incompatible-probe"),
             ("source-at-limit", 128, None, "missing-model-directory"))
    results = []
    for name, seconds, probe, expected in cases:
        wav = output / (name + ".wav")
        frames, rate = seconds * 8000, 8000
        with wav.open("xb") as stream, wave.open(stream, "wb") as audio:
            audio.setparams((1, 2, rate, frames, "NONE", "not compressed"))
            remaining = frames
            while remaining:
                count = min(remaining, rate)
                audio.writeframesraw(b"\0\0" * count)
                remaining -= count
        source_sha = ev.digest(wav)
        with wave.open(str(wav), "rb") as audio:
            require(audio.getparams()[:5] == (1, 2, rate, frames, "NONE"), "Preflight WAV geometry differs")
        midi = output / (name + ".mid")
        stdout_path = output / (name + ".stdout.txt")
        stderr_path = output / (name + ".stderr.txt")
        env = clean_environment(os.environ)
        if probe:
            env[probe] = "1"
        argv = [str(host), "--dettato-native-instrument-scope", str(models), str(wav), str(midi)]
        row = dict(case=name, source_frames=frames, source_rate=rate, source_seconds=seconds,
                   source_sha256=source_sha, expected_reason=expected, command=argv,
                   environment=environment_binding(env), passed=False)
        process = dict(exit_code=None, timeout=False)
        started = time.monotonic()
        try:
            with stdout_path.open("xb") as stdout, stderr_path.open("xb") as stderr:
                child = subprocess.Popen(argv, stdout=stdout, stderr=stderr, env=env)
                try:
                    process["exit_code"] = child.wait(timeout=20)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
                    process["timeout"] = True
            process["wall_seconds"] = time.monotonic() - started
            row["process"] = process
            row.update(inspect_cli_preflight(expected, process, stdout_path, stderr_path, midi, models))
            require(ev.digest(wav) == source_sha and ev.digest(host) == host_sha,
                    "Preflight input or executable changed during execution")
            row["passed"] = True
        except (OSError, ValueError) as exc:
            process["wall_seconds"] = time.monotonic() - started
            row.update(process=process, failure=str(exc))
        row["process_output"] = {path.name: dict(bytes=path.stat().st_size, sha256=ev.digest(path))
                                 for path in (stdout_path, stderr_path) if path.is_file()}
        results.append(row)
    report = dict(schema="pianino-dettato-instrument-scope-cli-preflight-v1",
                  passed=all(row["passed"] for row in results), cases=results, requested_cases=3,
                  native=dict(file=host.name, bytes=host_bytes, sha256=host_sha),
                  harness_sha256=ev.digest(Path(__file__)), platform=sys.platform,
                  weights_downloaded=False, model_inference_measured=False,
                  real_recordings_accepted=False, release_accepted=False, production_default_changed=False)
    ev.write_json(output / "cli-preflight.json", report)
    require(report["passed"], "Native CLI preflight proof did not pass")
    print("M1_DETTATO_INSTRUMENT_SCOPE_CLI_PREFLIGHT_PASS 3 actual processes", flush=True)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Explicit native scope CLI preflight proof; no weights or inference")
    parser.add_argument("action", choices=("cli-preflight",))
    parser.add_argument("--host", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    cli_preflight(args.host, args.output)
