#!/usr/bin/env python3
"""Inventory of real GitHub launch IDs, not a workflow completion receipt."""
import argparse
import json
from pathlib import Path
import re

import release_status as status


def verify(plan, matrix, spec):
    state = status.summarize(matrix, spec)
    require = status.require
    require(plan["schema"] == "pianino.open-tz.launch.v1"
            and re.fullmatch("[0-9a-f]{40}", plan["product_commit"])
            and plan["full_acceptance_claimed"] is False
            and plan["publisher_authorized"] is False,
            "Launch ledger must not claim acceptance")
    require(plan["removed"] == state["removed"] == ["T31"], "Wrong owner exclusion")
    runs = {}
    ids = set()
    for group in plan["verified_launches"]:
        require(re.fullmatch("[0-9a-f]{40}", group["commit"])
                and group["ref"].startswith("verification/") and group["runs"],
                "Missing exact batch identity")
        for name, run in group["runs"].items():
            require(name not in runs and type(run) is int and run > 0 and run not in ids,
                    "Duplicate or invalid run identity")
            runs[name] = run
            ids.add(run)
    for name, run in plan["related_existing_runs"].items():
        require(name not in runs and type(run) is int and run > 0 and run not in ids,
                "Duplicate related run")
        runs[name] = run
        ids.add(run)
    wanted = set(status.MAIN) - {"T31"}
    require(set(plan["active_routes"]) == wanted
            and set(plan["p09_scenarios"]) == set(status.P09), "Incomplete T coverage")
    for row in (*plan["active_routes"].values(), *plan["p09_scenarios"].values()):
        require(set(row) == {"related_runs", "remaining_external"} and row["related_runs"]
                and set(row["related_runs"]) <= runs.keys()
                and len(row["related_runs"]) == len(set(row["related_runs"]))
                and all(isinstance(x, str) and x for x in row["remaining_external"]),
                "Unmapped or malformed route")
    require(all(plan["p09_scenarios"][f"T43.{i:02d}"]["remaining_external"]
                for i in (18, 29, 40, 41, 46)), "Missing P09 external blockers")
    require(len(state["final_checklist"]) == 20, "Latest final checklist incomplete")
    require(set(plan["current_m0_dependent_jobs"]) ==
            {"current-lessons", "current-long-soak", "current-long-readback", "current-unsigned-update"},
            "Missing exact Portable dependent gate")
    return dict(launch_count=sum(len(b["runs"]) for b in plan["verified_launches"]),
                mapped_routes=len(wanted), mapped_p09=len(status.P09),
                release_status=state, launch_inventory_only=True,
                workflow_completion_verified=False, publication_authorized=False)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--output", type=Path, required=True)
    a = p.parse_args()
    root = status.ROOT
    plan = json.loads((root/"rust/progress/OPEN-TZ-BATCH-20261223.json").read_text(encoding="utf-8"))
    report = verify(plan, (root/status.MATRIX).read_text(encoding="utf-8"),
                    (root/status.SPEC).read_text(encoding="utf-8"))
    raw = json.dumps(report, ensure_ascii=False, indent=2, allow_nan=False)+"\n"
    with a.output.open("x", encoding="utf-8") as stream:
        stream.write(raw)
    print(raw, end="")


if __name__ == "__main__":
    main()
