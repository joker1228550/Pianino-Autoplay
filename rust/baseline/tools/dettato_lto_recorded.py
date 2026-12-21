#!/usr/bin/env python3
"""Portable ThinLTO A/B on one historical exact real MusicNet recording.

Two reversed-order rounds per OS; same ordinary native recognition, not an
AVX2-only path or synthetic fixture. No production promotion. This real
measurement is separate from the earlier short-fixture admission verdict.
"""
import argparse
import json
import math
import os
from pathlib import Path
import statistics
import sys
import wave

import dettato_eval as ev
import dettato_corpus as corpus
import dettato_musicnet_mirror as mirror
import dettato_portable_lto as lto
import dettato_instrument_scope as scope
from dettato_policy_audit import KNOWN
from dettato_frontend_inference_study import WINDOWS_REAL
from dettato_tuning_recordings import FIXED
from dettato_musicnet_verified import bounded_read

TRACK="2628"
CASE="musicnet-2628-10718-1249246"
SOURCE_SHA,FRAMES,TRUTH_COUNT=FIXED[CASE]
MIDI_SHA=KNOWN[SOURCE_SHA][0]
RATE=44100
PLAN=((1,False),(1,True),(2,True),(2,False))
SCHEMA="pianino-portable-lto-recorded-v1"
require=ev.require


def label(round_no,thin):
    return f"real-2628.r{round_no}.{'thin' if thin else 'release'}"


def stage(root,work):
    require(not root.exists() and not work.exists() and root.resolve()!=work.resolve()
            and root.resolve() not in work.resolve().parents
            and work.resolve() not in root.resolve().parents,"Use fresh separate source/work folders")
    root.mkdir()
    (root/"test_data").mkdir()
    (root/"test_labels").mkdir()
    specs=[s for s in mirror.member_specs() if s[0]==TRACK]
    require(len(specs)==2,"Wrong original recording pair")
    members=[mirror.download_member(root,s) for s in specs]
    work.mkdir()
    (work/"evidence").mkdir()
    imported=work/"import"
    corpus.import_musicnet(root,imported,TRACK,10718,1249246)
    rows=corpus.read_manifest(imported/"corpus.json",True)
    require(len(rows)==1 and rows[0][2]["id"]==CASE and rows[0][2]["source_sha256"]==SOURCE_SHA
            and len(rows[0][2]["truth"])==TRUTH_COUNT,"Historical source differs")
    corpus.stage_corpus(work,rows,True)
    case=rows[0][2]
    wav=work/"corpus"/case["file"]
    with wave.open(str(wav),"rb") as f:
        require(f.getframerate()==RATE and f.getnframes()==FRAMES and f.getsampwidth()==2,
                "Wrong historical source clock")
    require(ev.digest(wav)==SOURCE_SHA and members==[mirror.verify_member(root,s) for s in specs],
            "Original source or excerpt changed")
    receipt=dict(schema="pianino-portable-lto-recorded-input-v1",case=CASE,
                 source_sha256=SOURCE_SHA,rate=RATE,frames=FRAMES,notes=TRUTH_COUNT,
                 members=members,corpus_sha256=ev.digest(work/"evidence"/"corpus.json"),
                 expected_midi_sha256=MIDI_SHA,training_exposure="unverified",holdout=False)
    ev.write_json(work/"evidence"/"recorded-input.json",receipt)
    models=work/"models"
    models.mkdir()
    for name,revision,filename,size,checksum in ev.pinned_files():
        target=models/name/filename
        target.parent.mkdir(exist_ok=True)
        ev.fetch_file(f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}",
                      target,size,checksum)
    ev.write_json(work/"evidence"/"weights.json",dict(verified=True,lock_sha256=ev.LOCK,
                  files=ev.verify_models(models)))
    print("LTO_RECORDED_SOURCE_PINNED",CASE,SOURCE_SHA,MIDI_SHA,flush=True)


def inspect(evidence,round_no,thin):
    return _inspect(evidence,round_no,thin,False)


