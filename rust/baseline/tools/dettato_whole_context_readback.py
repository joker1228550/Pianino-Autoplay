#!/usr/bin/env python3
"""Recompute measured whole-context rejection from exact retained MIDI and truth.

The original whole-source upstream notes were not uploaded by the expanded
cohort. Their historical metrics are preserved, not fabricated. Fresh
reference notes, actual ordinary/candidate MIDI and the frozen annotation
are independently parsed. No inference or new acceptance policy.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import re

import dettato_eval as ev
import dettato_whole_context as whole
import dettato_musicnet_expanded as expanded
import dettato_instrument_scope as scope
from dettato_musicnet_verified import bounded_read

require=ev.require
SCHEMA="pianino-whole-context-independent-rejection-v1"
LIMIT=32*1024*1024


def regular(path):
    require(path.is_file() and not path.is_symlink() and 0<path.stat().st_size<=LIMIT,
            "Missing bounded evidence: "+path.name)
    return path


def read(path):
    return bounded_read(regular(path))[0]


def same(a,b):
    return whole.canonical(a)==whole.canonical(b)


def differences(old,new,path=""):
    """Report exact leaf differences; do not infer numerical causality."""
    if isinstance(old,dict) and isinstance(new,dict):
        require(set(old)==set(new),"Changed metric schema: "+path)
        return [r for k in sorted(old) for r in differences(old[k],new[k],path+"."+k if path else k)]
    if same(old,new):
        return []
    return [dict(field=path,previous=old,fresh=new)]


def witness(case,base,candidate):
    truth=case["truth"]
    a,b=(ev.seam_report(truth,notes,case["seconds"]) for notes in (base,candidate))
    require(len(a["boundaries"])==len(b["boundaries"]),"Changed seam geometry")
    result=[]
    for left,right in zip(a["boundaries"],b["boundaries"],strict=True):
        require(left["seam_seconds"]==right["seam_seconds"]
                and left["near_attack_truth"]==right["near_attack_truth"],"Changed truth ownership")
        before={x["truth_index"]:x for x in left["crossing"]}
        after={x["truth_index"]:x for x in right["crossing"]}
        require(set(before)==set(after),"Changed crossing truth")
        lost=sorted(i for i,x in before.items() if x["continuous"] and not after[i]["continuous"])
        restored=sorted(i for i,x in before.items() if not x["continuous"] and after[i]["continuous"])
        newly_missing=sorted(set(right["missing_near_attacks"])-set(left["missing_near_attacks"]))
        recovered=sorted(set(left["missing_near_attacks"])-set(right["missing_near_attacks"]))
        result.append(dict(seam_seconds=left["seam_seconds"],lost_continuous_truth=lost,
                           recovered_continuous_truth=restored,newly_missing_truth=newly_missing,
                           recovered_near_truth=recovered,
                           unmatched_before=len(left["unmatched_near_attacks"]),
                           unmatched_after=len(right["unmatched_near_attacks"])))
    return result


def program_rows(case,base,candidate):
    rows=[]
    for drum,program in sorted({(n["drum"],n["program"]) for n in case["truth"]}):
        t=[n for n in case["truth"] if (n["drum"],n["program"])==(drum,program)]
        a,b=(ev.compare(t,[n for n in arm if (n["drum"],n["program"])==(drum,program)],True)
             for arm in (base,candidate))
        rows.append(dict(drum=drum,program=program,truth=len(t),baseline_matched=a["matched"],
                         candidate_matched=b["matched"],baseline_onset_f1=a["onset_f1"],
                         candidate_onset_f1=b["onset_f1"]))
    return rows


def recheck(track,folder,prior,full):
    report=read(folder/"whole-context-result.json")
    old,old_sha=bounded_read(regular(prior/"long-evaluation.json"))
    measured=read(prior/"expanded-measurement.json")
    cases,case_sha=bounded_read(regular(folder/"corpus.json"))
    stage=report["stage"]
    require(report["schema"]==whole.SCHEMA and report["track"]==track
            and report["complete"] is True and report["release_accepted"] is False
            and report["original_source_commit"]==ev.SOURCE and report["model_lock_sha256"]==ev.LOCK
            and re.fullmatch(r"[0-9a-f]{64}",report["host_sha256"]) is not None,
            "Invalid candidate source envelope")
    require(old["schema"]=="pianino-dettato-long-evaluation-v1"
            and old["model_lock_sha256"]==ev.LOCK and old["original_source_commit"]==ev.SOURCE
            and measured["schema"]=="pianino-musicnet-expanded-measurement-v1"
            and measured["evaluation_sha256"]==old_sha and measured["measurement_complete"] is True
            and measured["release_accepted"] is False and measured["heldout_confirmed"] is False
            and stage==measured["stage"] and stage["corpus_sha256"]==case_sha
            and stage["records"]==[r for r in full["records"] if r["track"]==track]
            and stage["members"]==[r for r in full["members"] if r["track"]==track],
            "Candidate source/truth is not the frozen original")
    frozen=stage["records"][0]["windows"]
    require([c["id"] for c in cases]==[w["id"] for w in frozen]
            ==[r["case"] for r in old["results"]]==[r["id"] for r in measured["rows"]]
            and len(cases)==3 and [r["id"] for r in report["rows"]]==list(whole.CASES[track]),
            "Wrong candidate or prior case inventory")
    for case,w in zip(cases,frozen,strict=True):
        require(case["source_sha256"]==w["wav_sha256"]
                and expanded.truth_hash(case["truth"])==w["truth_sha256"]
                and len(case["truth"])==w["notes"] and case["rate"]==w["rate"]
                and case["seconds"]==w["frames"]/w["rate"]
                and case["velocity_truth"]=="not-annotated","Changed frozen case")
    lookup={c["id"]:(c,o,m,w) for c,o,m,w in zip(cases,old["results"],measured["rows"],frozen,strict=True)}
    checked=[]
    for row in report["rows"]:
        name=row["id"]
        case,o,m,w=lookup[name]
        require(same(row,read(folder/(name+".whole-comparison.json")))
                and row["track"]==track and row["source_sha256"]==o["source_sha256"]==m["source_sha256"]==case["source_sha256"]
                and m["truth_sha256"]==w["truth_sha256"]
                and row["prior_gate"] is o["diagnostic_parity_pass"] is m["diagnostic_parity_pass"]
                and row["prior_gate"] is (name not in whole.FAILURES)
                and o["measured"] is True,"Changed per-case measurement")
        base_path=regular(prior/(name+".long.mid"))
        candidate_path=regular(folder/(name+".whole.mid"))
        require(ev.digest(base_path)==row["baseline_midi_sha256"]==o["midi_sha256"]==m["native_midi_sha256"]
                and ev.digest(candidate_path)==row["candidate_midi_sha256"],"Actual MIDI digest differs")
        base=ev.inspect_native_smf(base_path.read_bytes(),case["seconds"])["notes"]
        candidate=ev.inspect_native_smf(candidate_path.read_bytes(),case["seconds"])["notes"]
        ref=read(folder/(name+".reference.json"))
        require(ref["source_commit"]==ev.SOURCE and ref["input_sha256"]==case["source_sha256"]
                and abs(ref["seconds"]-case["seconds"])<=1/case["rate"],"Changed fresh reference")
        refnotes=ref["notes"]
        base_score=whole.scores(case,base,refnotes)
        candidate_score=whole.scores(case,candidate,refnotes)
        require(same(base_score,row["baseline"]) and same(candidate_score,row["candidate"])
                and same(base_score["pitch"],o["native_truth"])
                and same(base_score["gm"],m["gm_annotation"]["native"])
                and same(base_score["seams"],o["native_seams"]),"Actual score or seam readback differs")
        earlier=dict(parity_pitch=o["parity_pitch"],parity_gm=o["parity_program"],
                     annotation_pitch=o["reference_truth"],annotation_gm=m["gm_annotation"]["upstream"])
        fresh=dict(parity_pitch=base_score["parity_pitch"],parity_gm=base_score["parity_gm"],
                   annotation_pitch=ev.annotation_comparison(case,refnotes),
                   annotation_gm=ev.annotation_comparison(case,refnotes,True))
        changed=differences(earlier,fresh)
        require(row["reference_metrics_reproduced"] is (not changed),"Reference reproduction gate changed")
        gate=whole.gate(candidate_score["parity_pitch"],candidate_score["parity_gm"])
        lost=whole.lost_groups(case,base,candidate)
        require(row["strict_gate"] is gate and same(row["lost_groups"],lost),"Original quality gate changed")
        for arm,suffix in (("reference_process",".fresh-reference"),("candidate_process",".whole")):
            receipt=read(folder/(name+suffix+".measurement.json"))
            require(same(receipt,row[arm]),"Process receipt changed")
            scope.process_succeeded(receipt,name)
        status=read(folder/(name+".whole.stdout.txt"))
        require(status==dict(status="completed",engine="dettato-native-whole-context",
                             source_rate=case["rate"],segments=1,notes=len(candidate)),"Wrong native status")
        diag=ev.native_diagnostics(regular(folder/(name+".whole.stderr.txt")))
        require(same(whole.geometry(diag,w["frames"],w["rate"],len(candidate)),row["geometry"]),
                "Candidate geometry readback differs")
        checked.append(dict(id=name,strict_gate=gate,prior_gate=row["prior_gate"],
                            reference_metric_differences=changed,lost_groups=lost,
                            programs=program_rows(case,base,candidate),
                            seams=witness(case,base,candidate),
                            candidate_midi_sha256=row["candidate_midi_sha256"]))
    return report["rows"],checked


def audit(folder,prior,frozen,summary):
    full=read(frozen)
    _,plan_sha=expanded.load_plan()
    require(full["schema"]==expanded.SCHEMA and full["plan_sha256"]==plan_sha
            and full["case_count"]==30 and full["release_accepted"] is False,"Wrong frozen corpus")
    rows,checks=[],[]
    for track in whole.CASES:
        a,b=recheck(track,folder/("whole-context-"+track),prior/("expanded-"+track),full)
        rows.extend(a)
        checks.extend(b)
    result=whole.summarize(rows)
    require(same(result,read(summary)),"Original aggregate changed")
    return dict(schema=SCHEMA,case_count=len(checks),cases=checks,strict_pass_count=result["strict_pass_count"],
                prior_strict_pass_count=result["prior_strict_pass_count"],
                strict_failures=[r["id"] for r in checks if not r["strict_gate"]],
                reference_mismatch=[r["id"] for r in checks if r["reference_metric_differences"]],
                lost_group_cases=[r["id"] for r in checks if r["lost_groups"]],
                seam_regressions=result["seam_regressions"],
                candidate_qualifies_for_expanded_study=result["candidate_qualifies_for_expanded_study"],
                original_reference_notes_retained=False,new_inference=False,raw_pcm_reacquired=False,
                model_quality_accepted=False,production_default_changed=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("folder","prior","frozen","summary","report"):
        p.add_argument("--"+name,type=Path,required=True)
    a=p.parse_args()
    result=audit(a.folder,a.prior,a.frozen,a.summary)
    with a.report.open("x",encoding="utf-8") as f:
        json.dump(result,f,indent=2,sort_keys=True,allow_nan=False)
        f.write("\n")
    print("WHOLE_CONTEXT_INDEPENDENT",json.dumps({k:v for k,v in result.items() if k!="cases"},sort_keys=True),flush=True)
    for row in result["cases"]:
        if row["reference_metric_differences"] or row["lost_groups"] or row["id"] in result["seam_regressions"]:
            print("WHOLE_CONTEXT_WITNESS",json.dumps({k:row[k] for k in ("id","reference_metric_differences","lost_groups","seams")},allow_nan=False),flush=True)


if __name__=="__main__":
    main()
