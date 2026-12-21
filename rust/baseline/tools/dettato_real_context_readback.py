#!/usr/bin/env python3
"""Read back real-context localization evidence without new inference.

Recompute the original comparison from retained MIDI, raw native diagnostics,
upstream observation and prior measured scope. No physical PCM or executable
hash is recovered from the artifacts; never promote the recognition policy.
"""
import argparse
import json
import math
from pathlib import Path
import re

import dettato_eval as ev
import dettato_context_parity as parity
import dettato_instrument_scope as scope
import dettato_real_context_localization as loc
from dettato_musicnet_verified import bounded_read

require = ev.require
LIMIT = 32 * 1024 * 1024


def regular(path):
    require(path.is_file() and not path.is_symlink()
            and 0 < path.stat().st_size <= LIMIT,
            "Missing or oversized evidence: " + path.name)
    return path


def sha(value):
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value) is not None


def same_json(a, b):
    return json.dumps(a, sort_keys=True, allow_nan=False) == json.dumps(
        b, sort_keys=True, allow_nan=False)


def config_pin():
    pins = [p for p in ev.pinned_files()
            if p[0] == "dettato-grouper" and p[2] == "config.json"]
    require(len(pins) == 1, "Missing unique grouper config pin")
    return pins[0]


def read_config(path):
    _, _, _, size, checksum = config_pin()
    ev.verify_file(path, size, checksum)
    return ev.read_json(path)["decode"]


def validate_header(report, prior, measure, evaluation_sha, measurement_sha, track):
    require(track in loc.CASES, "Unknown track")
    require(report["schema"] == loc.SCHEMA and report["track"] == track
            and report["complete"] is True
            and report["production_default_changed"] is False
            and report["release_accepted"] is False
            and report["model_lock_sha256"] == ev.LOCK
            and report["source_commit"] == ev.SOURCE
            and report["prior_evaluation_sha256"] == evaluation_sha
            and report["prior_measurement_sha256"] == measurement_sha
            and sha(report["native_sha256"]), "Invalid localization envelope")
    require(prior["schema"] == "pianino-dettato-long-evaluation-v1"
            and prior["model_lock_sha256"] == ev.LOCK
            and prior["original_source_commit"] == ev.SOURCE
            and sha(prior["native_sha256"])
            and measure["schema"] == "pianino-musicnet-expanded-measurement-v1"
            and measure["evaluation_sha256"] == evaluation_sha
            and measure["measurement_complete"] is True
            and measure["heldout_confirmed"] is False
            and measure["release_accepted"] is False,
            "Invalid prior measured evidence")
    require([r["id"] for r in report["results"]] == list(loc.CASES[track]),
            "Missing, duplicated, or reordered localization cases")
    require([r["track"] for r in measure["stage"]["records"]] == [track],
            "Wrong prior recording")
    ids = [r["case"] for r in prior["results"]]
    require(len(ids) == len(set(ids)) == 3
            and ids == [r["id"] for r in measure["rows"]]
            and all(x in ids for x in loc.CASES[track]),
            "Missing or duplicated prior case")


def verify_provenance(row, reused):
    require(row["native_midi_exact"] is True
            and row["native_trace_reused"] is reused
            and row["native_trace_host_sha256_independently_bound"] is (not reused)
            and row["native_trace_source_run"] == (50836161948 if reused else None),
            "Changed native provenance")
    context = row["context_pre_writer"]
    if reused:
        require(context["native_sha256"] is None
                and context["native_sha256_independently_bound"] is False,
                "Retained trace cannot establish executable identity")
    require(context["same_source_pcm_every_context"] is True
            and context["full_composition_gate_unchanged"] is True
            and context["model_quality_accepted"] is False
            and context["automatic_program_relabeling"] is False
            and context["release_accepted"] is False,
            "Invalid context gate")


