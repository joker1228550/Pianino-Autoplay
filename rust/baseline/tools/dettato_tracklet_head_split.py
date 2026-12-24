#!/usr/bin/env python3
"""Actual shared-prediction split replay on fixed real development fragments.

Use the exact prior MusicNet annotation and upstream metric receipts.
Reuse the raw pinned V3 upstream references after checking their exact producer,
artifact digests, source identity and agreement with the original receipts.
New native baseline must reproduce retained original MIDI.
Score pitch/offset, GM, fixed-pair partition and unique coverage independently.
"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re

import dettato_eval as ev
import dettato_musicnet_expanded as expanded
from dettato_musicnet_verified import bounded_read
from dettato_partition_report import partition, unique_pairs

# Preserve the three v1 windows, add two frozen development windows.
# No selection by the new results and no holdout/production claim.
CASES = {"1819": 2, "2106": 1, "2303": 0, "2382": 1, "2416": 1}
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
    v3,v3_sha=bounded_read(args.prior_v3/"report.json")
    prior_evidence=args.prior_v3/"stage"/"evidence"
    ref,ref_sha=bounded_read(prior_evidence/(name+".reference.json"))
    reference_proc,_=bounded_read(prior_evidence/"reference-recreated.measurement.json")
    require(v3["schema"]=="pianino.dettato.tracklet-head-split-replay.v3"
            and v3["track"]==track and v3["case"]==name
            and v3["source_sha256"]==case["source_sha256"] and v3["model_lock"]==ev.LOCK
            and v3["original_midi_sha256"]==ev.digest(old) and v3["baseline_exact"] is True
            and ev.digest(prior_evidence/"baseline.mid")==ev.digest(old)==v3["baseline_midi_sha256"]
            and ev.digest(prior_evidence/"candidate.mid")==v3["candidate_midi_sha256"]
            and ref_sha==v3["recreated_reference_sha256"] and reference_proc==v3["reference_process"]
            and v3["full_T18_accepted"] is False and v3["production_default_changed"] is False,
            "Retained V3 source or receipt binding changed")
    require(reference_proc["exit_code"]==0 and not reference_proc["timeout"]
            and reference_proc["peak_rss_kib"]>0,"Retained upstream reconstruction failed")
    for file in (name+".reference.json","reference-recreated.measurement.json"):
        (evidence/file).write_bytes((prior_evidence/file).read_bytes())
    require(ref["source_commit"]==ev.SOURCE and ref["input_sha256"]==case["source_sha256"]
            and ref["engine"]=="upstream-2.0.1" and ref["device"]=="cpu" and ref["threads"]==2,
            "Recreated reference source binding changed")
    exact_reference_metrics=all(expanded.canonical(a)==expanded.canonical(b) for a,b in (
        (ev.annotation_comparison(case,ref["notes"]),prior["scores"]["reference_truth"]),
        (ev.annotation_comparison(case,ref["notes"],True),prior["gm_annotation"]["upstream"]),
        (ev.compare(ref["notes"],before),prior["scores"]["parity_pitch"]),
        (ev.compare(ref["notes"],before,True),prior["scores"]["parity_program"])))
    require(exact_reference_metrics==v3["historical_reference_metrics_exact"],
            "V3 reference comparison drift")
    env.update(PIANINO_DETTATO_CPU_LIMIT="4",PIANINO_DETTATO_PARTITION_REPLAY="1",
               PIANINO_DETTATO_TRACKLET_HEAD_REPLAY="1")
    proc,stdout=ev.measured([args.host,"--dettato-native-instrument-study",models,source,midi],
                            evidence,"shared",1200,env)
    status=json.loads(stdout.strip())
    require(proc["exit_code"]==0 and not proc["timeout"] and proc["peak_rss_kib"]>0
            and status["status"]=="completed" and status["engine"]=="dettato-native",
            "Shared original graph failed")
    require(ev.digest(source)==case["source_sha256"] and ev.verify_models(models)==pins,
            "Input/weights changed")
    # Baseline drift is recorded as a refusal, never hidden or compared as
    # if this were the exact historical output. Keep same-process A/B too.
    actual=read_rows(midi,case["seconds"])
    baseline_exact=midi.read_bytes()==old.read_bytes()
    lines=(evidence/"shared.stderr.txt").read_text(encoding="utf-8").splitlines()
    diagnostics=[json.loads(line) for line in lines if line.startswith("{")]
    replay=[r for r in diagnostics if r.get("partition_replay")=="shared-predictions-v2"]
    require([r["min_notes"] for r in replay]==[1,8,16,24,30]
            and replay[-1]["policy"]=="tracklet-head-corroborated-v4","Wrong explicit replay policy")
    candidate=replay[-1]
    hexdata=candidate["midi_hex"]
    require(type(hexdata) is str and 0<len(hexdata)<=1024*1024 and len(hexdata)%2==0
            and re.fullmatch("[0-9a-f]+",hexdata),"Invalid candidate receipt")
    out=evidence/"candidate.mid"
    out.write_bytes(bytes.fromhex(hexdata))
    after=read_rows(out,case["seconds"])
    require(len(after)==candidate["notes"] and len(actual)==status["notes"],"Actual MIDI count mismatch")
    split=[r for r in diagnostics if r.get("tracklet_head_split")=="v4"]
    require(split and all(set(r)=={"tracklet_head_split","before","after","examined","supported","ambiguous","accepted","split_rows","aggregate_refusals","remainder_refusals","protected_parents","note_refusals","rows"}
            and 0<=r["accepted"]<=r["examined"]<=r["before"]<=r["after"]<=r["rows"]<=4096
            and 0<=r["protected_parents"]<=r["before"]-r["examined"]
            and 0<=r["note_refusals"]<=3*r["rows"]
            and 0<=r["aggregate_refusals"]<=r["examined"]
            and 0<=r["remainder_refusals"]<=r["examined"]
            and r["accepted"]+r["aggregate_refusals"]+r["remainder_refusals"]<=r["examined"]
            and 0<=r["split_rows"]<=r["rows"]
            and (r["after"]>r["before"])==(r["accepted"]>0) for r in split),
            "Incomplete or invalid candidate activation counters")
    frozen=[r for r in diagnostics if r.get("frozen_program_projection")=="v1"]
    require(len(frozen)==1 and set(frozen[0])=={"frozen_program_projection","accepted","reason","changed","restored_releases"}
            and type(frozen[0]["accepted"]) is bool and 0<=frozen[0]["changed"]<=len(actual)
            and 0<=frozen[0]["restored_releases"]<=len(actual),"Missing exact frozen projection receipt")
    projection=frozen[0]
    metrics=compare(case,actual,after,ref["notes"])
    require(metrics["identity_exact"] and metrics["drums_exact"],"Frozen projection changed serialized note identity")
    if not projection["accepted"]:
        require(out.read_bytes()==midi.read_bytes() and not metrics["changed"]
                and projection["changed"]==projection["restored_releases"]==0
                and isinstance(projection["reason"],str),"Refusal did not preserve exact baseline")
    else:
        require(projection["reason"] is None,"Accepted projection has a refusal")
    report=dict(schema="pianino.dettato.tracklet-head-split-replay.v4",track=track,case=name,
                frozen_projection=projection,
                source_sha256=case["source_sha256"],host_sha256=ev.digest(args.host),
                model_lock=ev.LOCK,original_midi_sha256=ev.digest(old),
                baseline_midi_sha256=ev.digest(midi),candidate_midi_sha256=ev.digest(out),
                baseline_exact=baseline_exact,old_notes=len(before),process=proc,
                split=split,metrics=metrics,original_strict_gate=prior["diagnostic_parity_pass"],
                reference_process=reference_proc,recreated_reference_sha256=ref_sha,
                reference_reused_from_v3=True,v3_producer_run=51664317024,v3_report_sha256=v3_sha,
                historical_reference_metrics_exact=exact_reference_metrics,
                historical_raw_reference_available=False,
                eligible_for_further_validation=baseline_exact and exact_reference_metrics and metrics["qualifies"] and metrics["changed"] and any(r["accepted"]>0 for r in split),
                full_T18_accepted=False,heldout_confirmed=False,production_default_changed=False)
    ev.write_json(args.work/"report.json",report)
    print(json.dumps(report,sort_keys=True))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--host",type=Path,required=True)
    p.add_argument("--prior-v3",type=Path,required=True)
    p.add_argument("--artifacts",type=Path,required=True)
    p.add_argument("--work",type=Path,required=True)
    p.add_argument("--track",choices=CASES,required=True)
    a=p.parse_args()
    a.host=a.host.resolve()
    a.prior_v3=a.prior_v3.resolve()
    a.work=a.work.resolve()
    run(a)
