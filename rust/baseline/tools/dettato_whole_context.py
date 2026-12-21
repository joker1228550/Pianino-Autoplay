#!/usr/bin/env python3
"""Real, frozen, ten-fragment whole-context diagnostic, not final acceptance.

Compare actual prior ordinary MIDI, freshly reproduced original upstream
reference and actual whole-context output. Keep all failures, no threshold
changes, no performance comparison against a different runner.
"""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import wave

import dettato_eval as ev
import dettato_instrument_scope as scope
import dettato_musicnet_expanded as expanded
from dettato_musicnet_verified import bounded_read

CASES={
    "1759":("musicnet-1759-90078-958942",),
    "1819":("musicnet-1819-28126-910813","musicnet-1819-1834974-2742238"),
    "2106":("musicnet-2106-9694-893406","musicnet-2106-893917-1781725"),
    "2191":("musicnet-2191-4062-885214",),
    "2382":("musicnet-2382-10206-904670","musicnet-2382-904670-1787357"),
    "2416":("musicnet-2416-10206-893406","musicnet-2416-899549-1783262"),
}
FAILURES={CASES["1819"][1],CASES["2106"][0],CASES["2382"][1],CASES["2416"][1]}
SCHEMA="pianino-whole-context-measured-v1"
require=ev.require


def canonical(row):
    return json.dumps(row,sort_keys=True,separators=(",",":"),allow_nan=False)


def geometry(d,frames,rate,count):
    require(0<frames<=24*rate and 8000<=rate<=192000,"Whole-context source bound")
    require(len(d["segment_receipts"])==1,"Expected one context")
    r=d["segment_receipts"][0]
    require(r["segment_info"]==1 and r["core"]==r["context"]==[0,frames],
            "Wrong source-wide context geometry")
    require(d["stitch_receipt"]==dict(stitch_info="source-samples-v1",frames=frames,
            rate=rate,segments=1,duplicates=0,continuations=0,notes=count),
            "Wrong single-context stitch receipt")
    stages=d["stages"]
    require([s["segment"] for s in stages if s["stage"]=="chunk_complete"]==[1]
            and not any(s["stage"]=="chunk_restored" for s in stages)
            and all(s["total"]==1 and s["segment"]==1 for s in stages if "segment" in s),
            "Wrong whole-context progress")
    if rate<40000:
        require(r["drum_model"] is None and r["router"] is None and r["drum_hits"]==0,
                "Low-rate percussion gate changed")
    return dict(core=r["core"],context=r["context"],frames=frames,rate=rate)


def preflight(host):
    env=scope.clean_environment(os.environ)
    with tempfile.TemporaryDirectory() as directory:
        folder=Path(directory)
        source=folder/"too-long.wav"
        with wave.open(str(source),"wb") as f:
            f.setparams((1,2,8000,0,"NONE","not compressed"))
            f.writeframes(b"\0\0"*(24*8000+1))
        target=folder/"new.mid"
        def check(args,wanted):
            r=subprocess.run([str(host),*map(str,args)],capture_output=True,
                             text=True,encoding="utf-8",errors="replace",env=env,timeout=20)
            require(r.returncode!=0 and wanted in r.stderr,"Unexpected preflight refusal: "+r.stderr)
            require(not target.with_name("new.mid.partial").exists(),"Unexpected temporary MIDI")
        args=["--dettato-native-whole-context",folder/"missing-models",source,target]
        check(args,"24 секунд")
        require(not target.exists(),"Overlong source published MIDI")
        target.write_bytes(b"foreign")
        check(args,"Файл уже существует")
        require(target.read_bytes()==b"foreign","Foreign output changed")
        target.unlink()
        flag=folder/"cancel.flag"
        flag.touch()
        r=subprocess.run([str(host),*map(str,args),"--cancel-file",str(flag)],
                         capture_output=True,text=True,encoding="utf-8",errors="replace",
                         env=env,timeout=20)
        require(r.returncode==130 and json.loads(r.stdout)=={"status":"cancelled"} and not r.stderr,
                "Unexpected cancellation receipt: "+r.stdout+" "+r.stderr)
        require(not target.with_name("new.mid.partial").exists(),"Cancelled command left temporary MIDI")
        require(not target.exists(),"Cancelled command published MIDI")
    print("WHOLE_CONTEXT_PREFLIGHT_PASS",flush=True)


def successful(r,name,stderr):
    if r.get("exit_code")!=0:
        with stderr.open("rb") as stream:
            stream.seek(max(0,stderr.stat().st_size-16000))
            print(stream.read(16000).decode("utf-8",errors="replace"),file=sys.stderr,flush=True)
    scope.process_succeeded(r,name)


def gate(pitch,gm):
    return pitch["onset_f1"]>=.95 and pitch["offset_f1"]>=.90 and gm["onset_f1"]>=.90


