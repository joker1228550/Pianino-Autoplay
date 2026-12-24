#!/usr/bin/env python3
"""Read lifetime tails with original verified modal routes and exact binary."""
import argparse
import json
from pathlib import Path
from diagnostic_route_attribution import verify, read, digest, require
from diagnostic_client_lifetime import validate_tail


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
            original = verify(folder, a.commit, a.exe, arm, round_index)
            report = json.loads(read(folder / "route.json", 4*1024*1024))
            cohorts = [json.loads(line) for line in read(
                folder / "slot-cohorts.jsonl", 16*1024*1024).splitlines()]
            raw = read(folder / "client-lifetime-tail.jsonl", 4*1024*1024)
            rows = [json.loads(line) for line in raw.splitlines()]
            validate_tail(report, cohorts, rows)
            event = str(original["type_calibration"]["Event"])
            snapshots = [dict(phase=r["phase"], after_ms=r["after_ms"],
                              client_exit=r["client_exit"], handles=r["handles"],
                              user_objects=r["user_objects"], event=r["counts"].get(event, {}))
                         for r in rows]
            results.append(dict(arm=arm, round=round_index, pid=original["pid"],
                                calibration=original["type_calibration"],
                                original_strict_screen_passed=original["strict_screen_passed"],
                                tail_sha256=digest(raw), snapshots=snapshots,
                                client_pid=rows[0]["client_pid"]))
    require(len({r["pid"] for r in results}) == 4, "Reused process identity")
    require(all(r["calibration"] == results[0]["calibration"] for r in results),
            "Changed calibration")
    print(json.dumps(dict(schema="pianino.client-lifetime-tail.v1", commit=a.commit,
                          results=results, diagnostic_only=True, root_cause_proven=False,
                          slot_signature_is_object_identity=False,
                          full_T24_accepted=False, full_T34_accepted=False), sort_keys=True))


if __name__ == "__main__":
    main()
