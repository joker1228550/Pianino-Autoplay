#!/usr/bin/env python3
"""Independent same-binary root host comparison, never release acceptance."""
import argparse
import json
from pathlib import Path
import unittest

from diagnostic_route_attribution import verify, require, calibrated_types
from diagnostic_cycle_receipt import verify as verify_cycles

FIELDS = ("enabled", "calls", "factories", "hits", "installs", "entries")
ARMS = ("main-uia", "full-uia")


def sample_host(host):
    return {key: host.metric(1009+i) for i,key in enumerate(FIELDS)}


def counters(receipt, requested):
    require(set(receipt) == {"before","after","requested"}
            and receipt["requested"] is requested, "wrong actual comparison route")
    for row in (receipt["before"], receipt["after"]):
        require(set(row) == set(FIELDS)
                and all(type(v) is int and v >= 0 for v in row.values())
                and row["enabled"] == int(requested)
                and row["calls"] == row["factories"] + row["hits"]
                and row["installs"] <= row["factories"]
                and row["entries"] <= 1, "invalid native host accounting")
        if not requested:
            require(row["hits"] == row["installs"] == row["entries"] == 0,
                    "reference unexpectedly reused a native provider")
    a,b = receipt["before"],receipt["after"]
    delta = {k:b[k]-a[k] for k in ("calls","factories","hits","installs")}
    require(all(v >= 0 for v in delta.values()), "host counters went backwards")
    require(b["calls"] > 0, "no actual host accessor observed")
    # Report a no-hit candidate as non-informative, not a resource fix.
    return dict(before=a, after=b, delta=delta,
                reuse_exercised=requested and b["hits"] > 0 and b["installs"] > 0)


def readback(root, commit, exe):
    results=[]
    for round_index in (1,2):
        for arm in ARMS:
            for mode in ("reference","reuse"):
                folder = root/f"round-{round_index}-{arm}-{mode}"/"diagnostic-export"
                result = verify(folder,commit,exe,arm,round_index)
                raw = json.loads((folder/"route.json").read_text(encoding="utf-8"))
                calibrated_types(raw["type_calibration"])
                result["host_cache"] = counters(raw["host_cache"],mode=="reuse")
                result["mode"] = mode
                results.append(result)
    require(len({r["pid"] for r in results}) == len(results), "reused process identity")
    require(all(r["type_calibration"] == results[0]["type_calibration"] for r in results),
            "calibration differs across the same runner")
    strict = []
    for label,steady in (("fifty",False),("thousand",True)):
        folder = root/label/"diagnostic-export"
        raw = json.loads((folder/"cycles.json").read_text(encoding="utf-8"))
        proof = verify_cycles(folder,commit,exe,steady=steady,diagnose=True)
        strict.append(dict(label=label,host_cache=counters(raw["host_cache"],True),proof=proof))
    return dict(schema="pianino.uia.host-cache-comparison.v1",commit=commit,
                results=results,strict=strict,all_candidate_routes_passed=
                all(r["strict_screen_passed"] and r["host_cache"]["reuse_exercised"]
                    for r in results if r["mode"]=="reuse")
                and all(r["proof"]["strict_screen_passed"] and r["host_cache"]["reuse_exercised"] for r in strict),
                diagnostic_only=True,root_cause_proven=False,full_T24_accepted=False,full_T34_accepted=False)


class Controls(unittest.TestCase):
    def test_exact_native_accounting_and_no_hit_scope(self):
        def row(on,calls,factories,hits,installs,entries):
            return dict(zip(FIELDS,(on,calls,factories,hits,installs,entries)))
        reference=dict(requested=False,before=row(0,1,1,0,0,0),after=row(0,100,100,0,0,0))
        candidate=dict(requested=True,before=row(1,1,1,0,1,1),after=row(1,100,1,99,1,1))
        self.assertFalse(counters(reference,False)["reuse_exercised"])
        self.assertTrue(counters(candidate,True)["reuse_exercised"])
        nohit=dict(requested=True,before=row(1,1,1,0,1,1),after=row(1,2,2,0,1,1))
        self.assertFalse(counters(nohit,True)["reuse_exercised"])
        for key,value in (("entries",2),("hits",98),("enabled",0),("installs",2),("calls",0)):
            damaged=dict(candidate,after=dict(candidate["after"],**{key:value}))
            with self.assertRaises(ValueError):
                counters(damaged,True)


if __name__ == "__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("root",type=Path,nargs="?")
    p.add_argument("commit",nargs="?")
    p.add_argument("exe",type=Path,nargs="?")
    p.add_argument("--self-test",action="store_true")
    a=p.parse_args()
    if a.self_test:
        unittest.main(argv=[__file__],verbosity=2)
    else:
        print(json.dumps(readback(a.root,a.commit,a.exe),sort_keys=True))
