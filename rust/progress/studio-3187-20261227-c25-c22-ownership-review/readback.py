#!/usr/bin/env python3
"""Replay arithmetic from exact retained C22 rows; no new resource acceptance."""
from collections import Counter
import gzip
import hashlib
import json
from pathlib import Path


def readback(folder):
    authority = json.loads((folder / "authority.json").read_bytes())
    inputs = {}
    for name, pin in authority["inputs"].items():
        data = (folder / name).read_bytes()
        if len(data) != pin["gzip_bytes"] or hashlib.sha256(data).hexdigest() != pin["gzip_sha256"]:
            raise ValueError("compressed native member differs: " + name)
        raw = gzip.decompress(data)
        if len(raw) != pin["uncompressed_bytes"] or hashlib.sha256(raw).hexdigest() != pin["uncompressed_sha256"]:
            raise ValueError("original native member differs: " + name)
        inputs[name] = raw
    proof = json.loads(inputs["original-cycles.json.gz"])
    rows = [json.loads(line) for line in inputs["original-cycle-progress.jsonl.gz"].splitlines()]
    if (rows != proof["cycles"] or len(rows) != 1000
            or [row["index"] for row in rows] != list(range(1, 1001))
            or len({row["pid"] for row in rows}) != 1
            or proof["commit"] != authority["source_commit"]
            or proof["passed"] is not False):
        raise ValueError("original C22 progress/identity/failure differs")
    changes = [b["private_bytes"] - a["private_bytes"] for a, b in zip(rows, rows[1:])]
    provider_states = Counter(json.dumps(row["providers"], sort_keys=True) for row in rows)
    groups = []
    for index in range(0, len(rows), 100):
        group = rows[index:index + 100]
        values = [row["private_bytes"] for row in group]
        groups.append(dict(first_cycle=group[0]["index"], last_cycle=group[-1]["index"],
            first_private_bytes=values[0], last_private_bytes=values[-1],
            minimum_private_bytes=min(values), maximum_private_bytes=max(values),
            first_handles=group[0]["handles"], last_handles=group[-1]["handles"]))
    before = proof["client_transition"]["before_final_exit"]
    after = proof["client_transition"]["after_final_exit"]
    return dict(schema="pianino.c22.ownership-review.v1", source_commit=proof["commit"],
        diagnostic_only=True, original_passed=proof["passed"], original_error=proof["error"],
        original_resources=proof["resources"], cycles=len(rows),
        actual_elapsed_ms=rows[-1]["elapsed_ms"], one_pid=True,
        first_settled_private_bytes=rows[0]["private_bytes"],
        last_settled_private_bytes=rows[-1]["private_bytes"],
        first_to_last_private_bytes=rows[-1]["private_bytes"] - rows[0]["private_bytes"],
        private_change_pairs=dict(increased=sum(x > 0 for x in changes),
            decreased=sum(x < 0 for x in changes), unchanged=sum(x == 0 for x in changes)),
        provider_states=[dict(samples=count, counters=json.loads(state))
                         for state, count in sorted(provider_states.items())],
        groups_of_100=groups, final_client_transition=dict(before=before, after=after),
        final_client_exit_private_reduction=before["private_bytes"] - after["private_bytes"],
        after_exit_minus_first_settled_private_bytes=after["private_bytes"] - rows[0]["private_bytes"],
        source_ownership_defect_proven=False, root_cause_proven=False, full_t34=False)


if __name__ == "__main__":
    print(json.dumps(readback(Path(__file__).resolve().parent), indent=2))
