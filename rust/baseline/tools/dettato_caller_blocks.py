#!/usr/bin/env python3
"""Same-binary caller-as-worker CPU study, with actual spawn counts and exact MIDI/trace."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import signal
import statistics
import subprocess
import time
import wave

import dettato_eval as ev
import dettato_instrument_scope as scope

SCHEMA = "pianino-caller-blocks-study-v1"
CASES = {
    "pitched-smoke": (16000, 24000, "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30",
                      "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a"),
    "sampled-dusk": (44100, 483777, "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f",
                     "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd"),
}
PLAN = tuple((case, round_no, caller) for case in CASES
             for round_no, order in ((1, (False, True)), (2, (True, False))) for caller in order)
require = ev.require


def label(case, round_no, caller):
    return f"{case}.r{round_no}.{'caller' if caller else 'spawn'}"


def cpu_stats(path):
    fields = path.read_text(encoding="ascii").splitlines()
    require(len(fields)==3 and all(re.fullmatch(r"[0-9]+\.[0-9]{2}", f) for f in fields[:2])
            and re.fullmatch(r"[0-9]+",fields[2]),"Invalid GNU time receipt")
    user, system = map(float, fields[:2])
    rss = int(fields[2])
    require(math.isfinite(user+system) and user+system>0 and rss>0,"Invalid CPU/RSS")
    return dict(user_seconds=user,system_seconds=system,cpu_seconds=user+system,peak_rss_kib=rss)


def run_one(argv,evidence,name,caller):
    env = scope.clean_environment(os.environ)
    env.update(PIANINO_DETTATO_CPU_LIMIT="4",PIANINO_DETTATO_DENSE_KERNEL="wide",
               PIANINO_DETTATO_CALLER_BLOCKS="1" if caller else "0",LC_ALL="C")
    start=time.monotonic()
    with (evidence/(name+".stdout.txt")).open("xb") as out, (evidence/(name+".stderr.txt")).open("xb") as err:
        child=subprocess.Popen(["/usr/bin/time","-f","%U\n%S\n%M","-o",
                                str(evidence/(name+".time.txt")),*map(str,argv)],
                               stdout=out,stderr=err,env=env,start_new_session=True)
        timed_out=False
        try:
            code=child.wait(timeout=300)
        except subprocess.TimeoutExpired:
            timed_out=True
            os.killpg(child.pid,signal.SIGKILL)
            code=child.wait()
    wall=time.monotonic()-start
    require(code==0 and not timed_out,"Native study failed: "+name)
    stats=cpu_stats(evidence/(name+".time.txt"))
    ev.write_json(evidence/(name+".measurement.json"),dict(exit_code=code,timeout=timed_out,
                         wall_seconds=wall,peak_rss_kib=stats["peak_rss_kib"]))


def check_counts(row,caller):
    require(set(row)=={"caller_blocks_study","caller","calls","partitions","spawned","inline"}
            and row["caller_blocks_study"]=="v1" and row["caller"] is caller,
            "Incorrect caller mode receipt")
    for k in ("calls","partitions","spawned","inline"):
        require(type(row[k]) is int and row[k]>=0,"Invalid worker counter")
    n=row["calls"]
    require(n>0 and 2*n<=row["partitions"]<=4*n
            and row["inline"]==(n if caller else 0)
            and row["spawned"]+row["inline"]==row["partitions"],"Invalid worker count identity")


def inspect(evidence,case,round_no,caller):
    rate,frames,source_sha,midi_sha=CASES[case]
    name=label(case,round_no,caller)
    files={}
    for ext in (".mid",".stderr.txt",".stdout.txt",".time.txt",".measurement.json"):
        p=evidence/(name+ext)
        require(p.is_file() and not p.is_symlink() and 0<p.stat().st_size<=32*1024*1024,
                "Missing bounded evidence "+p.name)
        files[ext]=ev.digest(p)
    process=scope.read_json(evidence/(name+".measurement.json"))
    scope.process_succeeded(process,name)
    cpu=cpu_stats(evidence/(name+".time.txt"))
    require(cpu["peak_rss_kib"]==process["peak_rss_kib"],"RSS mismatch")
    midi=evidence/(name+".mid")
    require(ev.digest(midi)==midi_sha,"Historical pinned MIDI differs")
    notes=ev.inspect_native_smf(midi.read_bytes(),frames/rate)["notes"]
    status=scope.read_json(evidence/(name+".stdout.txt"))
    require(status==dict(status="completed",engine="dettato-native",source_rate=rate,
                         segments=1,notes=len(notes)),"Wrong native status")
    log=evidence/(name+".stderr.txt")
    diag=ev.native_diagnostics(log)
    geometry=ev.validate_source_geometry(diag,frames,rate,len(notes))
    require(diag["dense_kernel"]=="wide" and diag["kernel_mode"]=="forced"
            and diag["worker_cap"]==4,"Unexpected CPU control configuration")
    lines=log.read_text(encoding="utf-8").splitlines()
    counts=[scope.parse_json(l) for l in lines if l.startswith("{") and '"caller_blocks_study"' in l]
    require(len(counts)==1,"Missing/duplicate worker receipt")
    check_counts(counts[0],caller)
    trace=ev.trace_identity(lines,diag["segment_receipts"][0])
    require(trace,"Missing exact trace")
    config={field:diag.get(field) for field,_ in ev.EXACT_SWITCHES.values()}
    require(all(v is not None for v in config.values()),"Missing CPU controls")
    layers=diag["layer_profiles"]
    require(layers and all(x["failed"]==0 for x in layers.values()),"Failed layer")
    return dict(case=case,round=round_no,caller=caller,source_sha256=source_sha,midi_sha256=midi_sha,
                process=process,cpu=cpu,worker_counts=counts[0],configuration=config,
                status=status,geometry=geometry,segment_receipts=diag["segment_receipts"],
                stitch_receipt=diag["stitch_receipt"],stage_sequence=[s["stage"] for s in diag["stages"]],
                trace_sha256=hashlib.sha256(("\n".join(trace)+"\n").encode()).hexdigest(),
                layer_calls={k:v["calls"] for k,v in layers.items()},files=files)


def summarize(rows):
    require([(r["case"],r["round"],r["caller"]) for r in rows]==list(PLAN),"Study order changed")
    cases={}
    for case in CASES:
        cohort=[r for r in rows if r["case"]==case]
        base=cohort[0]
        for row in cohort:
            check_counts(row["worker_counts"],row["caller"])
            for field in ("source_sha256","midi_sha256","configuration","status","geometry",
                          "segment_receipts","stitch_receipt","stage_sequence","trace_sha256","layer_calls"):
                require(row[field]==base[field],"Exact model output differs: "+field)
            for key in ("calls","partitions"):
                require(row["worker_counts"][key]==base["worker_counts"][key],"Changed logical workload")
            scope.process_succeeded(row["process"],case)
            cpu=row["cpu"]
            require(all(type(cpu[k]) in (int,float) and math.isfinite(cpu[k]) and cpu[k]>=0
                        for k in ("user_seconds","system_seconds","cpu_seconds"))
                    and cpu["cpu_seconds"]==cpu["user_seconds"]+cpu["system_seconds"]
                    and cpu["cpu_seconds"]>0 and cpu["peak_rss_kib"]==row["process"]["peak_rss_kib"],
                    "Invalid CPU identity")
        comparisons=[]
        for round_no in (1,2):
            a,b=[next(r for r in cohort if r["round"]==round_no and r["caller"] is mode)
                 for mode in (False,True)]
            cpu_gain=1-b["cpu"]["cpu_seconds"]/a["cpu"]["cpu_seconds"]
            wall_gain=1-b["process"]["wall_seconds"]/a["process"]["wall_seconds"]
            saved=a["worker_counts"]["spawned"]-b["worker_counts"]["spawned"]
            require(saved==a["worker_counts"]["calls"],"Expected one fewer launch per call")
            comparisons.append(dict(round=round_no,spawned_before=a["worker_counts"]["spawned"],
                spawned_after=b["worker_counts"]["spawned"],threads_not_created=saved,
                cpu_gain=cpu_gain,wall_gain=wall_gain,
                qualifies=b["cpu"]["cpu_seconds"]<=.97*a["cpu"]["cpu_seconds"]
                    and b["process"]["wall_seconds"]<=.97*a["process"]["wall_seconds"]
                    and b["process"]["peak_rss_kib"]<=1.01*a["process"]["peak_rss_kib"]))
        cases[case]=dict(rounds=comparisons,
            median_cpu_seconds={str(mode).lower():statistics.median(r["cpu"]["cpu_seconds"] for r in cohort if r["caller"] is mode) for mode in (False,True)},
            median_wall_seconds={str(mode).lower():statistics.median(r["process"]["wall_seconds"] for r in cohort if r["caller"] is mode) for mode in (False,True)})
    return dict(cases=cases,exact_output=True,thread_launch_reduction_verified=True,
                candidate_qualifies=all(r["qualifies"] for c in cases.values() for r in c["rounds"]),
                process_cpu_user_plus_system=True,minimum_gain=.03,maximum_rss_growth=.01,
                real_recording_speedup_verified=False,production_default_changed=False,promoted=False)


def readback(evidence):
    host=scope.read_json(evidence/"lane-profile-host.json")
    require(host["schema"]=="pianino-lane-profile-host-v1"
            and re.fullmatch(r"[0-9a-f]{40}",host["source_commit"])
            and re.fullmatch(r"[0-9a-f]{64}",host["sha256"])
            and type(host["bytes"]) is int and host["bytes"]>0,"Invalid executable receipt")
    require(scope.read_json(evidence/"graph-verification.json")["passed"] is True,"Missing verified graph")
    rows=[inspect(evidence,*arm) for arm in PLAN]
    return dict(schema=SCHEMA,host=host,model_lock_sha256=ev.LOCK,planned_processes=8,retries=0,
                arms=rows,**summarize(rows))


def measure(work,host,host_receipt):
    evidence=work/"evidence"
    cohort=scope.read_json(evidence/"corpus.json")
    require([r["id"] for r in cohort]==list(CASES),"Changed study cohort")
    wavs={}
    for row in cohort:
        case=row["id"]
        rate,frames,source_sha,_=CASES[case]
        path=work/"corpus"/(case+".wav")
        require(row["file"]==path.name and row["source_sha256"]==source_sha
                and ev.digest(path)==source_sha and row["rate"]==rate
                and row["seconds"]==frames/rate,"Source differs")
        with wave.open(str(path),"rb") as reader:
            require(reader.getparams()[:5]==(1,2,rate,frames,"NONE"),"Source clock differs")
        wavs[case]=path
    models=ev.verify_models(work/"models")
    require(scope.read_json(evidence/"graph-verification.json")["passed"] is True,"Graph check failed")
    binding=scope.read_json(host_receipt)
    require(binding["sha256"]==ev.digest(host) and binding["bytes"]==host.stat().st_size,"Host differs")
    ev.write_json(evidence/"lane-profile-host.json",binding)
    for case,round_no,caller in PLAN:
        name=label(case,round_no,caller)
        run_one([host,"--dettato-native-trace",work/"models",wavs[case],evidence/(name+".mid")],
                evidence,name,caller)
        inspect(evidence,case,round_no,caller)
    require(ev.verify_models(work/"models")==models and ev.digest(host)==binding["sha256"]
            and all(ev.digest(path)==CASES[case][2] for case,path in wavs.items()),"Input mutated")
    report=readback(evidence)
    ev.write_json(evidence/"caller-blocks-result.json",report)
    print("CALLER_BLOCKS_MEASURED",json.dumps({"cases":report["cases"],"candidate_qualifies":report["candidate_qualifies"]}),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="action",required=True)
    m=sub.add_parser("measure")
    for k in ("work","host","host-receipt"):
        m.add_argument("--"+k,type=Path,required=True)
    r=sub.add_parser("readback")
    r.add_argument("--evidence",type=Path,required=True)
    a=p.parse_args()
    if a.action=="measure":
        measure(a.work,a.host,a.host_receipt)
    else:
        canonical=lambda v:json.dumps(v,sort_keys=True,separators=(",",":"),allow_nan=False)
        require(canonical(readback(a.evidence))==canonical(scope.read_json(a.evidence/"caller-blocks-result.json",32*1024*1024)),
                "Independent result differs")
        print("CALLER_BLOCKS_READBACK_PASS",flush=True)
