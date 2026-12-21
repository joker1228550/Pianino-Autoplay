#!/usr/bin/env python3
"""Portable generic Release versus ThinLTO/CGU1 build study, exact MIDI/trace and actual CPU."""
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
import sys
import time
import wave

import dettato_eval as ev
import dettato_instrument_scope as scope

SCHEMA = "pianino-portable-lto-study-v1"
CASES = {
    "pitched-smoke": (16000, 24000, "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30",
                      "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a"),
    "sampled-dusk": (44100, 483777, "6cda79156ecb187a7e163a6e9f68ff16fe1a2b947b1d42a8d95dc8d1acf47a7f",
                     "85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd"),
}
PLAN = tuple((case, round_no, optimized) for case in CASES
             for round_no, order in ((1, (False, True)), (2, (True, False))) for optimized in order)
require = ev.require


def label(case, round_no, optimized):
    return f"{case}.r{round_no}.{'thin' if optimized else 'release'}"


def cpu_stats(path):
    raw=path.read_text(encoding="ascii")
    if raw.startswith("{"):
        row=json.loads(raw)
        require(set(row)=={"schema","user_100ns","kernel_100ns","peak_working_set_bytes","terminal_peak_confirmed"}
                and row["schema"]=="pianino-win-process-times-v1"
                and row["terminal_peak_confirmed"] is True
                and all(type(row[k]) is int and row[k]>=0 for k in
                        ("user_100ns","kernel_100ns","peak_working_set_bytes"))
                and row["user_100ns"]+row["kernel_100ns"]>0
                and row["peak_working_set_bytes"]>0,"Invalid terminal Windows process counters")
        user,system=row["user_100ns"]/10_000_000,row["kernel_100ns"]/10_000_000
        return dict(user_seconds=user,system_seconds=system,cpu_seconds=user+system,
                    peak_rss_kib=(row["peak_working_set_bytes"]+1023)//1024)
    fields = raw.splitlines()
    require(len(fields)==3 and all(re.fullmatch(r"[0-9]+\.[0-9]{2}", f) for f in fields[:2])
            and re.fullmatch(r"[0-9]+",fields[2]),"Invalid GNU time receipt")
    user, system = map(float, fields[:2])
    rss = int(fields[2])
    require(math.isfinite(user+system) and user+system>0 and rss>0,"Invalid CPU/RSS")
    return dict(user_seconds=user,system_seconds=system,cpu_seconds=user+system,peak_rss_kib=rss)


def windows_process(argv,evidence,name,env,timeout=1200):
    """Retain a real process handle across exit for kernel CPU and peak memory.

    No sampled or wall-clock substitute for GetProcessTimes. Missing terminal
    peak working set makes the performance gate incomplete, not a pass.
    """
    import ctypes as c
    from ctypes import wintypes as w

    class Counters(c.Structure):
        _fields_=[("cb",w.DWORD),("PageFaultCount",w.DWORD)]+[
            (field,c.c_size_t) for field in ("PeakWorkingSetSize","WorkingSetSize",
            "QuotaPeakPagedPoolUsage","QuotaPagedPoolUsage","QuotaPeakNonPagedPoolUsage",
            "QuotaNonPagedPoolUsage","PagefileUsage","PeakPagefileUsage")]

    def api(dll,name,result,*args):
        fn=getattr(dll,name)
        fn.restype,fn.argtypes=result,args
        return fn

    kernel=c.WinDLL("kernel32",use_last_error=True)
    psapi=c.WinDLL("psapi",use_last_error=True)
    open_process=api(kernel,"OpenProcess",w.HANDLE,w.DWORD,w.BOOL,w.DWORD)
    close_handle=api(kernel,"CloseHandle",w.BOOL,w.HANDLE)
    get_pid=api(kernel,"GetProcessId",w.DWORD,w.HANDLE)
    get_times=api(kernel,"GetProcessTimes",w.BOOL,w.HANDLE,*([c.POINTER(w.FILETIME)]*4))
    get_memory=api(psapi,"GetProcessMemoryInfo",w.BOOL,w.HANDLE,c.POINTER(Counters),w.DWORD)
    start=time.monotonic()
    timed_out=False
    peak=0
    counters=None
    with (evidence/(name+".stdout.txt")).open("xb") as out,(evidence/(name+".stderr.txt")).open("xb") as err:
        child=subprocess.Popen(list(map(str,argv)),stdout=out,stderr=err,env=env)
        handle=None
        try:
            handle=open_process(0x00100410,False,child.pid)
            require(handle and get_pid(handle)==child.pid,"Cannot retain actual Windows process")
            def query():
                row=Counters()
                row.cb=c.sizeof(row)
                return int(row.PeakWorkingSetSize) if get_memory(handle,c.byref(row),row.cb) else 0
            while child.poll() is None:
                peak=max(peak,query())
                if time.monotonic()-start>=timeout:
                    timed_out=True
                    child.kill()
                    break
                time.sleep(.025)
            code=child.wait(timeout=10)
            elapsed=time.monotonic()-start
            terminal=query()
            creation,exit_time,kernel_time,user_time=[w.FILETIME() for _ in range(4)]
            require(get_times(handle,c.byref(creation),c.byref(exit_time),
                              c.byref(kernel_time),c.byref(user_time)),"Missing final Windows process CPU time")
            ticks=lambda ft:(ft.dwHighDateTime<<32)|ft.dwLowDateTime
            counters=dict(schema="pianino-win-process-times-v1",
                          user_100ns=ticks(user_time),kernel_100ns=ticks(kernel_time),
                          peak_working_set_bytes=max(peak,terminal),
                          terminal_peak_confirmed=terminal>0 and terminal>=peak)
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=10)
            if handle:
                require(close_handle(handle),"Retained process handle did not close")
    time_path=evidence/(name+".time.txt")
    with time_path.open("x",encoding="ascii",newline="\n") as out:
        out.write(json.dumps(counters,allow_nan=False)+"\n")
    process=dict(exit_code=code,timeout=timed_out,wall_seconds=elapsed,
                 peak_rss_kib=(counters["peak_working_set_bytes"]+1023)//1024,
                 peak_memory_metric="windows-peak-working-set",
                 peak_memory_final_read=counters["terminal_peak_confirmed"])
    ev.write_json(evidence/(name+".measurement.json"),process)
    require(code==0 and not timed_out,"Windows native study failed: "+name)
    cpu_stats(time_path)
    return process,(evidence/(name+".stdout.txt")).read_text(encoding="utf-8")


