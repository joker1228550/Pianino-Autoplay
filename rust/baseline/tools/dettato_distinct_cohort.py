#!/usr/bin/env python3
"""Fixed min=30 distinct-evidence-v1; independent readback, never promotion.

Run all ten pre-frozen recordings. No selecting the best of the five
diagnostic variants. Preserve baseline gate, source clock and strict
partition acceptance. Never publish source audio or truth annotations.
"""
import argparse
from collections import Counter
from pathlib import Path

import dettato_eval as ev
import dettato_musicnet_expanded as expanded
from dettato_musicnet_verified import bounded_read

require = ev.require
canonical = expanded.canonical
POLICY = "distinct-evidence-v1"


def midi(path, checksum, seconds):
    if checksum is None:
        require(not path.exists(), "Unexpected no-notes SMF")
        return []
    require(path.is_file() and not path.is_symlink() and
            14 <= path.stat().st_size <= 16 * 1024 * 1024 and
            ev.digest(path) == checksum, "Actual derived SMF differs")
    return ev.inspect_native_smf(path.read_bytes(), seconds)["notes"]


def event_identity(rows):
    return Counter((n["drum"], n["pitch"], round(n["on"] * 9600),
                    round(n["off"] * 9600), n["velocity"],
                    n["program"] if n["drum"] else None) for n in rows)


def strict_pitch_program(pitch, program):
    return (pitch["onset_f1"] >= .95 and pitch["offset_f1"] >= .90
            and program["onset_f1"] >= .90)


def fixed_variant(report):
    require(report["schema"] == "pianino-dettato-partition-replay-v2"
            and report["complete"] is True and report["promoted"] is False
            and report["release_accepted"] is False
            and report["native_neural_passes_per_context"] == 1,
            "Incomplete or changed shared prediction receipt")
    variants = report["variants"]
    require([r["min_notes"] for r in variants] == list(ev.REPLAY_MIN_NOTES)
            and [r["policy"] for r in variants] ==
            ["fixed-minimum"] * 4 + [POLICY],
            "Changed fixed candidate or replay order")
    chosen = variants[-1]
    require(chosen["shared_neural_predictions"] is True
            and chosen["production_default_changed"] is False,
            "Candidate is not the shared-prediction diagnostic")
    return chosen


def finalize(root, work, full):
    stage, cases = expanded.check_stage(root, work, full)
    evidence = work / "evidence"
    baseline_report, baseline_sha = bounded_read(evidence / "expanded-measurement.json")
    evaluation, evaluation_sha = bounded_read(evidence / "long-evaluation.json")
    require(baseline_report["measurement_complete"] is True
            and baseline_report["stage"] == stage
            and baseline_report["evaluation_sha256"] == evaluation_sha
            and evaluation["partition_replay_requested"] is True
            and evaluation["partition_replay_complete"] is True
            and len(cases) == len(evaluation["results"]) == len(baseline_report["rows"]) == 3,
            "Incomplete original baseline or distinct replay")
    rows = []
    for case, result, baseline in zip(cases, evaluation["results"], baseline_report["rows"]):
        name = case["id"]
        require(result["measured"] is True and name == result["case"] == baseline["id"]
                and case["source_sha256"] == baseline["source_sha256"] == result["source_sha256"],
                "Source binding differs")
        chosen = fixed_variant(result["partition_replay"])
        original, _ = bounded_read(evidence / (name + ".reference.json"))
        require(original["input_sha256"] == case["source_sha256"]
                and original["source_commit"] == ev.SOURCE, "Reference binding differs")
        old = midi(evidence / (name + ".long.mid"), baseline["native_midi_sha256"], case["seconds"])
        new = midi(evidence / (name + ".replay-min-30.mid"), chosen["midi_sha256"], case["seconds"])
        require(len(new) == chosen["notes"], "Candidate event count differs")
        upstream = original["notes"]
        quality = ev.partition_probe_quality(old, new, case["truth"], upstream,
                                              case.get("velocity_truth") != "not-annotated")
        source_pitch = ev.annotation_comparison(case, new)
        source_program = ev.annotation_comparison(case, new, True)
        parity_program = ev.compare(upstream, new, True)
        parity_pitch = ev.compare(upstream, new)
        require(all(canonical(chosen[k]) == canonical(v) for k, v in
                    (("quality", quality), ("source_pitch", source_pitch),
                     ("source_program", source_program), ("upstream_program", parity_program))),
                "Independent fixed-policy musical readback differs")
        identity = event_identity(old) == event_identity(new)
        require(quality["identity_exact"] is identity, "Identity result differs")
        parity = strict_pitch_program(parity_pitch, parity_program)
        rows.append(dict(id=name, source_sha256=case["source_sha256"],
                         truth_sha256=baseline["truth_sha256"], seconds=case["seconds"],
                         baseline_midi_sha256=baseline["native_midi_sha256"],
                         candidate_midi_sha256=chosen["midi_sha256"], policy=POLICY,
                         note_identity_exact=identity, candidate_notes=len(new),
                         baseline_notes=len(old), baseline_strict=baseline["diagnostic_parity_pass"],
                         parity_pitch=parity_pitch, parity_program=parity_program,
                         source_pitch=source_pitch, source_program=source_program,
                         quality=quality, strict_parity=parity,
                         strict_candidate_accepted=identity and parity and quality["accepted"]))
    ev.write_json(evidence / "distinct-measurement.json",
                  dict(schema="pianino.distinct-measurement.v1", policy=POLICY,
                       baseline_sha256=baseline_sha, evaluation_sha256=evaluation_sha,
                       native_sha256=baseline_report["native_sha256"], rows=rows,
                       complete=True, promoted=False, heldout_confirmed=False,
                       release_accepted=False))


