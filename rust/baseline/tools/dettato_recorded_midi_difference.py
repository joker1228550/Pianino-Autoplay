#!/usr/bin/env python3
"""Diagnose a failed historical Windows MIDI gate using retained actual outputs.

Do not change the strict performance gate, expected historical MIDI, or
production policy. The first Windows arm failed before ThinLTO ran, so no
causal claim about ThinLTO or Windows numerical parity follows.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import re

import dettato_eval as ev
import dettato_lto_recorded as recorded
import dettato_portable_lto as lto
import dettato_instrument_scope as scope
from dettato_musicnet_verified import bounded_read

require=ev.require
LINUX_COMMIT="0fee83675aa87966934bdc5d8fbb912048c170ae"
WINDOWS_COMMIT="8e70322e64b21d34ddef95cf147d3a1fe7e6d2e6"
SCHEMA="pianino-recorded-midi-difference-v1"
LIMIT=16*1024*1024


def regular(path,limit=LIMIT):
    require(path.is_file() and not path.is_symlink() and 0<path.stat().st_size<=limit,
            "Missing bounded evidence: "+path.name)
    return path


def read(path):
    return bounded_read(regular(path))[0]


def sha(value):
    return isinstance(value,str) and re.fullmatch(r"[0-9a-f]{64}",value) is not None


def same_json(a,b):
    return json.dumps(a,sort_keys=True,allow_nan=False)==json.dumps(b,sort_keys=True,allow_nan=False)


def interval(note,fields):
    values=dict(note,on_tick=round(note["on"]*9600),off_tick=round(note["off"]*9600))
    return tuple(values[k] for k in fields)


def count_deltas(a,b,fields):
    ref=Counter(interval(x,fields) for x in a)
    actual=Counter(interval(x,fields) for x in b)
    missing,extra=ref-actual,actual-ref
    def rows(c):
        return [dict(zip(fields,key),count=n) for key,n in sorted(c.items())]
    return dict(exact=ref==actual,matched=sum((ref&actual).values()),
                missing=sum(missing.values()),extra=sum(extra.values()),
                missing_rows=rows(missing),extra_rows=rows(extra))


def compare_notes(a,b):
    attack=("drum","pitch","on_tick")
    full=attack+("off_tick","program","velocity")
    return dict(attack_tick=count_deltas(a,b,attack),
                interval_ticks=count_deltas(a,b,attack+("off_tick",)),
                interval_and_program=count_deltas(a,b,attack+("off_tick","program")),
                interval_program_velocity=count_deltas(a,b,full),
                pitch_onset_metrics=ev.compare(a,b,False),
                program_onset_metrics=ev.compare(a,b,True),
                exact_note_count=len(a)==len(b),reference_notes=len(a),actual_notes=len(b))


def weights(folder):
    row=read(folder/"weights.json")
    pins=[dict(model=n,revision=r,file=f,bytes=s,sha256=h) for n,r,f,s,h in ev.pinned_files()]
    require(row["verified"] is True and row["lock_sha256"]==ev.LOCK
            and same_json(row["files"],pins),"Wrong original model inventory receipt")
    return row


def source_binding(folder,linux):
    source=read(folder/"recorded-input.json")
    require(source["schema"]=="pianino-portable-lto-recorded-input-v1"
            and source["case"]==recorded.CASE and source["source_sha256"]==recorded.SOURCE_SHA
            and source["expected_midi_sha256"]==recorded.MIDI_SHA
            and source["rate"]==recorded.RATE and source["frames"]==recorded.FRAMES
            and source["notes"]==recorded.TRUTH_COUNT and source["holdout"] is False
            and source["training_exposure"]=="unverified","Wrong historical source receipt")
    corpus_path=regular(folder/"corpus.json")
    require(ev.digest(corpus_path)==source["corpus_sha256"],"Changed corpus receipt")
    corpus=read(corpus_path)
    require(len(corpus)==1 and corpus[0]["id"]==recorded.CASE
            and corpus[0]["source_sha256"]==recorded.SOURCE_SHA
            and len(corpus[0]["truth"])==recorded.TRUTH_COUNT,"Wrong staged truth receipt")
    host=read(folder/"build-hosts.json")
    require(host["schema"]=="pianino-portable-lto-hosts-v1"
            and host["source_commit"]==(LINUX_COMMIT if linux else WINDOWS_COMMIT)
            and host["platform"]==("linux" if linux else "windows")
            and host["target_cpu"]=="generic" and host["overflow_checks"] is True
            and host["profiles"]=={"release":{"lto":"false","codegen_units":16},
                                    "thin":{"lto":"thin","codegen_units":1}}
            and set(host["builds"])=={"release","thin"}
            and all(sha(x["sha256"]) and type(x["bytes"]) is int and x["bytes"]>0
                    for x in host["builds"].values())
            and host["builds"]["release"]["sha256"]!=host["builds"]["thin"]["sha256"],
            "Wrong exact build receipt")
    for name in ("graph-verification.json","thin-graph-verification.json"):
        require(read(folder/name)["passed"] is True,"Missing graph verification")
    return source,host,corpus


def windows_first(folder):
    name=recorded.label(1,False)
    # No optimized arm may be counted in this failed experiment.
    for arm in recorded.PLAN[1:]:
        require(not (folder/(recorded.label(*arm)+".mid")).exists(),
                "Unexpected additional arms; use a dedicated reader")
    hashes={}
    for suffix in (".mid",".stderr.txt",".stdout.txt",".time.txt",".measurement.json"):
        hashes[suffix]=ev.digest(regular(folder/(name+suffix)))
    require(hashes[".mid"]!=recorded.MIDI_SHA,
            "Artifact does not reproduce the historical MIDI refusal")
    midi=ev.inspect_native_smf((folder/(name+".mid")).read_bytes(),
                               recorded.FRAMES/recorded.RATE)
    status=read(folder/(name+".stdout.txt"))
    require(status==dict(status="completed",engine="dettato-native",
                         source_rate=recorded.RATE,segments=2,notes=len(midi["notes"])),
            "Unexpected actual native status")
    diag=ev.native_diagnostics(folder/(name+".stderr.txt"))
    geometry=ev.validate_source_geometry(diag,recorded.FRAMES,recorded.RATE,len(midi["notes"]))
    require(diag["dense_kernel"]=="wide" and diag["kernel_mode"]=="forced"
            and diag["worker_cap"]==4,"Unexpected CPU configuration")
    config={field:diag.get(field) for field,_ in ev.EXACT_SWITCHES.values()}
    require(all(v is not None for v in config.values()),"Incomplete CPU switches")
    require(diag["layer_profiles"] and all(v["failed"]==0 for v in diag["layer_profiles"].values()),
            "Incomplete layer execution")
    process=read(folder/(name+".measurement.json"))
    scope.process_succeeded(process,name)
    cpu=lto.cpu_stats(folder/(name+".time.txt"))
    require(process["peak_memory_metric"]=="windows-peak-working-set"
            and process["peak_memory_final_read"] is True
            and cpu["peak_rss_kib"]==process["peak_rss_kib"],"Missing actual terminal resource counters")
    return midi,dict(hashes=hashes,status=status,geometry=geometry,configuration=config,
                     segment_receipts=diag["segment_receipts"],stitch_receipt=diag["stitch_receipt"],
                     stage_sequence=[s["stage"] for s in diag["stages"]],
                     layer_calls={k:v["calls"] for k,v in diag["layer_profiles"].items()},
                     process=process,cpu=cpu)


def diagnose(linux,windows):
    ls,lh,lc=source_binding(linux,True)
    ws,wh,wc=source_binding(windows,False)
    require(same_json(lc,wc),"Different historical truth receipts")
    require(same_json(weights(linux),weights(windows)),"Different original model receipts")
    # Strict successful reference must remain bound to its own saved report.
    lr=recorded.readback(linux)
    saved=read(linux/"recorded-lto-result.json")
    require(same_json(lr,saved) and lr["exact_historical_midi"] is True,
            "Original complete Linux readback differs")
    reference=ev.inspect_native_smf(
        regular(linux/(recorded.label(1,False)+".mid")).read_bytes(),recorded.FRAMES/recorded.RATE)
    actual,wa=windows_first(windows)
    la=lr["arms"][0]
    differences=compare_notes(reference["notes"],actual["notes"])
    compared=("configuration","geometry","segment_receipts","stitch_receipt","stage_sequence","layer_calls")
    return dict(schema=SCHEMA,case=recorded.CASE,source_sha256=recorded.SOURCE_SHA,
                reference_midi_sha256=recorded.MIDI_SHA,
                windows_midi_sha256=wa["hashes"][".mid"],windows_first_arm=wa,
                linux_reference_build=lh,windows_build=wh,source_receipt_each_platform_validated=True,
                raw_pcm_reacquired=False,executable_rehashed=False,model_files_rehashed=False,
                comparison=differences,
                reference_tracks=reference["tracks"],actual_tracks=actual["tracks"],
                logical_equal={k:same_json(la[k],wa[k]) for k in compared},
                first_arm_only=True,historical_midi_exact=False,
                numerical_cause_proven=False,windows_thin_arm_measured=False,
                windows_cpu_candidate_qualifies=False,production_default_changed=False,
                release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("linux","windows","report"):
        p.add_argument("--"+name,type=Path,required=True)
    a=p.parse_args()
    report=diagnose(a.linux,a.windows)
    with a.report.open("x",encoding="utf-8") as f:
        json.dump(report,f,indent=2,sort_keys=True,allow_nan=False)
        f.write("\n")
    print("RECORDED_MIDI_DIFFERENCE",json.dumps({
        "windows_midi_sha256":report["windows_midi_sha256"],
        "reference_notes":report["comparison"]["reference_notes"],
        "actual_notes":report["comparison"]["actual_notes"],
        "deltas":{k:{n:v[n] for n in ("exact","matched","missing","extra")}
                  for k,v in report["comparison"].items() if isinstance(v,dict) and "exact" in v},
        "logical_equal":report["logical_equal"],"historical_midi_exact":False,
        "windows_thin_arm_measured":False},sort_keys=True),flush=True)


if __name__=="__main__":
    main()