def windows_graph(work,host,thin_host):
    evidence=work/"evidence"
    models=ev.verify_models(work/"models")
    env=scope.clean_environment(os.environ)
    for mode,binary in (("release",host),("thin",thin_host)):
        checks={}
        for flag,name,marker in (
            ("--dettato-check-models","containers","status=verified-dettato-containers;inference=none;writes=none"),
            ("--dettato-check-graph","graphs","status=verified-dettato-four-graphs;inference=none;writes=none")):
            process,stdout=windows_process([binary,flag,work/"models"],evidence,
                                            mode+"-graph-"+name,env,180)
            lines=stdout.splitlines()
            require(len(lines)==5 and lines[-1]==marker,"Invalid Windows graph receipt")
            names=[]
            for line in lines[:-1]:
                m=re.fullmatch(r"model=([a-z-]+);tensors=([0-9]+);data\.bytes=([0-9]+)",line)
                require(m and int(m[2])>0 and int(m[3])>0,"Invalid tensor receipt")
                names.append(m[1])
            require(names==[p[0] for p in ev.PINS],"Wrong original model order")
            checks[name]=dict(process,tensor_receipts=lines[:-1])
        path=evidence/("graph-verification.json" if mode=="release" else "thin-graph-verification.json")
        ev.write_json(path,dict(passed=True,inference=False,checks=checks))
    require(ev.verify_models(work/"models")==models,"Model mutated during graph inspection")
    a=scope.read_json(evidence/"graph-verification.json")
    b=scope.read_json(evidence/"thin-graph-verification.json")
    require(all(a["checks"][k]["tensor_receipts"]==b["checks"][k]["tensor_receipts"]
                for k in a["checks"]),"Build graph receipts differ")


def run_one(argv,evidence,name,optimized,timeout=300):
    env = scope.clean_environment(os.environ)
    env.update(PIANINO_DETTATO_CPU_LIMIT="4",PIANINO_DETTATO_DENSE_KERNEL="wide",LC_ALL="C")
    if sys.platform=="win32":
        windows_process(argv,evidence,name,env,timeout=timeout)
        return
    start=time.monotonic()
    with (evidence/(name+".stdout.txt")).open("xb") as out, (evidence/(name+".stderr.txt")).open("xb") as err:
        child=subprocess.Popen(["/usr/bin/time","-f","%U\n%S\n%M","-o",
                                str(evidence/(name+".time.txt")),*map(str,argv)],
                               stdout=out,stderr=err,env=env,start_new_session=True)
        timed_out=False
        try:
            code=child.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out=True
            os.killpg(child.pid,signal.SIGKILL)
            code=child.wait()
    wall=time.monotonic()-start
    require(code==0 and not timed_out,"Native study failed: "+name)
    stats=cpu_stats(evidence/(name+".time.txt"))
    ev.write_json(evidence/(name+".measurement.json"),dict(exit_code=code,timeout=timed_out,
                         wall_seconds=wall,peak_rss_kib=stats["peak_rss_kib"]))


