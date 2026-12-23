#!/usr/bin/env python3
"""Independent serialized MIDI verification of optional owner projection."""
import argparse
from collections import Counter
from pathlib import Path
import json
import re
import dettato_eval as ev
import dettato_musicnet_expanded as expanded
from dettato_musicnet_verified import bounded_read

require = ev.require


def identity(notes):
    return Counter((n["drum"], n["pitch"], round(n["on"] * 9600),
                    round(n["off"] * 9600), n["velocity"],
                    n["program"] if n["drum"] else None) for n in notes)


def finalize(root, work, full, previous):
    _, cases = expanded.check_stage(root, work, full)
    evidence = work / "evidence"
    baseline, _ = bounded_read(evidence / "expanded-measurement.json")
    old, _ = bounded_read(previous / "expanded-measurement.json")
    require(baseline["measurement_complete"] is True and old["measurement_complete"] is True
            and baseline["stage"] == old["stage"] and len(cases) == len(baseline["rows"]) == len(old["rows"]) == 3,
            "Previous frozen measurement differs")
    rows = []
    for case, current, prior in zip(cases, baseline["rows"], old["rows"]):
        name = case["id"]
        require(name == current["id"] == prior["id"]
                and current["source_sha256"] == prior["source_sha256"] == case["source_sha256"]
                and current["truth_sha256"] == prior["truth_sha256"]
                and current["native_midi_sha256"] == prior["native_midi_sha256"],
                "Ordinary baseline differs from measured source: " + name)
        trace = evidence / (name + ".long.stderr.txt")
        require(trace.is_file() and not trace.is_symlink() and trace.stat().st_size <= 32 * 1024 * 1024,
                "Missing bounded native trace")
        results = [json.loads(line) for line in trace.read_text(encoding="utf-8").splitlines()
                   if line.startswith('{"partition_lineage":')]
        require(len(results) == 1, "Missing or duplicated lineage result")
        line = results[0]
        require(set(line) == {"partition_lineage", "status", "reason", "notes", "changed_notes",
                              "midi_hex", "baseline_midi_hex"}
                and line["partition_lineage"] == "fixed-distinct-owner-lossless-v2"
                and line["status"] in ("candidate", "refused")
                and type(line["notes"]) is int and 0 <= line["notes"] <= 65536
                and type(line["changed_notes"]) is int and 0 <= line["changed_notes"] <= line["notes"]
                and isinstance(line["midi_hex"], str) and len(line["midi_hex"]) <= 1024 * 1024
                and len(line["midi_hex"]) % 2 == 0 and re.fullmatch(r"[0-9a-f]*", line["midi_hex"])
                and isinstance(line["baseline_midi_hex"], str)
                and len(line["baseline_midi_hex"]) <= 1024 * 1024
                and len(line["baseline_midi_hex"]) % 2 == 0
                and re.fullmatch(r"[0-9a-f]*", line["baseline_midi_hex"]),
                "Malformed lineage receipt")
        status = line["status"]
        row = dict(id=name, baseline_sha256=current["native_midi_sha256"], status=status,
                   reason=line["reason"], changed=line["changed_notes"],
                   archive_identity_exact=False, identity_exact=False, strict=False)
        if status == "refused":
            require(isinstance(line["reason"], str) and re.fullmatch(r"[a-z-]{1,80}", line["reason"])
                    and line["notes"] == line["changed_notes"] == 0
                    and not line["midi_hex"] and not line["baseline_midi_hex"],
                    "Refused lineage contains output")
        else:
            require(line["reason"] is None and line["notes"] > 0 and bool(line["midi_hex"]), "Missing actual candidate")
            base_path = evidence / (name + ".long.mid")
            require(ev.digest(base_path) == current["native_midi_sha256"], "Baseline SMF changed")
            base = ev.inspect_native_smf(base_path.read_bytes(), case["seconds"])["notes"]
            source_bytes = bytes.fromhex(line["baseline_midi_hex"])
            source_path = evidence / (name + ".lossless-baseline.mid")
            with source_path.open("xb") as out:
                out.write(source_bytes)
            archive_base = ev.inspect_native_smf(source_bytes, case["seconds"], allow_repeated_programs=True)["notes"]
            candidate_bytes = bytes.fromhex(line["midi_hex"])
            candidate_path = evidence / (name + ".lineage.mid")
            with candidate_path.open("xb") as out:
                out.write(candidate_bytes)
            candidate = ev.inspect_native_smf(candidate_bytes, case["seconds"], allow_repeated_programs=True)["notes"]
            require(len(candidate) == len(archive_base) == line["notes"]
                    and identity(archive_base) == identity(candidate),
                    "Lineage altered raw archive event multiset")
            # The historical strict gate must still compare against the
            # ordinary baseline; a faithful archive does not waive it.
            ordinary_identity = identity(base) == identity(candidate)
            ordinary_attacks = Counter((n["drum"], n["pitch"], round(n["on"] * 9600), n["velocity"])
                                       for n in base)
            archive_attacks = Counter((n["drum"], n["pitch"], round(n["on"] * 9600), n["velocity"])
                                      for n in archive_base)
            require(ordinary_attacks == archive_attacks, "Archive changed ordinary attack multiset")
            reference, _ = bounded_read(evidence / (name + ".reference.json"))
            require(reference["input_sha256"] == case["source_sha256"]
                    and reference["source_commit"] == ev.SOURCE, "Wrong reference source")
            upstream = reference["notes"]
            quality = ev.partition_probe_quality(archive_base, candidate, case["truth"], upstream,
                                                case.get("velocity_truth") != "not-annotated")
            ordinary_quality = (ev.partition_probe_quality(base, candidate, case["truth"], upstream,
                                                case.get("velocity_truth") != "not-annotated")
                                if ordinary_identity else None)
            pitch = ev.compare(upstream, candidate)
            program = ev.compare(upstream, candidate, True)
            strict = (ordinary_identity and pitch["onset_f1"] >= .95 and pitch["offset_f1"] >= .90
                      and program["onset_f1"] >= .90 and ordinary_quality["accepted"])
            row.update(archive_identity_exact=True, identity_exact=ordinary_identity,
                       archive_baseline_sha256=ev.digest(source_path), candidate_sha256=ev.digest(candidate_path),
                       parity_pitch=pitch, parity_program=program, quality=quality,
                       ordinary_quality=ordinary_quality, strict=strict)
        rows.append(row)
        print("PN_FIXED_LINEAGE_CASE", json.dumps(row, allow_nan=False), flush=True)
    ev.write_json(evidence / "fixed-lineage.json", dict(
        schema="pianino.fixed-lineage.lossless.v2", complete=True, rows=rows,
        exact_baseline_reproduced=True, promoted=False, heldout_confirmed=False, release_accepted=False))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("root", "work", "full", "previous"):
        p.add_argument("--" + name, type=Path, required=True)
    a = p.parse_args()
    finalize(a.root, a.work, a.full, a.previous)
