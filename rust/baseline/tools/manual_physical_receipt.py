#!/usr/bin/env python3
"""Read passive, user-controlled Windows resource observation; never auto-accept T34."""
import argparse
import json
from pathlib import Path
import re
import statistics

SCHEMA = "pianino.owner-passive-resources.v1"
KEYS = ("cpu_100ns", "private_bytes", "working_set_bytes", "handles", "threads", "gdi", "user_objects")
HEADER = {"schema","kind","version","commit","exe_sha256","manifest_sha256","pid","process_start_ticks",
          "os_build","os_revision","os_64bit","requested_seconds","interval_seconds","diagnostic_only","physical_acceptance"}
FOOTER = {"kind","elapsed_ms","samples","complete","reason","binding_verified","physical_acceptance"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def number(v, lo=0, hi=2**63-1):
    return type(v) is int and lo <= v <= hi


def validate(rows, commit, exe_sha, manifest_sha):
    require(isinstance(rows,list) and 2<=len(rows)<=6005, "Bounded observation rows")
    h,f = rows[0],rows[-1]
    require(set(h)==HEADER and h["schema"]==SCHEMA and h["kind"]=="header"
            and h["version"]=="3.18.7" and h["diagnostic_only"] is True
            and h["physical_acceptance"] is False, "Wrong observation header")
    for k,v,n in (("commit",commit,40),("exe_sha256",exe_sha,64),("manifest_sha256",manifest_sha,64)):
        require(type(v) is str and re.fullmatch("[a-f0-9]{"+str(n)+"}",v) and h[k]==v, "Wrong exact bundle binding")
    require(number(h["pid"],1,2**32-1) and number(h["process_start_ticks"],1)
            and number(h["os_build"],10240,1000000) and number(h["os_revision"])
            and type(h["os_64bit"]) is bool and number(h["requested_seconds"],5,28800)
            and number(h["interval_seconds"],5,60), "Invalid observation bounds")
    require(set(f)==FOOTER and f["kind"]=="footer" and number(f["elapsed_ms"])
            and number(f["samples"],0,6000) and type(f["complete"]) is bool
            and type(f["binding_verified"]) is bool and f["physical_acceptance"] is False
            and f["reason"] in ("elapsed","interrupted","process-exited","process-changed","bundle-changed","observation-failed")
            and f["samples"]==len(rows)-2, "Invalid footer")
    samples=rows[1:-1]
    previous=None
    largest_gap=0
    for i,r in enumerate(samples,1):
        require(set(r)=={"kind","ordinal","elapsed_ms","pid",*KEYS}
                and r["kind"]=="sample" and r["ordinal"]==i and r["pid"]==h["pid"]
                and number(r["elapsed_ms"]) and all(number(r[k]) for k in KEYS)
                and r["private_bytes"]>0 and r["handles"]>0 and r["threads"]>0,
                "Invalid resource sample")
        if previous is not None:
            require(r["elapsed_ms"]>previous["elapsed_ms"] and r["cpu_100ns"]>=previous["cpu_100ns"],
                    "Nonmonotonic observation")
            largest_gap=max(largest_gap,r["elapsed_ms"]-previous["elapsed_ms"])
        previous=r
    if samples:
        require(f["elapsed_ms"]>=samples[-1]["elapsed_ms"], "Footer precedes actual samples")
    covered=(len(samples)>=2 and samples[0]["elapsed_ms"]<=h["interval_seconds"]*1000
             and samples[-1]["elapsed_ms"]>=h["requested_seconds"]*1000
             and largest_gap<=h["interval_seconds"]*2000)
    require(not f["complete"] or (f["reason"]=="elapsed" and f["binding_verified"]
            and len(samples)>=2 and samples[-1]["elapsed_ms"]>=h["requested_seconds"]*1000),
            "False completion")
    require(not f["binding_verified"] or f["complete"],"False final binding")
    first,last={},{}
    if len(samples)>=6:
        first={k:statistics.median(r[k] for r in samples[:3]) for k in KEYS}
        last={k:statistics.median(r[k] for r in samples[-3:]) for k in KEYS}
    return dict(schema="pianino.owner-passive-readback.v1",commit=commit,samples=len(samples),
                elapsed_ms=f["elapsed_ms"],complete=f["complete"],gap_free=covered,
                requested_seconds=h["requested_seconds"],largest_gap_ms=largest_gap,
                eight_hour_observation=f["complete"] and covered and h["requested_seconds"]==28800
                    and samples[-1]["elapsed_ms"]-samples[0]["elapsed_ms"]>=28800000,
                first_medians=first,last_medians=last,peak={k:max(r[k] for r in samples) for k in KEYS} if samples else {},
                resource_state_equivalence_verified=False,physical_input_verified=False,
                physical_sound_verified=False,physical_game_verified=False,
                full_T34_accepted=False,full_T24_accepted=False,release_accepted=False)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("receipt",type=Path)
    p.add_argument("--commit",required=True)
    p.add_argument("--exe-sha",required=True)
    p.add_argument("--manifest-sha",required=True)
    a=p.parse_args()
    require(a.receipt.is_file() and not a.receipt.is_symlink() and a.receipt.stat().st_size<=16*1024*1024,
            "Invalid observation file")
    raw=a.receipt.read_bytes()
    require(raw.endswith(b"\n") and b"\x00" not in raw,"Incomplete observation file")
    print(json.dumps(validate([json.loads(s) for s in raw.splitlines()],a.commit,a.exe_sha,a.manifest_sha),sort_keys=True))