def inspect(evidence,case,round_no,optimized):
    rate,frames,source_sha,midi_sha=CASES[case]
    name=label(case,round_no,optimized)
    files={}
    for ext in (".mid",".stderr.txt",".stdout.txt",".time.txt",".measurement.json"):
        p=evidence/(name+ext)
        require(p.is_file() and not p.is_symlink() and 0<p.stat().st_size<=32*1024*1024,
                "Missing bounded evidence "+p.name)
        files[ext]=ev.digest(p)
    process=scope.read_json(evidence/(name+".measurement.json"))
    scope.process_succeeded(process,name)
    time_path=evidence/(name+".time.txt")
    cpu=cpu_stats(time_path)
    windows=time_path.read_text(encoding="ascii").startswith("{")
    require(cpu["peak_rss_kib"]==process["peak_rss_kib"],"RSS mismatch")
    if windows:
        require(process["peak_memory_metric"]=="windows-peak-working-set"
                and process["peak_memory_final_read"] is True,"Incomplete terminal Windows memory")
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
    trace=ev.trace_identity(lines,diag["segment_receipts"][0])
    require(trace,"Missing exact trace")
    config={field:diag.get(field) for field,_ in ev.EXACT_SWITCHES.values()}
    require(all(v is not None for v in config.values()),"Missing CPU controls")
    layers=diag["layer_profiles"]
    require(layers and all(x["failed"]==0 for x in layers.values()),"Failed layer")
    return dict(case=case,round=round_no,optimized=optimized,source_sha256=source_sha,midi_sha256=midi_sha,
                process=process,cpu=cpu,configuration=config,
                status=status,geometry=geometry,segment_receipts=diag["segment_receipts"],
                stitch_receipt=diag["stitch_receipt"],stage_sequence=[s["stage"] for s in diag["stages"]],
                trace_sha256=hashlib.sha256(("\n".join(trace)+"\n").encode()).hexdigest(),
                layer_calls={k:v["calls"] for k,v in layers.items()},files=files,
                cpu_clock="windows-get-process-times-100ns" if windows else "linux-gnu-time")


def summarize(rows):
    require([(r["case"],r["round"],r["optimized"]) for r in rows]==list(PLAN),"Study order changed")
    cases={}
    for case in CASES:
        cohort=[r for r in rows if r["case"]==case]
        base=cohort[0]
        for row in cohort:
            for field in ("source_sha256","midi_sha256","configuration","status","geometry",
                          "segment_receipts","stitch_receipt","stage_sequence","trace_sha256","layer_calls"):
                require(row[field]==base[field],"Exact model output differs: "+field)
            scope.process_succeeded(row["process"],case)
            cpu=row["cpu"]
            require(all(type(cpu[k]) in (int,float) and math.isfinite(cpu[k]) and cpu[k]>=0
                        for k in ("user_seconds","system_seconds","cpu_seconds"))
                    and cpu["cpu_seconds"]==cpu["user_seconds"]+cpu["system_seconds"]
                    and cpu["cpu_seconds"]>0 and cpu["peak_rss_kib"]==row["process"]["peak_rss_kib"],
                    "Invalid CPU identity")
        comparisons=[]
        for round_no in (1,2):
            a,b=[next(r for r in cohort if r["round"]==round_no and r["optimized"] is mode)
                 for mode in (False,True)]
            cpu_gain=1-b["cpu"]["cpu_seconds"]/a["cpu"]["cpu_seconds"]
            wall_gain=1-b["process"]["wall_seconds"]/a["process"]["wall_seconds"]
            comparisons.append(dict(round=round_no,cpu_gain=cpu_gain,wall_gain=wall_gain,
                qualifies=b["cpu"]["cpu_seconds"]<=.97*a["cpu"]["cpu_seconds"]
                    and b["process"]["wall_seconds"]<=.97*a["process"]["wall_seconds"]
                    and b["process"]["peak_rss_kib"]<=1.01*a["process"]["peak_rss_kib"]))
        cases[case]=dict(rounds=comparisons,
            median_cpu_seconds={str(mode).lower():statistics.median(r["cpu"]["cpu_seconds"] for r in cohort if r["optimized"] is mode) for mode in (False,True)},
            median_wall_seconds={str(mode).lower():statistics.median(r["process"]["wall_seconds"] for r in cohort if r["optimized"] is mode) for mode in (False,True)})
    return dict(cases=cases,exact_output=True,
                candidate_qualifies=all(r["qualifies"] for c in cases.values() for r in c["rounds"]),
                process_cpu_user_plus_system=True,minimum_gain=.03,maximum_rss_growth=.01,
                real_recording_speedup_verified=False,production_default_changed=False,promoted=False)


