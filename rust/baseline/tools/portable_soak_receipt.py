#!/usr/bin/env python3
"""Independent readback of fixed mixed-soak receipts; no Windows code execution."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import statistics

from portable_zip_receipt import portable_input, inventory, zip_binding
from accessibility_receipt import require

SCHEMA="pianino.portable.mixed-soak-readback.v1"
SOURCE="ae91e200d7792140c0a67ab99dc80d061f1c1616"
SHA="d6f5ab1a1fb8f5d2ccefae8b2f7b42286d3db3ff92751511b5e0ca5666fc9732"
SECONDS=600
HOUR_SOURCE="3dca4056faff5d7d35d27a416ecb2f217d16cd78"
HOUR_SHA="9f5b7b51e68b56ecfa38e79197f13dc18fc59738aa518ea2ca6fcb3795468bc3"
HOUR_SECONDS=3600
GITHUB_LONG_SECONDS=21000
EIGHT_HOUR_SECONDS=28800
COUNTERS=("private_bytes","working_set_bytes","handles","gdi","user_objects")


def read_file(path,limit):
    require(path.is_file() and not path.is_symlink() and 0<path.stat().st_size<=limit,
            "Invalid retained evidence: "+path.name)
    return path.read_bytes()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def inspect_samples(samples,pid,seconds):
    require(seconds in (SECONDS,HOUR_SECONDS,GITHUB_LONG_SECONDS,EIGHT_HOUR_SECONDS) and isinstance(samples,list)
            and seconds//5-2<=len(samples)<=6000, "Mixed cycle workload incomplete")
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
    if seconds in (HOUR_SECONDS,GITHUB_LONG_SECONDS,EIGHT_HOUR_SECONDS):
        # Check actual start times as well as the final elapsed counter.
        # A delayed cluster of samples cannot replace a continuous run.
        starts=[r["elapsed_ms"]-r["action_ms"] for r in samples]
        expected_cycles=seconds//5
        require(expected_cycles-2<=len(samples)<=expected_cycles+2 and 0<=starts[0]<=1000
                and all(0<b-a<=15_000 for a,b in zip(starts,starts[1:]))
                and samples[-1]["elapsed_ms"]<=seconds*1000+15_000,
                "Soak cycle coverage has gaps or an invalid clock")
        require(all(a["elapsed_ms"]<=b["elapsed_ms"]-b["action_ms"]
                    for a,b in zip(samples,samples[1:])), "Sequential native cycles overlap")
    stable=samples[3:]
    base={k:statistics.median(row[k] for row in stable[:3]) for k in COUNTERS}
    last={k:statistics.median(row[k] for row in stable[-3:]) for k in COUNTERS}
    growth=(last["private_bytes"]-base["private_bytes"])/base["private_bytes"]
    return dict(warmup_cycles=3,baseline=base,final=last,private_growth=growth,
                private_growth_within_10_percent=growth<=.10,
                handle_medians_not_increased=all(last[k]<=base[k] for k in ("handles","gdi","user_objects")),
                measured_process_cpu_seconds=(samples[-1]["cpu_100ns"]-samples[0]["cpu_100ns"])/10_000_000)


def hour_diagnostics(rows):
    # Additional observations, not new thresholds or proof of physical output.
    def quantiles(values):
        ordered=sorted(values)
        return {str(p):ordered[(len(ordered)*p+99)//100-1] for p in (50,95,99,100)}
    starts=[r["elapsed_ms"]-r["action_ms"] for r in rows]
    stable=rows[3:]
    return dict(action_ms=quantiles([r["action_ms"] for r in rows]),
                cycle_start_gap_ms=quantiles([b-a for a,b in zip(starts,starts[1:])]),
                peak_after_warmup={k:max(r[k] for r in stable) for k in COUNTERS},
                per_minute=[dict(first_cycle=group[0]["cycle"],last_cycle=group[-1]["cycle"],
                                 median={k:statistics.median(r[k] for r in group) for k in COUNTERS})
                            for i in range(0,len(stable),12) if (group:=stable[i:i+12])],
                physical_latency_measured=False)


def binding(hour, eight_hours, source_commit, portable_sha256, github_long=False):
    require(all(type(mode) is bool for mode in (hour,eight_hours,github_long))
            and sum((hour,eight_hours,github_long))<=1,"Invalid soak profile")
    if eight_hours or github_long:
        require(isinstance(source_commit,str) and re.fullmatch("[0-9a-f]{40}",source_commit)
                and isinstance(portable_sha256,str) and re.fullmatch("[0-9a-f]{64}",portable_sha256),
                "Long mode needs the exact independently confirmed candidate SHA and archive SHA-256")
        return source_commit,portable_sha256,GITHUB_LONG_SECONDS if github_long else EIGHT_HOUR_SECONDS
    require(source_commit is None and portable_sha256 is None,"Overrides require a long mode")
    return (HOUR_SOURCE,HOUR_SHA,HOUR_SECONDS) if hour else (SOURCE,SHA,SECONDS)


def inspect_runtime_journal(raw,source,cycles):
    # The actual Neon writer stores a SHA-bound header and fixed-sized
    # records. Recheck it independently; do not infer physical audio from it.
    header_size,record_size=73,70
    require(len(raw)>header_size and (len(raw)-header_size)%record_size==0
            and raw[:8]==b"PNDIAG01" and raw[8:28].hex()==source
            and raw[28:31]==bytes((3,18,7)) and raw[32]==1
            and hashlib.sha256(raw[:41]).digest()==raw[41:73],"Wrong runtime journal header")
    transitions={2:0,3:0,4:0}
    previous=None
    records=(len(raw)-header_size)//record_size
    for i in range(records):
        at=header_size+i*record_size
        data=raw[at:at+38]
        kind,phase=data[16:18]
        wanted=(1,) if i==0 else (3,) if i+1==records else (2,)
        require(kind in wanted and phase<=9 and data[34:38]==b"\x00"*4
                and int.from_bytes(data[:8],"little")==i+1
                and hashlib.sha256(data).digest()==raw[at+38:at+70],"Missing, corrupt or dropped runtime event")
        if phase!=previous and phase in transitions:
            transitions[phase]+=1
        previous=phase
    require(transitions[2]>=cycles*2 and transitions[3]>=cycles and transitions[4]>=cycles,
            "Runtime journal does not cover every observed transport cycle")
    return dict(records=records,playing_transitions=transitions[2],
                paused_transitions=transitions[3],stopped_transitions=transitions[4])


def verify(archive,evidence,*,hour=False,eight_hours=False,github_long=False,
           source_commit=None,portable_sha256=None):
    source,sha,seconds=binding(hour,eight_hours,source_commit,portable_sha256,github_long)
    portable=portable_input(archive,source)
    require(portable.sha256==sha,"Wrong verified Portable")
    raw=read_file(evidence/"result.json",8*1024*1024)
    report=json.loads(raw)
    log=read_file(evidence/"samples.jsonl",8*1024*1024)
    rows=[json.loads(line) for line in log.splitlines()]
    require(report["schema"]=="pianino.portable.mixed-soak.v1" and report["passed"] is True
            and report["portable"]==zip_binding(portable) and report["requested_seconds"]==seconds
            and type(report["elapsed_ms"]) is int and report["elapsed_ms"]>=seconds*1000-1
            and report["samples"]==rows and report["clean_exits"]==1,"Unconfirmed native run")
    require(all(report[k] is False for k in ("physical_audio","physical_game","full_T24_accepted",
                                              "clean_os_install_verified")),"Invalid acceptance claim")
    require(type(report["pid"]) is int and report["pid"]>0 and type(report["hwnd"]) is int
            and report["hwnd"]>0,"Missing actual owner identity")
    expected=inventory(portable.files)
    require(report["inventory_before"]==report["inventory_after"]==expected
            and report["exe_sha256"]==digest(portable.files["Pianino_Studio.exe"]),
            "Changed package inventory or executable")
    stats=inspect_samples(rows,report["pid"],seconds)
    if hour or eight_hours or github_long:
        require(rows[-1]["elapsed_ms"]<=report["elapsed_ms"]<=seconds*1000+15_000,
                "Invalid complete soak clock")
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
    result=dict(schema=SCHEMA,source_commit=source,portable_sha256=sha,
                actual_seconds=report["elapsed_ms"]/1000,cycles=len(rows),resources=stats,
                report_sha256=digest(raw),samples_sha256=digest(log),capture_sha256=digest(png),
                resource_screen_passed=True,manual_visual_review=False,
                eight_hour_accepted=False,physical_accepted=False,release_accepted=False)
    if hour:
        result.update(profile="one-hour-software",continuous_hour_screen_passed=True,
                      timing_and_resource_observations=hour_diagnostics(rows))
    if eight_hours:
        result.update(profile="eight-hour-software",continuous_eight_hour_screen_passed=True,
                      timing_and_resource_observations=hour_diagnostics(rows))
    if github_long:
        runtime=read_file(evidence/"runtime.pndiag",16*1024*1024)
        require(report.get("runtime_journal")==dict(name="runtime.pndiag",bytes=len(runtime),
                                                   sha256=digest(runtime)),"Runtime journal receipt differs")
        runtime_stats=inspect_runtime_journal(runtime,source,len(rows))
        result.update(profile="github-hosted-5h50-software",continuous_github_long_screen_passed=True,
                      runtime_journal_sha256=digest(runtime),runtime_journal=runtime_stats,
                      job_budget_seconds=21600,minimum_workload_seconds=GITHUB_LONG_SECONDS,
                      timing_and_resource_observations=hour_diagnostics(rows))
    return result


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--archive",type=Path,required=True)
    p.add_argument("--evidence",type=Path,required=True)
    p.add_argument("--report",type=Path,required=True)
    mode=p.add_mutually_exclusive_group()
    mode.add_argument("--hour",action="store_true",help="Use exact pinned one-hour candidate")
    mode.add_argument("--eight-hours",action="store_true",help="Verify an exact 28800-second software soak")
    mode.add_argument("--github-long",action="store_true",help="Verify 21000 seconds of continuous hosted software soak")
    p.add_argument("--source-commit")
    p.add_argument("--portable-sha256")
    a=p.parse_args()
    report=verify(a.archive,a.evidence,hour=a.hour,eight_hours=a.eight_hours,github_long=a.github_long,
                  source_commit=a.source_commit,portable_sha256=a.portable_sha256)
    with a.report.open("x",encoding="utf-8") as out:
        json.dump(report,out,indent=2,allow_nan=False)
        out.write("\n")
    print("MIXED_SOAK_INDEPENDENT_PASS",json.dumps(report),flush=True)
