#!/usr/bin/env python3
"""Independent readback of the exact P09 focused Windows benchmark.

No inference, playback or device access. Retained successful Rust test logs
prove the original equality assertions executed; raw PCM was not retained.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
from statistics import median

SCHEMA="pianino-p09-focused-independent-v1"
COMMIT="ab2796c014a9de41999356e2a7f533a2b0ae58e3"
LIMIT=256*1024
U64=(1<<64)-1


def require(ok,message):
    if not ok:
        raise ValueError(message)


def read(root,name):
    path=root/name
    require(path.is_file() and not path.is_symlink()
            and 0<path.stat().st_size<=LIMIT,"Missing bounded receipt: "+name)
    raw=path.read_bytes()
    return raw.decode("utf-8"),sha256(raw).hexdigest()


def parse_fields(line,pattern):
    m=re.fullmatch(pattern,line)
    require(m is not None,"Invalid benchmark record")
    result={}
    for k,v in m.groupdict().items():
        if v in ("true","false"):
            result[k]=v=="true"
        elif v.isdecimal():
            result[k]=int(v)
            require(result[k]<=U64,"Counter exceeds u64")
        else:
            result[k]=v
    return result


def records(log,prefix,trial_pattern,result_pattern,name,count):
    # The first println may be appended to libtest's "test path ... ".
    # All other markers must be whole records, never arbitrary substrings.
    trial_rows=[]
    results=[]
    successes=[]
    harness=[]
    for line in log.splitlines():
        if line.startswith("test result:"):
            successes.append(line)
        if line.startswith("test ") and name in line:
            harness.append(line)
        if prefix+"_TRIAL " in line:
            trial_rows.append(parse_fields(line,trial_pattern))
        if prefix+"_RESULT " in line:
            results.append(parse_fields(line,result_pattern))
    require(len(harness)==1 and len(successes)==1 and re.fullmatch(
        r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9.]+s",
        successes[0]) is not None,"Original benchmark test did not complete successfully")
    require(len(trial_rows)==2*count and len(results)==1,"Incomplete trial inventory")
    return trial_rows,results[0]


def validate_order(rows,field,count,first):
    expected=[(i,arm) for i in range(count)
              for arm in ((first,not first) if i%2==0 else (not first,first))]
    require([(r["trial"],r[field]) for r in rows]==expected,"Changed paired A/B order")


def mid(rows,key):
    return int(median(r[key] for r in rows))


def ratio(a,b):
    require(a>0 and b>0,"Unresolved positive counter")
    return dict(before=a,after=b,reduction_percent=100*(a-b)/a)


def cpu(log):
    prefix="P09_CPU"
    rows,saved=records(log,prefix,
        r"(?:test [A-Za-z0-9_:]+ \.\.\. )?P09_CPU_TRIAL trial=(?P<trial>[0-9]+) legacy=(?P<legacy>true|false) wall_us=(?P<wall_us>[0-9]+) thread_cpu_ns=(?P<thread_cpu_ns>[0-9]+) cycles=(?P<cycles>[0-9]+) polls=(?P<polls>[0-9]+)",
        r"P09_CPU_RESULT baseline_cpu_ns=(?P<baseline_cpu_ns>[0-9]+) optimized_cpu_ns=(?P<optimized_cpu_ns>[0-9]+) baseline_cycles=(?P<baseline_cycles>[0-9]+) optimized_cycles=(?P<optimized_cycles>[0-9]+) baseline_polls=(?P<baseline_polls>[0-9]+) optimized_polls=(?P<optimized_polls>[0-9]+) trials=(?P<trials>[0-9]+) scope=(?P<scope>paused_control_only)",
        "measured_paused_preview_polling",3)
    validate_order(rows,"legacy",3,True)
    require(all(4_000_000<=r["wall_us"]<=8_000_000 and r["cycles"]>0 and r["polls"]>0
                and r["thread_cpu_ns"]%100==0
                and r["thread_cpu_ns"]<=r["wall_us"]*1000 for r in rows),
            "Invalid actual paused-thread counters or coverage")
    a=[r for r in rows if r["legacy"]]
    b=[r for r in rows if not r["legacy"]]
    expected=dict(baseline_cpu_ns=mid(a,"thread_cpu_ns"),optimized_cpu_ns=mid(b,"thread_cpu_ns"),
                  baseline_cycles=mid(a,"cycles"),optimized_cycles=mid(b,"cycles"),
                  baseline_polls=mid(a,"polls"),optimized_polls=mid(b,"polls"),
                  trials=3,scope="paused_control_only")
    require(saved==expected and expected["baseline_polls"]>expected["optimized_polls"],
            "Reported CPU median or required poll reduction differs")
    return dict(rows=rows,summary=expected,cycle_reduction=ratio(expected["baseline_cycles"],expected["optimized_cycles"]),
                poll_reduction=ratio(expected["baseline_polls"],expected["optimized_polls"]),
                cpu_time_reduction=ratio(expected["baseline_cpu_ns"],expected["optimized_cpu_ns"])
                    if expected["baseline_cpu_ns"]>0 and expected["optimized_cpu_ns"]>0 else None,
                cpu_time_resolution_insufficient=not(expected["baseline_cpu_ns"]>0 and expected["optimized_cpu_ns"]>0),
                every_pair_cycles_improved=all(x["cycles"]>y["cycles"] for x,y in zip(a,b,strict=True)))


def codec(log,ogg):
    if ogg:
        prefix,field,n,opens,first,base,scope,name=("P09_OGG_PLAN","rebuild",5,4,True,
            "fresh_ns","reopen_first_block","measured_ogg_plan_reuse")
    else:
        prefix,field,n,opens,first,base,scope,name=("P09_PREVIEW_REUSE","reuse",3,2,False,
            "full_ns","verified_prepare_first_block","measured_verified_native_preview_reuse")
    rows,saved=records(log,prefix,
        rf"(?:test [A-Za-z0-9_:]+ \.\.\. )?{prefix}_TRIAL trial=(?P<trial>[0-9]+) {field}=(?P<arm>true|false) elapsed_ns=(?P<elapsed_ns>[0-9]+) opens=(?P<opens>[0-9]+)",
        rf"{prefix}_RESULT {base}=(?P<before>[0-9]+) cached_ns=(?P<after>[0-9]+) trials=(?P<trials>[0-9]+) opens=(?P<opens>[0-9]+) pcm_exact=(?P<pcm_exact>true|false) scope=(?P<scope>{scope})",
        name,n)
    validate_order(rows,"arm",n,first)
    require(all(r["opens"]==opens and r["elapsed_ns"]>0 for r in rows),"Invalid reopen population")
    a=[r for r in rows if r["arm"]==first]
    b=[r for r in rows if r["arm"]!=first]
    expected=dict(before=mid(a,"elapsed_ns"),after=mid(b,"elapsed_ns"),
                  trials=n,opens=opens,pcm_exact=True,scope=scope)
    require(saved==expected,"Reported codec median/PCM gate differs")
    return dict(rows=rows,summary=expected,elapsed_reduction=ratio(expected["before"],expected["after"]),
                every_pair_improved=all(x["elapsed_ns"]>y["elapsed_ns"] for x,y in zip(a,b,strict=True)),
                pcm_equality_assertion_passed=True,raw_pcm_retained=False)


def audit(root):
    hashes={}
    def get(name):
        value,hashes[name]=read(root,name)
        return value
    commit=get("commit.txt").strip()
    require(commit==COMMIT,"Wrong benchmark source commit")
    rustc=get("rustc.txt")
    require(re.search(r"(?m)^release: 1\.88\.0\r?$",rustc)
            and re.search(r"(?m)^host: x86_64-pc-windows-msvc\r?$",rustc),
            "Wrong Windows Rust benchmark host/toolchain")
    return dict(schema=SCHEMA,commit=commit,files=hashes,
                paused_control=cpu(get("p09-cpu.log")),
                ogg_reopen=codec(get("p09-ogg-plan.log"),True),
                verified_preview=codec(get("p09-preview-reuse.log"),False),
                source="retained actual focused Windows Release logs, original assertions",
                raw_pcm_independently_rehashed=False,whole_application_cpu_measured=False,
                active_audio_or_physical_latency_measured=False,release_accepted=False)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder",type=Path)
    p.add_argument("report",type=Path)
    a=p.parse_args()
    report=audit(a.folder)
    with a.report.open("x",encoding="utf-8") as f:
        json.dump(report,f,indent=2,allow_nan=False)
        f.write("\n")
    print("P09_INDEPENDENT",json.dumps(dict(
        cycles=report["paused_control"]["cycle_reduction"],
        polls=report["paused_control"]["poll_reduction"],
        cpu_time=report["paused_control"]["cpu_time_reduction"],
        ogg=report["ogg_reopen"]["elapsed_reduction"],
        preview=report["verified_preview"]["elapsed_reduction"],
        whole_application_cpu_measured=False),allow_nan=False),flush=True)
