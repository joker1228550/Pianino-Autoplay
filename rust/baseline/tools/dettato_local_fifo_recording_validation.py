#!/usr/bin/env python3
"""Predeclared recording-disjoint validation of the frozen FIFO v2 policy.

Use the middle window of each of the five recordings outside the five
local-support development recordings. This is policy validation within
the historical public development cohort, NOT an independent held-out
dataset or evidence of unknown model-training exposure. No tuning,
recording-dependent routing, changed Rust/model bytes, or promotion.
"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import sys

import dettato_eval as ev
import dettato_musicnet_expanded as expanded
from dettato_musicnet_verified import bounded_read
from dettato_partition_report import partition, unique_pairs

# Entire complement of the five development recordings; middle window
# for every recording, fixed before looking at the new policy outputs.
CASES = {track: 1 for track in ("1759", "2191", "2298", "2556", "2628")}
DEVELOPMENT = {"1819", "2106", "2303", "2382", "2416"}
require = ev.require


def read_rows(path, seconds):
    return ev.inspect_native_smf(path.read_bytes(), seconds)["notes"]


def compare(case, old, new, reference):
    def identity(notes):
        return Counter((n["on"], n["off"], n["pitch"], n["drum"], n["velocity"]) for n in notes)
    def drums(notes):
        return Counter((n["on"], n["off"], n["pitch"], n["program"], n["velocity"])
                       for n in notes if n["drum"])
    truth = [n for n in case["truth"] if not n["drum"]]
    a, b = ([n for n in rows if not n["drum"]] for rows in (old,new))
    am,bm = unique_pairs(truth,a),unique_pairs(truth,b)
    common=sorted(set(am)&set(bm))
    labels=[truth[i]["program"] for i in common]
    before=partition(labels,[a[am[i]]["program"] for i in common])
    after=partition(labels,[b[bm[i]]["program"] for i in common])
    gm_a,gm_b = [ev.annotation_comparison(case,rows,True) for rows in (old,new)]
    ref_a,ref_b = [ev.compare(reference,rows,True) for rows in (old,new)]
    pitch_a,pitch_b=[ev.annotation_comparison(case,rows) for rows in (old,new)]
    same=identity(old)==identity(new)
    same_drums=drums(old)==drums(new)
    changed=Counter((n["on"],n["off"],n["pitch"],n["program"],n["drum"],n["velocity"])
                    for n in old)!=Counter((n["on"],n["off"],n["pitch"],n["program"],n["drum"],n["velocity"])
                    for n in new)
    nonregression=all(y[k]>=x[k] for x,y in ((gm_a,gm_b),(ref_a,ref_b),(pitch_a,pitch_b))
                      for k in ("onset_f1","offset_f1"))
    partition_ok=(after["merged_pairs"]<=before["merged_pairs"]
                  and after["split_pairs"]<=before["split_pairs"]
                  and set(am)<=set(bm))
    return dict(identity_exact=same,drums_exact=same_drums,changed=changed,
                unique_before=len(am),unique_after=len(bm),common=len(common),
                before_partition=before,after_partition=after,
                annotation_before=gm_a,annotation_after=gm_b,
                upstream_before=ref_a,upstream_after=ref_b,
                pitch_before=pitch_a,pitch_after=pitch_b,
                nonregression=nonregression,partition_nonregression=partition_ok,
                qualifies=same and same_drums and nonregression and partition_ok)


def validate_lineage(local,before,after,seconds,accepted):
    rows=local["lineage"]
    require(isinstance(rows,list) and (len(rows)==len(before) or (not accepted and not rows)),
            "Missing or partial owner evidence")
    keys={"unsupported":"unsupported","remainder":"remainder","supported":"supported",
          "policy-conflict":"policy_conflict","drum":"drums"}
    counts=Counter()
    owners=set()
    frozen=local.get("frozen_fifo_routes", [])
    require(isinstance(frozen,list) and all(isinstance(k,list) and len(k)==3
            and type(k[0]) is bool and all(type(v) is int and 0<=v<=127 for v in k[1:]) for k in frozen),
            "Invalid frozen route inventory")
    frozen=set(map(tuple,frozen))
    require(len(frozen)==len(local.get("frozen_fifo_routes", [])), "Duplicate frozen route")
    for i,row in enumerate(rows):
        require(row["event"]==i and row["evidence"] in keys and type(row["drum"]) is bool
                and 0<=row["segment"]<local["contexts"] and row["row"]>=0 and row["track"]>=0,
                "Wrong owner evidence")
        kind=row["evidence"]
        counts[keys[kind]]+=1
        require((kind=="drum")==row["drum"] and (row["context_row"] is None)==row["drum"],
                "Drum lineage differs")
        if not row["drum"]:
            owner=(row["segment"],row["context_row"])
            require(owner not in owners and type(owner[1]) is int and owner[1]>=0,"Duplicate context owner")
            owners.add(owner)
        proposal=row["proposal"]
        require((proposal is not None)==(kind in ("supported","policy-conflict"))
                and (proposal is None or type(proposal) is int and 0<=proposal<=127),
                "Invalid local proposal")
        blocked=((row["drum"],row["baseline_program"],row["pitch"]) in frozen
                 or (row["drum"],proposal,row["pitch"]) in frozen)
        expected=proposal if accepted and kind=="supported" and not blocked else row["baseline_program"]
        require(row["candidate_program"]==expected,"Unsupported or refused owner relabelled")
    require(all(local[key]==counts[key] for key in keys.values())
            and local["changed_notes"]==sum(r["baseline_program"]!=r["candidate_program"] for r in rows),
            "Support counters differ")
    if not rows:
        require(not accepted,"Candidate without owner evidence")
        return
    # Independently reconstruct canonical FIFO per route from raw owners.
    # For v2, raw ambiguous intervals are never assigned a guessed release.
    # Instead compare the actual resulting serialized interval multiset.
    final=round(seconds*9600)
    def grouped(key):
        groups={}
        for row in rows:
            begin=round(row["onset"]*9600)
            end=min(final,max(begin+1,round(row["offset"]*9600)))
            require(0<=begin<end<=final,"Invalid raw owner interval")
            route=(row["drum"],0 if row["drum"] else row[key],row["pitch"])
            groups.setdefault(route,[]).append((begin,row["velocity"],end))
        return {route:sorted(events) for route,events in groups.items()}
    def ambiguous(groups):
        return {route for route,events in groups.items()
                if any(a[2]>b[2] for a,b in zip(events,events[1:]))}
    old_groups,new_groups=grouped("baseline_program"),grouped("candidate_program")
    require(ambiguous(old_groups)==ambiguous(new_groups)==frozen,"Unfrozen ambiguous route")
    require(all(old_groups[key]==new_groups[key] for key in frozen),"Frozen route changed")
    def owned(groups):
        out=Counter()
        for (drum,program,pitch),events in groups.items():
            ends=sorted(e[2] for e in events)
            for (begin,velocity,_),end in zip(events,ends):
                require(begin<end,"Invalid FIFO serialization")
                out[(begin,end,pitch,velocity,drum,program)]+=1
        return out
    def wire(notes):
        return Counter((round(n["on"]*9600),round(n["off"]*9600),n["pitch"],n["velocity"],
                        n["drum"],n["program"]) for n in notes)
    require(owned(old_groups)==wire(before)
            and owned(new_groups)==wire(after),"Native owner ledger differs from actual MIDI")


def run(args):
    track=args.track
    args.work.mkdir()
    original, _=bounded_read(args.artifacts/"expanded-summary"/"expanded-summary.json")
    require(original["strict_parity_pass_count"]==26 and original["case_count"]==30,
            "Original strict cohort changed")
    expanded.stage(args.work/"mirror",args.work/"stage",track)
    stage=args.work/"stage"
    staged,cases=expanded.check_stage(args.work/"mirror",stage,
        args.artifacts/"expanded-frozen-cohort"/"expanded-stage.json")
    models=stage/"models"
    models.mkdir()
    for name,revision,filename,size,checksum in ev.pinned_files():
        target=models/name
        target.mkdir(exist_ok=True)
        ev.fetch_file("https://huggingface.co/kobimusic/"+name+"/resolve/"+revision+"/"+filename,
                      target/filename,size,checksum)
    pins=ev.verify_models(models)
    evidence=stage/"evidence"
    require(track not in DEVELOPMENT and len(cases)==3, "Not a preregistered validation recording")
    case=cases[CASES[track]]
    name=case["id"]
    prior=next(r for r in original["rows"] if r["id"]==name)
    require(case["source_sha256"]==prior["source_sha256"]
            and expanded.truth_hash(case["truth"])==prior["truth_sha256"],"Source binding changed")
    shard=args.artifacts/("expanded-"+track)
    evaluation,evaluation_hash=bounded_read(shard/"long-evaluation.json")
    measurement,_=bounded_read(shard/"expanded-measurement.json")
    source_row=next(r for r in evaluation["results"] if r["case"]==name)
    require(evaluation_hash==measurement["evaluation_sha256"]
            and evaluation["model_lock_sha256"]==ev.LOCK
            and evaluation["original_source_commit"]==ev.SOURCE
            and source_row["source_sha256"]==case["source_sha256"]
            and source_row["midi_sha256"]==prior["native_midi_sha256"],"Original receipt binding changed")
    old=shard/(name+".long.mid")
    require(ev.digest(old)==prior["native_midi_sha256"],"Retained actual MIDI changed")
    before=read_rows(old,case["seconds"])
    source=args.work/"stage"/"corpus"/case["file"]
    midi=evidence/"baseline.mid"
    env={k:v for k,v in os.environ.items() if not k.startswith("PIANINO_DETTATO_")}
    env.update(PYTHONDONTWRITEBYTECODE="1",HF_HUB_OFFLINE="1",
               OMP_NUM_THREADS="2",MKL_NUM_THREADS="2",OPENBLAS_NUM_THREADS="2")
    ev.graph(stage,args.host)
    reference_proc,_=ev.measured([sys.executable,Path(ev.__file__).resolve(),"reference-child",
        "--work",stage,"--source",args.upstream,"--case",name],evidence,"reference-recreated",1200,env)
    require(reference_proc["exit_code"]==0 and not reference_proc["timeout"]
            and reference_proc["peak_rss_kib"]>0,"Pinned upstream reconstruction failed")
    ref,ref_sha=bounded_read(evidence/(name+".reference.json"))
    require(ref["source_commit"]==ev.SOURCE and ref["input_sha256"]==case["source_sha256"]
            and ref["engine"]=="upstream-2.0.1" and ref["device"]=="cpu" and ref["threads"]==2,
            "Recreated reference source binding changed")
    exact_reference_metrics=all(expanded.canonical(a)==expanded.canonical(b) for a,b in (
        (ev.annotation_comparison(case,ref["notes"]),prior["scores"]["reference_truth"]),
        (ev.annotation_comparison(case,ref["notes"],True),prior["gm_annotation"]["upstream"]),
        (ev.compare(ref["notes"],before),prior["scores"]["parity_pitch"]),
        (ev.compare(ref["notes"],before,True),prior["scores"]["parity_program"])))
    env.update(PIANINO_DETTATO_CPU_LIMIT="4",PIANINO_DETTATO_LOCAL_SUPPORT_REPLAY="1",
               PIANINO_DETTATO_LOCAL_SUPPORT_FROZEN_FIFO="1")
    proc,stdout=ev.measured([args.host,"--dettato-native-instrument-scope",models,source,midi],
                            evidence,"shared",1200,env)
    status=json.loads(stdout.strip())
    require(proc["exit_code"]==0 and not proc["timeout"] and proc["peak_rss_kib"]>0
            and status["status"]=="completed" and status["engine"]=="dettato-native",
            "Actual original graph failed")
    require(ev.digest(source)==case["source_sha256"] and ev.verify_models(models)==pins,
            "Input/weights changed")
    actual=read_rows(midi,case["seconds"])
    baseline_exact=midi.read_bytes()==old.read_bytes()
    lines=(evidence/"shared.stderr.txt").read_text(encoding="utf-8").splitlines()
    diagnostics=[json.loads(line) for line in lines if line.startswith("{")]
    receipts=[r for r in diagnostics if r.get("local_supported_owners")=="v2"]
    require(len(receipts)==1,"Expected one explicit local support receipt")
    local=receipts[0]
    require(local["baseline_notes"]==len(actual)==status["notes"]
            and local["status"] in ("candidate","refused"),"Wrong baseline or status")
    accepted=local["status"]=="candidate"
    hexdata=local.pop("midi_hex")
    out=evidence/"candidate.mid"
    if accepted:
        require(local["identity_preserved"] is True and local["reason"] is None
                and type(hexdata) is str and 0<len(hexdata)<=1024*1024
                and len(hexdata)%2==0 and re.fullmatch("[0-9a-f]+",hexdata),
                "Invalid candidate receipt")
        out.write_bytes(bytes.fromhex(hexdata))
    else:
        require(local["identity_preserved"] is False and isinstance(local["reason"],str)
                and local["changed_notes"]==0 and hexdata is None,"Invalid refusal")
        out.write_bytes(midi.read_bytes())
    after=read_rows(out,case["seconds"])
    metrics=compare(case,actual,after,ref["notes"])
    require(metrics["identity_exact"] and metrics["drums_exact"],"Actual serialized event identity changed")
    validate_lineage(local,actual,after,case["seconds"],accepted)
    # Same frozen strict parity thresholds as the original 30-window study.
    def strict(rows):
        pitch=ev.compare(ref["notes"],rows)
        program=ev.compare(ref["notes"],rows,True)
        return pitch["onset_f1"]>=.95 and pitch["offset_f1"]>=.90 and program["onset_f1"]>=.90
    baseline_strict,candidate_strict=strict(actual),strict(after)
    if baseline_exact and exact_reference_metrics:
        require(baseline_strict is prior["diagnostic_parity_pass"], "Original strict parity gate differs")
    if not accepted:
        require(out.read_bytes()==midi.read_bytes() and not metrics["changed"], "Refusal altered original MIDI")
    qualified=baseline_exact and exact_reference_metrics and metrics["qualifies"] and (not baseline_strict or candidate_strict)
    report=dict(schema="pianino.dettato.local-supported-owners.validation.v1",track=track,case=name,
                window_index=CASES[track],recording_disjoint_from_policy_development=True,
                historical_public_development_only=True,model_training_exposure="unverified",
                baseline_strict_gate=baseline_strict,candidate_strict_gate=candidate_strict,
                validation_nonregression=qualified,
                support={k:v for k,v in local.items() if k!="lineage"},
                source_sha256=case["source_sha256"],host_sha256=ev.digest(args.host),
                model_lock=ev.LOCK,original_midi_sha256=ev.digest(old),
                baseline_midi_sha256=ev.digest(midi),candidate_midi_sha256=ev.digest(out),
                baseline_exact=baseline_exact,old_notes=len(before),process=proc,
                metrics=metrics,original_strict_gate=prior["diagnostic_parity_pass"],
                recreated_reference_sha256=ref_sha,historical_reference_metrics_exact=exact_reference_metrics,
                reference_process=reference_proc,
                eligible_for_further_validation=qualified and accepted
                    and metrics["changed"] and local["changed_notes"]>0,
                full_T18_accepted=False,heldout_confirmed=False,production_default_changed=False)
    ev.write_json(evidence/"local-lineage.json",local)
    ev.write_json(args.work/"report.json",report)
    print(json.dumps(report,sort_keys=True))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--host",type=Path,required=True)
    p.add_argument("--upstream",type=Path,required=True)
    p.add_argument("--artifacts",type=Path,required=True)
    p.add_argument("--work",type=Path,required=True)
    p.add_argument("--track",choices=CASES,required=True)
    a=p.parse_args()
    a.host=a.host.resolve()
    a.upstream=a.upstream.resolve()
    a.work=a.work.resolve()
    run(a)