def _inspect(evidence,round_no,thin,windows_native_only):
    name=label(round_no,thin)
    hashes={}
    for suffix in (".mid",".stderr.txt",".stdout.txt",".time.txt",".measurement.json"):
        path=evidence/(name+suffix)
        require(path.is_file() and not path.is_symlink() and 0<path.stat().st_size<=32*1024*1024,
                "Missing bounded evidence "+path.name)
        hashes[suffix]=ev.digest(path)
    process=scope.read_json(evidence/(name+".measurement.json"))
    scope.process_succeeded(process,name)
    time_path=evidence/(name+".time.txt")
    cpu=lto.cpu_stats(time_path)
    windows=time_path.read_text(encoding="ascii").startswith("{")
    require(cpu["peak_rss_kib"]==process["peak_rss_kib"],"Peak memory mismatch")
    if windows:
        require(process["peak_memory_metric"]=="windows-peak-working-set"
                and process["peak_memory_final_read"] is True,"Windows terminal memory missing")
    if windows_native_only:
        require(windows and WINDOWS_REAL!=MIDI_SHA and hashes[".mid"]==WINDOWS_REAL,
                "Fixed Windows native MIDI differs")
    else:
        require(hashes[".mid"]==MIDI_SHA,"Historical real recording MIDI differs")
    notes=ev.inspect_native_smf((evidence/(name+".mid")).read_bytes(),FRAMES/RATE)["notes"]
    status=scope.read_json(evidence/(name+".stdout.txt"))
    require(status==dict(status="completed",engine="dettato-native",source_rate=RATE,
                         segments=2,notes=len(notes)),"Unexpected actual native status")
    diagnostic=ev.native_diagnostics(evidence/(name+".stderr.txt"))
    geometry=ev.validate_source_geometry(diagnostic,FRAMES,RATE,len(notes))
    require(diagnostic["dense_kernel"]=="wide" and diagnostic["kernel_mode"]=="forced"
            and diagnostic["worker_cap"]==4,"Actual CPU configuration differs")
    config={field:diagnostic.get(field) for field,_ in ev.EXACT_SWITCHES.values()}
    require(all(v is not None for v in config.values()),"Incomplete exact CPU configuration")
    layers=diagnostic["layer_profiles"]
    require(layers and all(v["failed"]==0 for v in layers.values()),"Incomplete actual layer execution")
    return dict(round=round_no,thin=thin,case=CASE,source_sha256=SOURCE_SHA,midi_sha256=hashes[".mid"],
                process=process,cpu=cpu,status=status,geometry=geometry,configuration=config,
                segment_receipts=diagnostic["segment_receipts"],stitch_receipt=diagnostic["stitch_receipt"],
                stage_sequence=[s["stage"] for s in diagnostic["stages"]],
                layer_calls={k:v["calls"] for k,v in layers.items()},files=hashes,
                clock="windows-get-process-times-100ns" if windows else "linux-gnu-time")


def summarize(rows):
    return _summarize(rows,False)


def _summarize(rows,windows_native_only):
    expected_midi=WINDOWS_REAL if windows_native_only else MIDI_SHA
    require([(r["round"],r["thin"]) for r in rows]==list(PLAN),"Fixed A/B order differs")
    first=rows[0]
    for r in rows:
        require(r["case"]==CASE and r["source_sha256"]==SOURCE_SHA and r["midi_sha256"]==expected_midi,
                "Historical identity differs")
        for k in ("clock","status","geometry","configuration","segment_receipts","stitch_receipt",
                  "stage_sequence","layer_calls"):
            require(r[k]==first[k],"Actual output geometry/configuration differs: "+k)
        scope.process_succeeded(r["process"],CASE)
        cpu=r["cpu"]
        require(all(type(cpu[k]) in (int,float) and math.isfinite(cpu[k]) and cpu[k]>=0
                    for k in ("user_seconds","system_seconds","cpu_seconds"))
                and cpu["cpu_seconds"]==cpu["user_seconds"]+cpu["system_seconds"]
                and cpu["cpu_seconds"]>0 and cpu["peak_rss_kib"]==r["process"]["peak_rss_kib"],
                "Bad process CPU identity")
    if windows_native_only:
        require(first["clock"]=="windows-get-process-times-100ns" and WINDOWS_REAL!=MIDI_SHA,
                "Not the fixed Windows-only native comparison")
    comparisons=[]
    for round_no in (1,2):
        a,b=[next(r for r in rows if r["round"]==round_no and r["thin"] is mode) for mode in (False,True)]
        cpu_gain=1-b["cpu"]["cpu_seconds"]/a["cpu"]["cpu_seconds"]
        wall_gain=1-b["process"]["wall_seconds"]/a["process"]["wall_seconds"]
        memory_ratio=b["cpu"]["peak_rss_kib"]/a["cpu"]["peak_rss_kib"]
        comparisons.append(dict(round=round_no,cpu_gain=cpu_gain,wall_gain=wall_gain,
            peak_memory_ratio=memory_ratio,qualifies=cpu_gain>=.03 and wall_gain>=.03 and memory_ratio<=1.01))
    result=dict(comparisons=comparisons,
                median_cpu={str(m).lower():statistics.median(r["cpu"]["cpu_seconds"] for r in rows if r["thin"] is m)
                            for m in (False,True)},
                median_wall={str(m).lower():statistics.median(r["process"]["wall_seconds"] for r in rows if r["thin"] is m)
                             for m in (False,True)},
                exact_historical_midi=not windows_native_only,exact_logical_output_geometry=True,
                full_pre_midi_numeric_trace_verified=False,
                real_recording_candidate_qualifies=not windows_native_only and all(r["qualifies"] for r in comparisons),
                short_fixture_admission_overridden=False,production_default_changed=False,release_accepted=False)
    if windows_native_only:
        result.update(windows_native_midi_exact=True,
                      windows_native_candidate_qualifies=all(r["qualifies"] for r in comparisons),
                      historical_admission_overridden=False,cross_os_midi_parity=False)
    return result


def readback(evidence):
    return _readback(evidence,False)