def readback(evidence, previous, config_path, track):
    report, report_sha = bounded_read(evidence / "real-context-localization.json")
    prior, prior_sha = bounded_read(previous / "long-evaluation.json")
    measure, measure_sha = bounded_read(previous / "expanded-measurement.json")
    validate_header(report, prior, measure, prior_sha, measure_sha, track)
    config = read_config(config_path)
    lookup = {r["case"]: r for r in prior["results"]}
    measured = {r["id"]: r for r in measure["rows"]}
    output = []
    for idx, (row, expected) in enumerate(zip(report["results"], loc.EXPECTED[track])):
        name = row["id"]
        reused = track in loc.RETAINED_TRACKS and idx == 0
        verify_provenance(row, reused)
        old, proof = lookup[name], measured[name]
        require(old["measured"] is True
                and old["diagnostic_parity_pass"] is expected
                and proof["diagnostic_parity_pass"] is expected
                and row["prior_strict_parity"] is expected
                and same_json(row["prior_pitch_parity"], old["parity_pitch"])
                and same_json(row["prior_program_parity"], old["parity_program"]),
                "Changed prior strict result")
        source_sha = old["source_sha256"]
        require(sha(source_sha) and source_sha == proof["source_sha256"],
                "Changed prior source")
        label = name + ".context-native"
        midi = regular(evidence / (label + ".mid"))
        old_midi = regular(previous / (name + ".long.mid"))
        digest = ev.digest(midi)
        require(digest == ev.digest(old_midi) == row["prior_midi_sha256"]
                == old["midi_sha256"] == proof["native_midi_sha256"],
                "Native MIDI differs from prior measurement")
        nr, _ = bounded_read(evidence / (label + ".measurement.json"))
        cr, _ = bounded_read(evidence / (name + ".context-upstream.measurement.json"))
        require(same_json(nr, row["native_process"])
                and same_json(cr, row["context_process"]), "Changed process receipt")
        scope.process_succeeded(nr, name)
        scope.process_succeeded(cr, name)
        reference, _ = bounded_read(evidence / (name + ".reference-contexts.json"))
        rate, frames = reference["rate"], reference["frames"]
        start, end = map(int, name.rsplit("-", 2)[1:])
        seconds = proof["seconds"]
        require(type(rate) is int and rate == 44100
                and type(frames) is int and frames == end - start
                and math.isclose(seconds, frames / rate, rel_tol=0, abs_tol=1e-9)
                and seconds == old["source_seconds"],
                "Reference clock differs from prior frozen fragment")
        notes = ev.inspect_native_smf(midi.read_bytes(), seconds)["notes"]
        log = regular(evidence / (label + ".stderr.txt"))
        diagnostic = ev.native_diagnostics(log)
        ev.validate_source_geometry(diagnostic, frames, rate, len(notes))
        lines = log.read_text(encoding="utf-8").splitlines()
        parts = ev.instrument_partitions(lines, diagnostic)
        naming = ev.instrument_naming(lines, parts)
        study = dict(partition_stage_counts=parts, pre_merge_naming=naming,
                     posterior_components=ev.instrument_components(lines, naming))
        ctx = parity.compare_context_reference(
            lines, diagnostic, study, reference, source_sha, frames, rate,
            ev.SOURCE, prior["native_sha256"] if reused else report["native_sha256"], config)
        if reused:
            ctx["native_sha256"] = None
            ctx["native_sha256_independently_bound"] = False
        require(same_json(ctx, row["context_pre_writer"]), "Context comparison readback differs")
        local = ev.program_scope_report(notes, [], reference["contexts"], frames, rate)
        result = loc.align_scope(old["program_scope"]["notes"], local["notes"])
        require(same_json(result, row["scope"]), "Scope mapping readback differs")
        output.append(dict(id=name, prior_strict_parity=expected,
                           states=result["states"], contexts=len(ctx["contexts"]),
                           native_midi_sha256=digest, retained_trace=reused))
    return dict(track=track, report_sha256=report_sha, cases=output,
                readback_complete=True, new_inference=False, raw_pcm_reacquired=False,
                executable_rehashed=False, model_quality_accepted=False,
                production_default_changed=False, release_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("evidence", "previous", "config"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--track", choices=tuple(loc.CASES), required=True)
    args = parser.parse_args()
    print("REAL_CONTEXT_READBACK", json.dumps(
        readback(args.evidence, args.previous, args.config, args.track),
        sort_keys=True, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