def scores(case,notes,reference):
    return dict(pitch=ev.annotation_comparison(case,notes),
                gm=ev.annotation_comparison(case,notes,True),
                parity_pitch=ev.compare(reference,notes),
                parity_gm=ev.compare(reference,notes,True),
                seams=ev.seam_report(case["truth"],notes,case["seconds"]))


def lost_groups(case,base,new):
    result=[]
    for drum,program in sorted({(n["drum"],n["program"]) for n in case["truth"]}):
        truth=[n for n in case["truth"] if (n["drum"],n["program"])==(drum,program)]
        a=ev.compare(truth,[n for n in base if (n["drum"],n["program"])==(drum,program)],True)
        b=ev.compare(truth,[n for n in new if (n["drum"],n["program"])==(drum,program)],True)
        if a["matched"]>0 and b["matched"]==0:
            result.append(dict(drum=drum,program=program))
    return result


def run(root,work,host,source,prior_folder,full,track):
    stage,cases=expanded.check_stage(root,work,full)
    require([x["track"] for x in stage["records"]]==[track],"Wrong source shard")
    evidence=work/"evidence"
    previous,previous_sha=bounded_read(prior_folder/"long-evaluation.json")
    old,old_sha=bounded_read(prior_folder/"expanded-measurement.json")
    require(previous["model_lock_sha256"]==ev.LOCK and previous["original_source_commit"]==ev.SOURCE
            and old["schema"]=="pianino-musicnet-expanded-measurement-v1"
            and old["evaluation_sha256"]==previous_sha and old["stage"]==stage
            and old["measurement_complete"] is True,"Prior source/measurement differs")
    by_id={c["id"]:c for c in cases}
    original={r["case"]:r for r in previous["results"]}
    measured={r["id"]:r for r in old["rows"]}
    require(list(by_id)==list(original)==list(measured),"Prior inventory changed")
    models=ev.verify_models(work/"models")
    host_sha=ev.digest(host)
    rows=[]
    for name in CASES[track]:
        case=by_id[name]
        before=original[name]
        baseline_path=prior_folder/(name+".long.mid")
        require(before["measured"] is True and before["diagnostic_parity_pass"] is (name not in FAILURES)
                and before["source_sha256"]==case["source_sha256"]
                and ev.digest(baseline_path)==before["midi_sha256"]==measured[name]["native_midi_sha256"],
                "Prior exact output/gate mismatch")
        baseline=ev.midi_events(baseline_path,case["seconds"])
        require(canonical(ev.annotation_comparison(case,baseline))==canonical(before["native_truth"])
                and canonical(ev.annotation_comparison(case,baseline,True))==canonical(measured[name]["gm_annotation"]["native"]),
                "Prior actual annotation metrics differ")
        env=scope.clean_environment(os.environ)
        rr,_=ev.measured([sys.executable,Path(ev.__file__).resolve(),"reference-child",
                          "--work",work,"--source",source,"--case",name],
                          evidence,name+".fresh-reference",1200,env)
        successful(rr,name,evidence/(name+".fresh-reference.stderr.txt"))
        reference,_=bounded_read(evidence/(name+".reference.json"))
        require(reference["source_commit"]==ev.SOURCE and reference["input_sha256"]==case["source_sha256"],
                "Wrong actual reference")
        refnotes=reference["notes"]
        base=scores(case,baseline,refnotes)
        reproduced=(canonical(base["parity_pitch"])==canonical(before["parity_pitch"])
                    and canonical(base["parity_gm"])==canonical(before["parity_program"])
                    and canonical(ev.annotation_comparison(case,refnotes))==canonical(before["reference_truth"])
                    and canonical(ev.annotation_comparison(case,refnotes,True))==canonical(measured[name]["gm_annotation"]["upstream"]))
        wav=work/"corpus"/case["file"]
        with wave.open(str(wav),"rb") as f:
            rate,frames=f.getframerate(),f.getnframes()
        require(16*rate<frames<=24*rate,"Fixed real source not within experiment")
        path=evidence/(name+".whole.mid")
        nr,stdout=ev.measured([host,"--dettato-native-whole-context",work/"models",wav,path],
                              evidence,name+".whole",1200,env)
        successful(nr,name,evidence/(name+".whole.stderr.txt"))
        notes=ev.midi_events(path,case["seconds"])
        require(json.loads(stdout)==dict(status="completed",engine="dettato-native-whole-context",
                                        source_rate=rate,segments=1,notes=len(notes)),"Wrong actual result")
        clock=geometry(ev.native_diagnostics(evidence/(name+".whole.stderr.txt")),frames,rate,len(notes))
        after=scores(case,notes,refnotes)
        lost=lost_groups(case,baseline,notes)
        row=dict(id=name,track=track,source_sha256=case["source_sha256"],baseline_midi_sha256=before["midi_sha256"],
                 candidate_midi_sha256=ev.digest(path),prior_gate=before["diagnostic_parity_pass"],
                 reference_metrics_reproduced=reproduced,baseline=base,candidate=after,
                 strict_gate=gate(after["parity_pitch"],after["parity_gm"]),
                 lost_groups=lost,geometry=clock,reference_process=rr,candidate_process=nr)
        rows.append(row)
        print("WHOLE_CONTEXT_CASE",json.dumps(dict(id=name,prior_gate=row["prior_gate"],
              strict_gate=row["strict_gate"],reference_metrics_reproduced=reproduced,
              baseline_gm=base["parity_gm"]["onset_f1"],candidate_gm=after["parity_gm"]["onset_f1"],
              baseline_annotation=base["gm"]["onset_f1"],candidate_annotation=after["gm"]["onset_f1"],
              lost_groups=lost,wall_seconds=nr["wall_seconds"]),allow_nan=False),flush=True)
        ev.write_json(evidence/(name+".whole-comparison.json"),row)
    require(ev.verify_models(work/"models")==models and ev.digest(host)==host_sha
            and ev.digest(prior_folder/"long-evaluation.json")==previous_sha
            and ev.digest(prior_folder/"expanded-measurement.json")==old_sha,"Source/model/evidence changed")
    expanded.check_stage(root,work,full)
    ev.write_json(evidence/"whole-context-result.json",dict(schema=SCHEMA,track=track,rows=rows,
                  stage=stage,host_sha256=host_sha,model_lock_sha256=ev.LOCK,
                  original_source_commit=ev.SOURCE,complete=True,release_accepted=False))


