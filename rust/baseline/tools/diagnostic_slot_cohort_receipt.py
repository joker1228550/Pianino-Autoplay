#!/usr/bin/env python3
"""Read actual matched routes and aggregate slot metadata observations."""
import argparse
import json
from pathlib import Path
from collections import Counter
from diagnostic_route_attribution import verify, read, digest, require
from diagnostic_slot_cohorts import validate_rows


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("commit")
    p.add_argument("exe", type=Path)
    a = p.parse_args()
    results = []
    for round_index, arms in ((1, ("native", "full-uia")), (2, ("full-uia", "native"))):
        for arm in arms:
            folder = a.folder / f"round-{round_index}-{arm}" / "diagnostic-export"
            result = verify(folder, a.commit, a.exe, arm, round_index)
            phases = json.loads(read(folder / "route.json", 4*1024*1024))["phases"]
            raw = read(folder / "slot-cohorts.jsonl", 16*1024*1024)
            rows = [json.loads(line) for line in raw.splitlines()]
            validate_rows(rows, phases)
            event = str(result["type_calibration"]["Event"])
            final = rows[-1]["counts"].get(event, {})
            totals = {}
            for previous, row in zip(rows, rows[1:]):
                key = previous["phase"] + " -> " + row["phase"]
                values = row["counts"].get(event, {})
                acc = totals.setdefault(key, Counter())
                for field in ("entered", "departed", "retained"):
                    acc[field] += values.get(field, 0)
                acc["samples"] += 1
            result.update(cohort_sha256=digest(raw), cohort_samples=len(rows),
                          event_final=final, event_transition_totals=totals,
                          slot_signature_is_object_identity=False)
            results.append(result)
    require(len({r["pid"] for r in results}) == 4, "Reused process identity")
    require(all(r["type_calibration"] == results[0]["type_calibration"]
                for r in results), "Changed calibration")
    print(json.dumps(dict(schema="pianino.slot-cohorts.v1", commit=a.commit,
                          results=results, diagnostic_only=True, root_cause_proven=False,
                          full_T24_accepted=False, full_T34_accepted=False), sort_keys=True))


if __name__ == "__main__":
    main()
