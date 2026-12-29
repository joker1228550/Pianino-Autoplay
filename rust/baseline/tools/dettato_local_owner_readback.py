#!/usr/bin/env python3
"""Private local comparison only: no downloading, uploading, or inference.

Bind distinct-evidence local owner projection to exact ordinary SMF bytes.
Outputs aggregate counts/hashes; raw native trace stays local.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import wave

import dettato_eval as ev
import dettato_instrument_scope as scope


def read_regular(path, bound):
    require = scope.require
    path = Path(path)
    require(path.is_file() and not path.is_symlink(), "Expected local regular file")
    with path.open("rb") as stream:
        raw = stream.read(bound + 1)
    require(0 < len(raw) <= bound, "Local input exceeds bound")
    return raw


def readback(audio, ordinary, baseline, log, output=None, truth=None, *, archive=False):
    require = scope.require
    ordinary_raw = read_regular(ordinary, 16 * 1024 * 1024)
    baseline_raw = read_regular(baseline, 16 * 1024 * 1024)
    require(ordinary_raw == baseline_raw, "Scope baseline differs from exact ordinary MIDI")
    with wave.open(str(audio), "rb") as wav:
        frames, rate = wav.getnframes(), wav.getframerate()
    trace = scope.scope_receipt(log)
    diagnostic = ev.native_diagnostics(log)
    report, candidate_raw, candidate = scope.validate_scope(
        trace, baseline_raw, frames, rate, diagnostic, local_owner=True, local_archive=archive)
    original = ev.inspect_native_smf(baseline_raw, frames / rate)["notes"]
    result = dict(schema="pianino.dettato.local-owner-readback-v1", status=report["status"],
                  reason=report["reason"], policy=report["local_policy"],
                  ordinary_sha256=sha256(ordinary_raw).hexdigest(),
                  baseline_sha256=sha256(baseline_raw).hexdigest(),
                  ordinary_byte_exact=True, source_frames=frames, source_rate=rate,
                  baseline_notes=len(original), candidate_notes=None, changed_notes=report["changed_notes"],
                  drum_notes=report["drum_notes"], local_decisions=report["source_decisions"],
                  production_changed=False, quality_accepted=False, heldout_confirmed=False)
    if archive:
        result.update(schema="pianino.dettato.local-owner-archive-readback-v1",
                      archive_route=report["archive_route"], hardware_playback_verified=False)
    if candidate_raw is None:
        require(output is None, "Refused candidate cannot write MIDI")
        return result
    result.update(candidate_sha256=sha256(candidate_raw).hexdigest(),
                  candidate_notes=len(candidate), exact_musical_events=True,
                  native_source_owner_verified=report["source_lineage_and_projected_coverage_verified"],
                  raw_float_identity_independently_verified=False)
    if archive:
        lanes = scope.fifo_route_counts(candidate)
        result.update(pitched_routes=sum(count for (drum, _), count in lanes.items() if not drum),
                      pitched_programs=sum(1 for drum, _ in lanes if not drum),
                      drum_routes=sum(count for (drum, _), count in lanes.items() if drum))
    if truth is not None:
        if truth.suffix.lower() in (".mid", ".midi"):
            from recognition_quality import parse_midi
            reference = parse_midi(read_regular(truth, 16 * 1024 * 1024), frames / rate)
        else:
            doc = scope.parse_json(read_regular(truth, 32 * 1024 * 1024).decode("utf-8"))
            reference = doc["truth"] if isinstance(doc, dict) else doc
        result["ordinary_scores"] = scope.strict_scores(reference, original)
        result["candidate_scores"] = scope.strict_scores(reference, candidate)
        result["unique_program_attribution"] = ev.unique_program_attribution(reference, candidate, original)
    if output is not None:
        with output.open("xb") as stream:
            stream.write(candidate_raw)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("audio", "ordinary", "baseline", "log"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--candidate", type=Path)
    parser.add_argument("--truth", type=Path)
    parser.add_argument("--archive", action="store_true", help="Require candidate-only FIFO lane archive schema")
    args = parser.parse_args()
    print(json.dumps(readback(args.audio, args.ordinary, args.baseline, args.log,
                              args.candidate, args.truth, archive=args.archive), sort_keys=True, allow_nan=False))
