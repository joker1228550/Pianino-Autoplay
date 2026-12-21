#!/usr/bin/env python3
"""Independent readback of fixed mixed-soak receipts; no Windows code execution."""
import argparse
import hashlib
import json
from pathlib import Path
import statistics

from portable_zip_receipt import portable_input, inventory, zip_binding
from accessibility_receipt import require

SCHEMA="pianino.portable.mixed-soak-readback.v1"
SOURCE="ae91e200d7792140c0a67ab99dc80d061f1c1616"
SHA="d6f5ab1a1fb8f5d2ccefae8b2f7b42286d3db3ff92751511b5e0ca5666fc9732"
SECONDS=600
COUNTERS=("private_bytes","working_set_bytes","handles","gdi","user_objects")


def read_file(path,limit):
    require(path.is_file() and not path.is_symlink() and 0<path.stat().st_size<=limit,
            "Invalid retained evidence: "+path.name)
    return path.read_bytes()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def inspect_samples(samples,pid,seconds):
    require(isinstance(samples,list) and seconds==SECONDS and 118<=len(samples)<=6000,
            "Ten-minute cycle workload incomplete")
    fields=set(COUNTERS)|{"cpu_100ns","cycle","elapsed_ms","action_ms","run_id","stopped","hud_cancelled","pid"}
    for index,row in enumerate(samples,1):
        require(set(row)==fields and type(row["pid"]) is int and row["pid"]==pid
                and row["cycle"]==index and row["stopped"] is True and row["hud_cancelled"] is True,
                "Wrong sample owner/order/state")
        require(all(type(row[k]) is int and row[k]>=0 for k in COUNTERS+("cpu_100ns","elapsed_ms","action_ms","run_id"))
                and row["private_bytes"]>0 and row["handles"]>0 and row["run_id"]>0
                and 0<row["action_ms"]<=row["elapsed_ms"],"Invalid process counter")
        if index>1:
            prior=samples[index-2]
            require(row["run_id"]>prior["run_id"] and row["elapsed_ms"]>prior["elapsed_ms"]
                    and row["cpu_100ns"]>=prior["cpu_100ns"],"Repeated run or nonmonotonic counters")
    require(samples[-1]["elapsed_ms"]>=seconds*1000-10_000,"Last cycle ends too early")
    stable=samples[3:]
    base={k:statistics.median(row[k] for row in stable[:3]) for k in COUNTERS}
    last={k:statistics.median(row[k] for row in stable[-3:]) for k in COUNTERS}
    growth=(last["private_bytes"]-base["private_bytes"])/base["private_bytes"]
    return dict(warmup_cycles=3,baseline=base,final=last,private_growth=growth,
                private_growth_within_10_percent=growth<=.10,
                handle_medians_not_increased=all(last[k]<=base[k] for k in ("handles","gdi","user_objects")),
                measured_process_cpu_seconds=(samples[-1]["cpu_100ns"]-samples[0]["cpu_100ns"])/10_000_000)


def verify(archive,evidence):
    portable=portable_input(archive,SOURCE)
    require(portable.sha256==SHA,"Wrong verified Portable")
    raw=read_file(evidence/"result.json",8*1024*1024)
    report=json.loads(raw)
    log=read_file(evidence/"samples.jsonl",8*1024*1024)
    rows=[json.loads(line) for line in log.splitlines()]
    require(report["schema"]=="pianino.portable.mixed-soak.v1" and report["passed"] is True
            and report["portable"]==zip_binding(portable) and report["requested_seconds"]==SECONDS
            and type(report["elapsed_ms"]) is int and report["elapsed_ms"]>=SECONDS*1000-1
            and report["samples"]==rows and report["clean_exits"]==1,"Unconfirmed native run")
    require(all(report[k] is False for k in ("physical_audio","physical_game","full_T24_accepted",
                                              "clean_os_install_verified")),"Invalid acceptance claim")
    require(type(report["pid"]) is int and report["pid"]>0 and type(report["hwnd"]) is int
            and report["hwnd"]>0,"Missing actual owner identity")
    expected=inventory(portable.files)
    require(report["inventory_before"]==report["inventory_after"]==expected
            and report["exe_sha256"]==digest(portable.files["Pianino_Studio.exe"]),
            "Changed package inventory or executable")
    stats=inspect_samples(rows,report["pid"],SECONDS)
    require(stats==report["resources"] and stats["private_growth_within_10_percent"]
            and stats["handle_medians_not_increased"],"Independent resource gate failed")
    require(len(report["captures"])==1 and report["captures"][0]["file"]=="soak-final.png",
            "Missing final native capture")
    capture=report["captures"][0]
    png=read_file(evidence/"soak-final.png",8*1024*1024)
    require(digest(png)==capture["sha256"] and png[:8]==b"\x89PNG\r\n\x1a\n",
            "Changed final native capture")
    # Pixel inspection belongs to the existing native proof. Validate
    # header geometry here without depending on screenshot tooling.
    require(int.from_bytes(png[16:20],"big")==capture["width"]==880
            and int.from_bytes(png[20:24],"big")==capture["height"]==520,
            "Final capture dimensions changed")
    return dict(schema=SCHEMA,source_commit=SOURCE,portable_sha256=SHA,
                actual_seconds=report["elapsed_ms"]/1000,cycles=len(rows),resources=stats,
                report_sha256=digest(raw),samples_sha256=digest(log),capture_sha256=digest(png),
                resource_screen_passed=True,manual_visual_review=False,
                eight_hour_accepted=False,physical_accepted=False,release_accepted=False)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--archive",type=Path,required=True)
    p.add_argument("--evidence",type=Path,required=True)
    p.add_argument("--report",type=Path,required=True)
    a=p.parse_args()
    report=verify(a.archive,a.evidence)
    with a.report.open("x",encoding="utf-8") as out:
        json.dump(report,out,indent=2,allow_nan=False)
        out.write("\n")
    print("MIXED_SOAK_INDEPENDENT_PASS",json.dumps(report),flush=True)