def aggregate(work):
    baseline, _ = bounded_read(work / "expanded-summary.json")
    require(baseline["complete"] is True and baseline["case_count"] == 30,
            "Original 30-case baseline incomplete")
    rows = []
    for track in expanded.TRACKS:
        folder = work / ("expanded-" + track)
        report, _ = bounded_read(folder / "distinct-measurement.json")
        shard, shard_sha = bounded_read(folder / "expanded-measurement.json")
        require(report["schema"] == "pianino.distinct-measurement.v1"
                and report["policy"] == POLICY and report["complete"] is True
                and report["promoted"] is False and report["heldout_confirmed"] is False
                and report["release_accepted"] is False
                and report["baseline_sha256"] == shard_sha
                and report["evaluation_sha256"] == shard["evaluation_sha256"]
                and report["native_sha256"] == shard["native_sha256"]
                and len(report["rows"]) == len(shard["rows"]) == 3,
                "Unbound fixed-policy shard")
        for row, old in zip(report["rows"], shard["rows"]):
            require(row["policy"] == POLICY and row["id"] == old["id"]
                    and row["source_sha256"] == old["source_sha256"]
                    and row["truth_sha256"] == old["truth_sha256"]
                    and row["seconds"] == old["seconds"]
                    and row["baseline_midi_sha256"] == old["native_midi_sha256"]
                    and row["baseline_strict"] is old["diagnostic_parity_pass"],
                    "Fixed policy row differs from frozen baseline")
            before = midi(folder / (row["id"] + ".long.mid"), row["baseline_midi_sha256"], row["seconds"])
            after = midi(folder / (row["id"] + ".replay-min-30.mid"), row["candidate_midi_sha256"], row["seconds"])
            exact = event_identity(before) == event_identity(after)
            parity = strict_pitch_program(row["parity_pitch"], row["parity_program"])
            require(row["note_identity_exact"] is exact
                    and row["quality"]["identity_exact"] is exact
                    and len(before) == row["baseline_notes"] and len(after) == row["candidate_notes"]
                    and row["strict_parity"] is parity
                    and row["strict_candidate_accepted"] is (exact and parity and row["quality"]["accepted"]),
                    "Artifact readback contradicts candidate gate")
            rows.append(dict(track=track, **row))
    require(len(rows) == 30 and {r["id"] for r in rows} ==
            {r["id"] for r in baseline["rows"]}, "Missing fixed cases")
    result = dict(schema="pianino.distinct-cohort.v1", policy=POLICY,
                  case_count=len(rows), complete=True, development_only=True,
                  baseline_strict_count=sum(r["baseline_strict"] for r in rows),
                  strict_parity_pass_count=sum(r["strict_parity"] for r in rows),
                  exact_event_count=sum(r["note_identity_exact"] for r in rows),
                  strict_candidate_accepted_count=sum(r["strict_candidate_accepted"] for r in rows),
                  rows=rows, promoted=False, heldout_confirmed=False, release_accepted=False)
    ev.write_json(work / "distinct-summary.json", result)
    print("PN_DISTINCT_COHORT", {k: v for k, v in result.items() if k != "rows"}, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("finalize", "aggregate"))
    parser.add_argument("--root", type=Path)
    parser.add_argument("--work", required=True, type=Path)
    parser.add_argument("--full", type=Path)
    args = parser.parse_args()
    if args.action == "finalize":
        finalize(args.root, args.work, args.full)
    else:
        aggregate(args.work)
