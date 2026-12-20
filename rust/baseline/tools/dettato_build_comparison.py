"""Whole-host A/B of generic and AVX2/no-FMA internal research builds.

The caller must check AVX2 on the current machine before compiling and
running the specialized executable. Never installs or publishes either
binary. Uses the same pinned weights and source PCM, serial processes.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import wave

from dettato_eval import (create_corpus, digest, exact_config_matches,
    inspect_native_smf, measured, native_diagnostics, trace_identity,
    validate_source_geometry, verify_models)
from dettato_musicnet_verified import bounded_read
from dettato_policy_audit import KNOWN
from dettato_recording_summary import require
from dettato_corpus import write_json
from dettato_cross_platform import midi_fingerprints, frontend_probe, compare_frontends
import dettato_segment_trace as segment_trace

SMOKE_SOURCE = "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30"
SMOKE_MIDI = "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a"
REAL_TRACK = "musicnet-2628-10718-1249246"


def environment():
    env={k:v for k,v in os.environ.items() if not k.startswith("PIANINO_DETTATO_")}
    env.update(PIANINO_DETTATO_DENSE_KERNEL="wide",PIANINO_DETTATO_LAYER_PROFILE="1",
               PYTHONDONTWRITEBYTECODE="1",HF_HUB_OFFLINE="1")
    return env


def measured_host(argv,evidence,name,timeout,env):
    """Windows uses the kernel's peak working set, not Python RSS samples.

    A live high-water observation is a lower bound unless the terminal
    process query succeeds. Keep that limitation explicit in the receipt.
    """
    if sys.platform!="win32":
        receipt,stdout=measured(argv,evidence,name,timeout,env)
        return dict(receipt,peak_memory_metric="linux-gnu-time-max-rss",
                    peak_memory_final_read=True),stdout
    import ctypes as c
    from ctypes import wintypes as w

    class Counters(c.Structure):
        _fields_=[("cb",w.DWORD),("PageFaultCount",w.DWORD)]+[
            (field,c.c_size_t) for field in ("PeakWorkingSetSize","WorkingSetSize",
            "QuotaPeakPagedPoolUsage","QuotaPagedPoolUsage","QuotaPeakNonPagedPoolUsage",
            "QuotaNonPagedPoolUsage","PagefileUsage","PeakPagefileUsage")]

    kernel=c.WinDLL("kernel32",use_last_error=True)
    psapi=c.WinDLL("psapi",use_last_error=True)
    kernel.OpenProcess.argtypes=(w.DWORD,w.BOOL,w.DWORD)
    kernel.OpenProcess.restype=w.HANDLE
    kernel.CloseHandle.argtypes=(w.HANDLE,)
    kernel.CloseHandle.restype=w.BOOL
    psapi.GetProcessMemoryInfo.argtypes=(w.HANDLE,c.POINTER(Counters),w.DWORD)
    psapi.GetProcessMemoryInfo.restype=w.BOOL
    stdout=evidence/(name+".stdout.txt")
    stderr=evidence/(name+".stderr.txt")
    peak=0
    final=False
    timed_out=False
    start=time.monotonic()
    with stdout.open("xb") as out,stderr.open("xb") as err:
        process=subprocess.Popen(list(map(str,argv)),stdout=out,stderr=err,env=env)
        handle=kernel.OpenProcess(0x0400|0x0010,False,process.pid)
        def query():
            row=Counters()
            row.cb=c.sizeof(row)
            if handle and psapi.GetProcessMemoryInfo(handle,c.byref(row),row.cb):
                return int(row.PeakWorkingSetSize)
            return 0
        try:
            while process.poll() is None:
                peak=max(peak,query())
                if time.monotonic()-start>=timeout:
                    timed_out=True
                    process.kill()
                    break
                time.sleep(.05)
            code=process.wait()
            terminal=query()
            final=terminal>0 and terminal>=peak
            peak=max(peak,terminal)
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            if handle:
                kernel.CloseHandle(handle)
    receipt=dict(exit_code=code,timeout=timed_out,wall_seconds=time.monotonic()-start,
                 peak_rss_kib=(peak+1023)//1024 if peak else None,
                 peak_memory_metric="windows-peak-working-set",
                 peak_memory_final_read=final)
    write_json(evidence/(name+".measurement.json"),receipt)
    print(name,json.dumps(receipt),flush=True)
    return receipt,stdout.read_text(encoding="utf-8",errors="replace")


def decision(base,variant,require_trace=False):
    checks=dict(
        exact_status=base["status"]==variant["status"],
        exact_midi=base["midi_sha256"]==variant["midi_sha256"],
        exact_config=exact_config_matches(base["diagnostics"],variant["diagnostics"],{}),
        exact_segments=base["diagnostics"]["segment_receipts"]==variant["diagnostics"]["segment_receipts"],
        exact_stitch=base["diagnostics"]["stitch_receipt"]==variant["diagnostics"]["stitch_receipt"],
        exact_trace=base["trace_sha256"]==variant["trace_sha256"] and (
            not require_trace or segment_trace.valid_sha(base["trace_sha256"])),
        historical_midi_exact=base["historical_midi_exact"] and variant["historical_midi_exact"])
    a,b=base["process"],variant["process"]
    require(a["wall_seconds"]>0 and b["wall_seconds"]>0
            and type(a["peak_rss_kib"]) is int and a["peak_rss_kib"]>0
            and type(b["peak_rss_kib"]) is int and b["peak_rss_kib"]>0,
            "Invalid isolated process measurement")
    verified=segment_trace.valid_sha(base["trace_sha256"]) and checks["exact_trace"]
    ordinary=verified and (not require_trace or all(
        row.get("trace_kind")=="raw-single-context-v1" for row in (base,variant)))
    result=dict(checks=checks,exact=all(checks.values()),
                same_machine_exact=all(v for k,v in checks.items() if k != "historical_midi_exact"),
                historical_midi_exact=checks["historical_midi_exact"],
                wall_speedup=a["wall_seconds"]/b["wall_seconds"],
                rss_ratio=b["peak_rss_kib"]/a["peak_rss_kib"],
                peak_memory_complete=a.get("peak_memory_final_read",True) and
                                     b.get("peak_memory_final_read",True),
                full_pre_midi_trace_verified=ordinary,
                production_dispatch_changed=False,promoted=False)
    if require_trace:
        result["diagnostic_pre_midi_trace_verified"]=verified and all(
            row.get("trace_kind")=="diagnostic-native-output-bound-v1" for row in (base,variant))
    return result


def run_case(host,models,wav,case,expected,evidence,label,trace):
    name=case["id"]+"-"+label
    midi=evidence/(name+".mid")
    require(digest(wav)==case["source_sha256"],"Input changed before inference")
    with wave.open(str(wav),"rb") as w:
        frames,rate=w.getnframes(),w.getframerate()
        require(w.getsampwidth()==2 and w.getnchannels() in (1,2)
                and rate==case["rate"] and frames/rate==case["seconds"],
                "Wrong input clock")
    receipt,stdout=measured_host([host,"--dettato-native-trace" if trace else "--dettato-native",
                            models,wav,midi],evidence,name,1200,environment())
    require(receipt["exit_code"]==0 and not receipt["timeout"]
            and receipt["peak_rss_kib"] is not None and midi.is_file(),
            "Native comparison process failed")
    status=json.loads(stdout.strip())
    require(status["engine"]=="dettato-native" and status["status"]=="completed"
            and status["source_rate"]==rate,"Invalid process receipt")
    clock=inspect_native_smf(midi.read_bytes(),case["seconds"])
    notes=clock["notes"]
    require(len(notes)==status["notes"],"Native MIDI note count differs")
    log=evidence/(name+".stderr.txt")
    diag=native_diagnostics(log)
    require(diag["dense_kernel"]=="wide" and diag["kernel_mode"]=="forced",
            "Both research builds must use the same Wide operator")
    validate_source_geometry(diag,frames,rate,len(notes))
    require(status["segments"]==len(diag["segment_receipts"]),"Wrong segment count")
    trace_sha=None
    if trace:
        require(len(diag["segment_receipts"])==1,"Trace must be single context")
        lines=trace_identity(log.read_text(encoding="utf-8").splitlines(),diag["segment_receipts"][0])
        trace_sha=hashlib.sha256("\n".join(lines).encode("utf-8")).hexdigest()
    midi_sha=digest(midi)
    require(digest(wav)==case["source_sha256"],"Input changed during inference")
    return dict(process=receipt,status=status,midi_sha256=midi_sha,trace_sha256=trace_sha,
                trace_kind="raw-single-context-v1" if trace else None,
                trace_summary=None,
                diagnostics=diag,historical_midi_exact=midi_sha==expected,
                midi_fingerprints=midi_fingerprints(clock))


def collect_native_trace(host,models,wav,case,baseline):
    # Reuse the already tested opt-in host and its independent canonical SMF
    # decoder. Its MIDI transport is consumed in memory and never retained.
    from dettato_frontend_inference_study import decode_host
    require(host.is_file() and digest(wav)==case["source_sha256"],"Missing native diagnostic input")
    host_sha=digest(host)
    started=time.monotonic()
    result=subprocess.run([str(host),"--native",str(models),str(wav)],capture_output=True,
        text=True,encoding="utf-8",timeout=1200,env=environment(),check=False)
    require(result.returncode==0,"Native diagnostic host failed: "+result.stderr[-500:])
    row,_=decode_host(result.stdout,case,"native")
    trace=segment_trace.bind_research(row,baseline)
    require(digest(wav)==case["source_sha256"] and digest(host)==host_sha,
            "Native diagnostic source or executable changed")
    # No quality decision is made from this repetition; the existing frozen
    # source annotation and historical gates remain independently required.
    row.pop("quality",None)
    baseline.update(trace_kind="diagnostic-native-output-bound-v1",trace_summary=trace,
        trace_sha256=segment_trace.identity(trace),trace_research=row,
        trace_execution=dict(host_sha256=host_sha,source_sha256=case["source_sha256"],
            command="--native",feature="frontend-research",exit_code=0,timeout=False,
            wall_seconds=time.monotonic()-started,ordinary_intermediate_bits_proven=False))


def compare(work,generic,special,output,models=None,generic_trace=None,special_trace=None):
    require(generic.is_file() and special.is_file() and digest(generic)!=digest(special),
            "Expected distinct exact research builds")
    builds={"generic":digest(generic),"avx2-no-fma":digest(special)}
    require(generic_trace is not None and special_trace is not None
            and generic_trace.is_file() and special_trace.is_file(),
            "Both explicit native diagnostic hosts are required")
    trace_hosts={"generic":generic_trace,"avx2-no-fma":special_trace}
    trace_builds={label:digest(host) for label,host in trace_hosts.items()}
    require(len(set(trace_builds.values()))==2,"Expected distinct native diagnostic builds")
    evidence=work/"build-comparison"
    evidence.mkdir()
    models=work/"models" if models is None else models
    verified=verify_models(models)
    graphs={}
    for label,host in (("generic",generic),("avx2-no-fma",special)):
        process,stdout=measured_host([host,"--dettato-check-graph",models],evidence,"graph-"+label,180,environment())
        require(process["exit_code"]==0 and not process["timeout"]
                and stdout.splitlines()[-1]=="status=verified-dettato-four-graphs;inference=none;writes=none",
                "Graph check failed")
        graphs[label]=stdout
    require(graphs["generic"]==graphs["avx2-no-fma"],"Model graph receipts differ")
    corpus,_=bounded_read(work/"evidence"/"corpus.json")
    real=[c for c in corpus if c["id"]==REAL_TRACK]
    require(len(real)==1 and real[0]["source_sha256"] in KNOWN,"Missing fixed real-source control")
    smoke=work/"build-smoke"
    smoke.mkdir()
    (smoke/"evidence").mkdir()
    create_corpus(smoke,"smoke")
    short,_=bounded_read(smoke/"evidence"/"corpus.json")
    require(len(short)==1 and short[0]["source_sha256"]==SMOKE_SOURCE,"Smoke fixture changed")
    results=[]
    trace_errors={}
    for case,folder,expected,trace in (
        (short[0],smoke/"corpus",SMOKE_MIDI,True),
        (real[0],work/"corpus",KNOWN[real[0]["source_sha256"]][0],False)):
        # Alternate the order across independent workloads. No overlapping
        # inference, no timing comparison with older runner hardware.
        order=[("generic",generic),("avx2-no-fma",special)]
        if not trace:
            order.reverse()
        rows={}
        for label,host in order:
            rows[label]=run_case(host,models,folder/case["file"],case,expected,evidence,label,trace)
        if not trace:
            # Timed ordinary inference is complete for both builds before
            # collecting any diagnostic trace. Do not mix its cost into A/B.
            for label,_ in order:
                try:
                    collect_native_trace(trace_hosts[label],models,folder/case["file"],case,rows[label])
                except (ValueError,KeyError,OSError,subprocess.SubprocessError) as error:
                    # Keep the ordinary measured result when a separate
                    # diagnostic fails. An absent trace cannot pass v2.
                    trace_errors[label]=str(error)[:1000]
        result=dict(case=case["id"],source_sha256=case["source_sha256"],
                    order=[k for k,_ in order],builds=rows,
                    comparison=decision(rows["generic"],rows["avx2-no-fma"],require_trace=True))
        results.append(result)
        print("M1_AVX2_CASE",json.dumps(dict(case=case["id"],**result["comparison"]),
            allow_nan=False,separators=(",",":")),flush=True)
    require(verified==verify_models(models) and builds=={"generic":digest(generic),"avx2-no-fma":digest(special)}
            and trace_builds=={label:digest(host) for label,host in trace_hosts.items()},
            "Model or executable bytes changed")
    # Collect source/frontend evidence after timed inference, so this work
    # does not become part of either measured process. Preserve the strict
    # historical MIDI gate and retain measured receipts even on probe failure.
    frontend_proofs={}
    frontend_comparison={}
    frontend_error=None
    try:
        case=real[0]
        name=case["id"]
        frontend_proofs[name]={label:frontend_probe(host,work/"corpus"/case["file"],
                                case["source_sha256"],models,environment())
                               for label,host in (("generic",generic),("avx2-no-fma",special))}
        frontend_comparison[name]=compare_frontends(frontend_proofs[name]["generic"],
                                                   frontend_proofs[name]["avx2-no-fma"])
    except (ValueError,KeyError,OSError,subprocess.SubprocessError) as error:
        frontend_error=str(error)[:1000]
        print("M1_FRONTEND_PROOF_ERROR",frontend_error,flush=True)
    frontend_complete=frontend_error is None and len(frontend_comparison)==1
    frontend_exact=frontend_complete and all(r["exact"] for r in frontend_comparison.values())
    exact=all(r["comparison"]["exact"] for r in results) and frontend_exact
    candidate=exact and all(r["comparison"]["wall_speedup"]>=1.03
                            and r["comparison"]["peak_memory_complete"]
                            and r["comparison"]["full_pre_midi_trace_verified"]
                            and r["comparison"]["rss_ratio"]<=1.01 for r in results)
    report=dict(schema="pianino-dettato-host-build-comparison-v2",complete=True,
                measurement_scope="ordinary-native-hosts;diagnostic-trace-separate",
                trace_scope="diagnostic-native-output-bound",trace_builds=trace_builds,
                trace_complete=not trace_errors,trace_errors=trace_errors,
                builds=builds,exact=exact,results=results,
                candidate_for_independent_replication=candidate,
                frontend_proofs=frontend_proofs,frontend_comparison=frontend_comparison,
                frontend_complete=frontend_complete,frontend_same_machine_exact=frontend_exact,
                frontend_error=frontend_error,
                production_dispatch_changed=False,promoted=False,release_accepted=False)
    write_json(output,report)
    return report


def cpu_isolation(work,generic_worker,special_worker,output):
    """Check real generic durable checkpoints without starting a new run."""
    from dettato_queue_acceptance import immutable_files,values
    root=work/"queue"
    job=digest(work/"two-segments.wav")[:32]
    before=immutable_files(root)
    require(before and digest(generic_worker)!=digest(special_worker),"Missing distinct queue workers")
    def call(worker,command):
        return subprocess.run([str(worker),*map(str,command)],capture_output=True,text=True,
            encoding="utf-8",errors="replace",timeout=120,env=environment(),check=False)
    normal=call(generic_worker,["--recognition-dettato-checkpoints",root,job,2])
    require(normal.returncode==0 and values(normal.stdout)["status"]=="checkpoint-verified",
            "Generic checkpoint not verified")
    inventory=call(special_worker,["--recognition-list",root])
    require(inventory.returncode==0 and job in inventory.stdout,
            "Specialized executable could not read queue inventory")
    rejected=call(special_worker,["--recognition-dettato-checkpoints",root,job,2])
    require(rejected.returncode!=0 and "Контрольные точки недоступны" in rejected.stderr
            and "status=checkpoint-verified" not in rejected.stdout,
            "Specialized worker did not reject portable checkpoint identity")
    require(immutable_files(root)==before,"Checkpoint inspection changed durable files")
    write_json(output,dict(schema="pianino-dettato-cpu-checkpoint-isolation-v1",
        portable_verified=True,specialized_inventory_verified=True,
        specialized_resume_refused=True,checkpoint_bytes_unchanged=True,
        generic_worker_sha256=digest(generic_worker),special_worker_sha256=digest(special_worker),
        production_dispatch_changed=False,promoted=False))
    print("M1_CPU_CHECKPOINT_ISOLATION_PASS",flush=True)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--work",type=Path,required=True)
    p.add_argument("--generic",type=Path,required=True)
    p.add_argument("--avx2",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    p.add_argument("--models",type=Path)
    p.add_argument("--generic-trace",type=Path)
    p.add_argument("--avx2-trace",type=Path)
    p.add_argument("--checkpoint-isolation",action="store_true")
    a=p.parse_args()
    if a.checkpoint_isolation:
        cpu_isolation(a.work,a.generic,a.avx2,a.output)
        return
    report=compare(a.work,a.generic,a.avx2,a.output,a.models,a.generic_trace,a.avx2_trace)
    if not report["exact"]:
        raise SystemExit(2)


if __name__=="__main__":
    main()
