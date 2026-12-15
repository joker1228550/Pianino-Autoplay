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
import wave

from dettato_eval import (create_corpus, digest, exact_config_matches,
    inspect_native_smf, measured, native_diagnostics, trace_identity,
    validate_source_geometry, verify_models)
from dettato_musicnet_verified import bounded_read
from dettato_policy_audit import KNOWN
from dettato_recording_summary import require
from dettato_corpus import write_json

SMOKE_SOURCE = "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30"
SMOKE_MIDI = "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a"
REAL_TRACK = "musicnet-2628-10718-1249246"


def environment():
    env={k:v for k,v in os.environ.items() if not k.startswith("PIANINO_DETTATO_")}
    env.update(PIANINO_DETTATO_DENSE_KERNEL="wide",PIANINO_DETTATO_LAYER_PROFILE="1",
               PYTHONDONTWRITEBYTECODE="1",HF_HUB_OFFLINE="1")
    return env


def decision(base,variant):
    checks=dict(
        exact_status=base["status"]==variant["status"],
        exact_midi=base["midi_sha256"]==variant["midi_sha256"],
        exact_config=exact_config_matches(base["diagnostics"],variant["diagnostics"],{}),
        exact_segments=base["diagnostics"]["segment_receipts"]==variant["diagnostics"]["segment_receipts"],
        exact_stitch=base["diagnostics"]["stitch_receipt"]==variant["diagnostics"]["stitch_receipt"],
        exact_trace=base["trace_sha256"]==variant["trace_sha256"],
        historical_midi_exact=base["historical_midi_exact"] and variant["historical_midi_exact"])
    a,b=base["process"],variant["process"]
    require(a["wall_seconds"]>0 and b["wall_seconds"]>0
            and type(a["peak_rss_kib"]) is int and a["peak_rss_kib"]>0
            and type(b["peak_rss_kib"]) is int and b["peak_rss_kib"]>0,
            "Invalid isolated process measurement")
    return dict(checks=checks,exact=all(checks.values()),
                wall_speedup=a["wall_seconds"]/b["wall_seconds"],
                rss_ratio=b["peak_rss_kib"]/a["peak_rss_kib"],
                full_pre_midi_trace_verified=base["trace_sha256"] is not None and checks["exact_trace"],
                production_dispatch_changed=False,promoted=False)


def run_case(host,models,wav,case,expected,evidence,label,trace):
    name=case["id"]+"-"+label
    midi=evidence/(name+".mid")
    require(digest(wav)==case["source_sha256"],"Input changed before inference")
    with wave.open(str(wav),"rb") as w:
        frames,rate=w.getnframes(),w.getframerate()
        require(w.getsampwidth()==2 and w.getnchannels() in (1,2)
                and rate==case["rate"] and frames/rate==case["seconds"],
                "Wrong input clock")
    receipt,stdout=measured([host,"--dettato-native-trace" if trace else "--dettato-native",
                            models,wav,midi],evidence,name,1200,environment())
    require(receipt["exit_code"]==0 and not receipt["timeout"]
            and receipt["peak_rss_kib"] is not None and midi.is_file(),
            "Native comparison process failed")
    status=json.loads(stdout.strip())
    require(status["engine"]=="dettato-native" and status["status"]=="completed"
            and status["source_rate"]==rate,"Invalid process receipt")
    notes=inspect_native_smf(midi.read_bytes(),case["seconds"])["notes"]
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
                diagnostics=diag,historical_midi_exact=midi_sha==expected)


def compare(work,generic,special,output):
    require(generic.is_file() and special.is_file() and digest(generic)!=digest(special),
            "Expected distinct exact research builds")
    builds={"generic":digest(generic),"avx2-no-fma":digest(special)}
    evidence=work/"build-comparison"
    evidence.mkdir()
    models=work/"models"
    verified=verify_models(models)
    graphs={}
    for label,host in (("generic",generic),("avx2-no-fma",special)):
        process,stdout=measured([host,"--dettato-check-graph",models],evidence,"graph-"+label,180,environment())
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
        result=dict(case=case["id"],source_sha256=case["source_sha256"],
                    order=[k for k,_ in order],builds=rows,
                    comparison=decision(rows["generic"],rows["avx2-no-fma"]))
        results.append(result)
        print("M1_AVX2_CASE",json.dumps(dict(case=case["id"],**result["comparison"]),
            allow_nan=False,separators=(",",":")),flush=True)
    require(verified==verify_models(models) and builds=={"generic":digest(generic),"avx2-no-fma":digest(special)},
            "Model or executable bytes changed")
    exact=all(r["comparison"]["exact"] for r in results)
    candidate=exact and all(r["comparison"]["wall_speedup"]>=1.03
                            and r["comparison"]["rss_ratio"]<=1.01 for r in results)
    report=dict(schema="pianino-dettato-host-build-comparison-v1",complete=True,
                builds=builds,exact=exact,results=results,
                candidate_for_independent_replication=candidate,
                production_dispatch_changed=False,promoted=False,release_accepted=False)
    write_json(output,report)
    return report


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--work",type=Path,required=True)
    p.add_argument("--generic",type=Path,required=True)
    p.add_argument("--avx2",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    report=compare(a.work,a.generic,a.avx2,a.output)
    if not report["exact"]:
        raise SystemExit(2)


if __name__=="__main__":
    main()
