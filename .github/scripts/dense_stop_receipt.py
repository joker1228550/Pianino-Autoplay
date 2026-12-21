#!/usr/bin/env python3
"""Recalculate dense-render Stop results; no acoustic or UI latency claims."""
import argparse
import json
from pathlib import Path
import statistics

FIELDS=("mode","chunk","channels","cancel_ns","cleanup_ns","rendered_frames",
        "submits","voices","stale_submits","queued_after")


def require(condition,message):
    if not condition:
        raise ValueError(message)


def read(path):
    require(path.is_file() and not path.is_symlink() and 0<path.stat().st_size<1024*1024,
            "Missing bounded actual measurements")
    rows=[]
    for line in path.read_text(encoding="ascii").splitlines():
        parts=line.split(",")
        require(len(parts)==len(FIELDS) and all(x.isascii() and x.isdecimal() for x in parts),
                "Invalid raw row")
        rows.append(dict(zip(FIELDS,map(int,parts),strict=True)))
    return rows


def stats(values):
    values=sorted(values)
    require(values,"Empty timing population")
    return dict(p50=statistics.median(values),p95=values[(len(values)*95+99)//100-1],
                p99=values[(len(values)*99+99)//100-1],maximum=values[-1])


def verify(rows):
    require(len(rows)==1000,"Missing actual cancellation cycles")
    for n,r in enumerate(rows):
        mode,chunk,channels=n%4,n//4%4+1,n//16%2+1
        require(set(r)==set(FIELDS) and all(type(v) is int and v>=0 for v in r.values())
                and (r["mode"],r["chunk"],r["channels"])==(mode,chunk,channels)
                and r["rendered_frames"]==chunk*512 and r["submits"]==chunk-int(mode%2==0)
                and r["voices"]==96 and r["stale_submits"]==r["queued_after"]==0
                and r["cleanup_ns"]>=r["cancel_ns"],"Invalid phase, render or cancellation evidence")
    groups=[]
    for mode in range(4):
        for channels in (1,2):
            chosen=[r for r in rows if r["mode"]==mode and r["channels"]==channels]
            groups.append(dict(mode=mode,channels=channels,count=len(chosen),
                cancel_ns=stats([r["cancel_ns"] for r in chosen]),
                cleanup_ns=stats([r["cleanup_ns"] for r in chosen])))
    return dict(schema="pianino-dense-stop-v1",cycles=len(rows),voices=96,rate=44100,
                groups=groups,stale_submits=0,queued_after=0,
                timing_scope="cross-thread cancel through simulated sink cleanup; actual Preview render",
                physical_latency_measured=False,ui_latency_measured=False,
                output_48000_measured=False,release_accepted=False)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("csv",type=Path)
    p.add_argument("report",type=Path)
    a=p.parse_args()
    result=verify(read(a.csv))
    with a.report.open("x",encoding="utf-8") as f:
        json.dump(result,f,indent=2,allow_nan=False)
        f.write("\n")
    print("DENSE_STOP_RESULT",json.dumps(result,allow_nan=False),flush=True)