def readback(evidence):
    host=scope.read_json(evidence/"build-hosts.json")
    require(host["schema"]=="pianino-portable-lto-hosts-v1"
            and re.fullmatch(r"[0-9a-f]{40}",host["source_commit"])
            and set(host["builds"])=={"release","thin"}
            and host["profiles"]=={"release":{"lto":"false","codegen_units":16},
                                   "thin":{"lto":"thin","codegen_units":1}}
            and host["overflow_checks"] is True and host["target_cpu"]=="generic",
            "Invalid build identity")
    for value in host["builds"].values():
        require(re.fullmatch(r"[0-9a-f]{64}",value["sha256"])
                and type(value["bytes"]) is int and value["bytes"]>0,"Invalid executable receipt")
    require(host["builds"]["release"]["sha256"]!=host["builds"]["thin"]["sha256"],"Builds not distinct")
    require(scope.read_json(evidence/"graph-verification.json")["passed"] is True,"Missing verified graph")
    graphs=scope.read_json(evidence/"thin-graph-verification.json")
    require(graphs["passed"] is True,"Missing candidate graph verification")
    rows=[inspect(evidence,*arm) for arm in PLAN]
    clocks={r["cpu_clock"] for r in rows}
    require(len(clocks)==1,"Mixed process clocks")
    require(host.get("platform","linux")==("windows" if "windows-get-process-times-100ns" in clocks else "linux"),
            "Executable/measurement platform mismatch")
    return dict(schema=SCHEMA,host=host,model_lock_sha256=ev.LOCK,planned_processes=8,retries=0,
                arms=rows,**summarize(rows))


def measure(work,host,thin_host,host_receipt):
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
    hosts={"release":host,"thin":thin_host}
    def intact():
        return all(binding["builds"][key]==dict(sha256=ev.digest(value),bytes=value.stat().st_size)
                   for key,value in hosts.items())
    require(intact(),"Build executable differs")
    ev.write_json(evidence/"build-hosts.json",binding)
    for case,round_no,optimized in PLAN:
        name=label(case,round_no,optimized)
        selected=hosts["thin" if optimized else "release"]
        require(intact(),"Build changed before execution")
        run_one([selected,"--dettato-native-trace",work/"models",wavs[case],evidence/(name+".mid")],
                evidence,name,optimized)
        inspect(evidence,case,round_no,optimized)
    require(ev.verify_models(work/"models")==models and intact()
            and all(ev.digest(path)==CASES[case][2] for case,path in wavs.items()),"Input mutated")
    report=readback(evidence)
    ev.write_json(evidence/"portable-lto-result.json",report)
    print("PORTABLE_LTO_MEASURED",json.dumps({"cases":report["cases"],"candidate_qualifies":report["candidate_qualifies"]}),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="action",required=True)
    m=sub.add_parser("measure")
    for k in ("work","host","thin-host","host-receipt"):
        m.add_argument("--"+k,type=Path,required=True)
    g=sub.add_parser("windows-graphs")
    for k in ("work","host","thin-host"):
        g.add_argument("--"+k,type=Path,required=True)
    r=sub.add_parser("readback")
    r.add_argument("--evidence",type=Path,required=True)
    a=p.parse_args()
    if a.action=="measure":
        measure(a.work,a.host,a.thin_host,a.host_receipt)
    elif a.action=="windows-graphs":
        windows_graph(a.work,a.host,a.thin_host)
    else:
        canonical=lambda v:json.dumps(v,sort_keys=True,separators=(",",":"),allow_nan=False)
        require(canonical(readback(a.evidence))==canonical(scope.read_json(a.evidence/"portable-lto-result.json",32*1024*1024)),
                "Independent result differs")
        print("PORTABLE_LTO_READBACK_PASS",flush=True)