def summarize(rows):
    require([r["id"] for r in rows]==[n for names in CASES.values() for n in names],"Fixed cohort differs")
    require(all(r["prior_gate"] is (r["id"] not in FAILURES) for r in rows),"Prior gate changed")
    metrics={}
    for track in ("all",*CASES):
        subset=[r for r in rows if track=="all" or r["track"]==track]
        limit=.01 if track=="all" else .03
        values={}
        for kind in ("pitch","gm"):
            for key in ("onset_f1","offset_f1"):
                a=statistics.mean(r["baseline"][kind][key] for r in subset)
                b=statistics.mean(r["candidate"][kind][key] for r in subset)
                values[f"{kind}.{key}"]=dict(baseline=a,candidate=b,delta=b-a,
                                             pass_nonregression=b+limit+1e-12>=a)
        metrics[track]=values
    strict=sum(r["strict_gate"] for r in rows)
    # Fixed boundary checks remain diagnostic on the original 16-second cut,
    # despite removal of that ownership seam in the experimental mode.
    seam_regressions=[]
    for row in rows:
        a,b=row["baseline"]["seams"],row["candidate"]["seams"]
        if (b["missing_near_attacks"]>a["missing_near_attacks"]
                or b["unmatched_near_attacks"]>a["unmatched_near_attacks"]
                or b["continuous_crossings"]<a["continuous_crossings"]):
            seam_regressions.append(row["id"])
    candidate=(strict==len(rows) and all(r["reference_metrics_reproduced"] and not r["lost_groups"] for r in rows)
               and not seam_regressions and all(v["pass_nonregression"] for group in metrics.values() for v in group.values()))
    return dict(schema="pianino-whole-context-summary-v1",cases=len(rows),strict_pass_count=strict,
                prior_strict_pass_count=len(rows)-len(FAILURES),metrics=metrics,
                reference_metrics_reproduced=all(r["reference_metrics_reproduced"] for r in rows),
                seam_regressions=seam_regressions,candidate_qualifies_for_expanded_study=candidate,
                production_default_changed=False,release_accepted=False,rows=rows)


def aggregate(folder):
    rows=[]
    for track in CASES:
        result,_=bounded_read(folder/("whole-context-"+track)/"whole-context-result.json")
        require(result["schema"]==SCHEMA and result["track"]==track and result["complete"] is True
                and result["release_accepted"] is False and result["model_lock_sha256"]==ev.LOCK
                and result["original_source_commit"]==ev.SOURCE,"Incomplete source proof")
        for row in result["rows"]:
            path=folder/("whole-context-"+track)/(row["id"]+".whole.mid")
            require(ev.digest(path)==row["candidate_midi_sha256"],"Retained actual candidate MIDI differs")
            rows.append(row)
    report=summarize(rows)
    ev.write_json(folder/"whole-context-summary.json",report)
    print("WHOLE_CONTEXT_MEASURED",json.dumps({k:v for k,v in report.items() if k!="rows"}),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("action",choices=("preflight","measure","aggregate"))
    for name in ("root","work","host","source","prior-folder","full"):
        p.add_argument("--"+name,type=Path)
    p.add_argument("--track",choices=tuple(CASES))
    a=p.parse_args()
    if a.action=="preflight":
        preflight(a.host)
    elif a.action=="measure":
        run(a.root,a.work,a.host,a.source,a.prior_folder,a.full,a.track)
    else:
        aggregate(a.work)