def _readback(evidence,windows_native_only):
    source=scope.read_json(evidence/"recorded-input.json")
    require(source["schema"]=="pianino-portable-lto-recorded-input-v1"
            and source["case"]==CASE and source["source_sha256"]==SOURCE_SHA
            and source["expected_midi_sha256"]==MIDI_SHA and source["rate"]==RATE
            and source["frames"]==FRAMES and source["notes"]==TRUTH_COUNT
            and source["holdout"] is False,"Wrong historical source receipt")
    binding=scope.read_json(evidence/"build-hosts.json")
    require(binding["schema"]=="pianino-portable-lto-hosts-v1"
            and set(binding["builds"])=={"release","thin"}
            and binding["profiles"]=={"release":{"lto":"false","codegen_units":16},
                                     "thin":{"lto":"thin","codegen_units":1}}
            and binding["target_cpu"]=="generic" and binding["overflow_checks"] is True
            and len({v["sha256"] for v in binding["builds"].values()})==2,"Wrong exact build binding")
    require(all(scope.read_json(evidence/p)["passed"] is True for p in
                ("graph-verification.json","thin-graph-verification.json")),"Missing graph checks")
    rows=[_inspect(evidence,*arm,windows_native_only) for arm in PLAN]
    require(binding["platform"]==("windows" if rows[0]["clock"].startswith("windows") else "linux"),
            "Wrong measured host platform")
    if windows_native_only:
        require(binding["platform"]=="windows","Expected Windows native evidence")
    return dict(schema="pianino-portable-lto-windows-native-v1" if windows_native_only else SCHEMA,
                source=source,host=binding,model_lock_sha256=ev.LOCK,
                arms=rows,**_summarize(rows,windows_native_only))


def measure(root,work,host,thin_host,host_receipt):
    return _measure(root,work,host,thin_host,host_receipt,False)


def _measure(root,work,host,thin_host,host_receipt,windows_native_only):
    if windows_native_only:
        require(sys.platform=="win32","Native Windows study requires Windows")
    evidence=work/"evidence"
    source=scope.read_json(evidence/"recorded-input.json")
    specs=[s for s in mirror.member_specs() if s[0]==TRACK]
    require(source["members"]==[mirror.verify_member(root,s) for s in specs],"Original source differs")
    cases=scope.read_json(evidence/"corpus.json")
    require(len(cases)==1 and cases[0]["id"]==CASE and cases[0]["source_sha256"]==SOURCE_SHA,
            "Wrong staged source")
    wav=work/"corpus"/(CASE+".wav")
    require(ev.digest(wav)==SOURCE_SHA and ev.digest(evidence/"corpus.json")==source["corpus_sha256"],
            "Source PCM or truth changed")
    binding=scope.read_json(host_receipt)
    binaries={"release":host,"thin":thin_host}
    def intact():
        return all(binding["builds"][key]==dict(bytes=p.stat().st_size,sha256=ev.digest(p))
                   for key,p in binaries.items())
    require(intact(),"Build identity differs")
    models=ev.verify_models(work/"models")
    ev.write_json(evidence/"build-hosts.json",binding)
    for round_no,thin in PLAN:
        require(intact() and ev.digest(wav)==SOURCE_SHA,"Changed actual input")
        name=label(round_no,thin)
        selected=binaries["thin" if thin else "release"]
        lto.run_one([selected,"--dettato-native",work/"models",wav,evidence/(name+".mid")],
                    evidence,name,thin,timeout=1200)
        _inspect(evidence,round_no,thin,windows_native_only)
    require(intact() and ev.verify_models(work/"models")==models and ev.digest(wav)==SOURCE_SHA
            and source["members"]==[mirror.verify_member(root,s) for s in specs],"Source/model/build mutated")
    report=_readback(evidence,windows_native_only)
    if windows_native_only:
        ev.write_json(evidence/"windows-native-lto-result.json",report)
        keys=("comparisons","median_cpu","median_wall","windows_native_candidate_qualifies",
              "exact_historical_midi","real_recording_candidate_qualifies")
        print("WINDOWS_NATIVE_LTO_MEASURED",json.dumps({k:report[k] for k in keys}),flush=True)
    else:
        ev.write_json(evidence/"recorded-lto-result.json",report)
        print("RECORDED_LTO_MEASURED",json.dumps({k:report[k] for k in
              ("comparisons","median_cpu","median_wall","real_recording_candidate_qualifies")}),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("action",choices=("stage","measure","readback"))
    for k in ("root","work","host","thin-host","host-receipt","evidence"):
        p.add_argument("--"+k,type=Path)
    a=p.parse_args()
    if a.action=="stage":
        stage(a.root,a.work)
    elif a.action=="measure":
        measure(a.root,a.work,a.host,a.thin_host,a.host_receipt)
    else:
        actual=readback(a.evidence)
        saved=scope.read_json(a.evidence/"recorded-lto-result.json",32*1024*1024)
        require(json.dumps(actual,sort_keys=True,allow_nan=False)==json.dumps(saved,sort_keys=True,allow_nan=False),
                "Independent recorded result differs")
        print("RECORDED_LTO_READBACK_PASS",flush=True)
