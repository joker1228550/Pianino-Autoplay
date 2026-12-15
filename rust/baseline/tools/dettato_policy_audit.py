"""Review fixed real-recording replay policies using existing JSON receipts.

No inference or threshold selection. Report instrument-level regressions
rather than hiding them behind the aggregate GM score. Preserve the
existing evaluator's gate, including incomplete and ambiguous matches.
"""
import argparse
from collections import defaultdict
import json
import math
from pathlib import Path

from dettato_eval import LOCK, SOURCE, REPLAY_MIN_NOTES
from dettato_recording_summary import counts, combine, metrics, require, read, SHA

KNOWN = {
    "9601d025768ef1e41c0eecc7492c82b93d276febe9f40f6270061ba1fad8c962": (
        "13c8d2f02c452be5fa7f08a79aaf8b7c6d8829fb118223ea0b37205bf92cdd0a",
        ("f8b172dbbeaab82b80c8f8f3c3a6f1a95d68de7c4d208488adb9a4c5b3fb71a6",)*3
        + ("815ec35d429db1ce5c8351a129fa6261d2292ebcac0bc0a1a8e9e334e0a5ee33",
           "f8b172dbbeaab82b80c8f8f3c3a6f1a95d68de7c4d208488adb9a4c5b3fb71a6")),
    "c84afbc6b2c4c989229697844045a0eb202fabeff07b3ad9c92cf451917fec61": (
        "974b4336fc49951aa2756c02661cafdfc4969ff3ede6d2599caf456892a58b0e",
        ("974b4336fc49951aa2756c02661cafdfc4969ff3ede6d2599caf456892a58b0e",)*5),
    "a14340b3a3c055780af1867ec7756f48b569791b1713190d97223b0679dfda08": (
        "483af82f7048104a0543d01fc88d18a76c801a3c144ce24425dc7a13b96a70fa",
        ("483af82f7048104a0543d01fc88d18a76c801a3c144ce24425dc7a13b96a70fa",)*5),
    "ce74cea8c56d1b38ed7b30572a376e2867e0984c4bce8dd344d46cec3a2a3e37": (
        "c4333fe959fd478f753e6692c4e0202b1fa74f4a955d6f84fbb7813e3c426b33",
        ("c4333fe959fd478f753e6692c4e0202b1fa74f4a955d6f84fbb7813e3c426b33",)*5),
    "1c95c433cba47e4ead7719871c3875fc83c02e728efca665026eb4d2c9fdb45e": (
        "6d3916024685452d3170a48fe376f29f480c4fa488096efa64f684304a1d9322",
        ("6d3916024685452d3170a48fe376f29f480c4fa488096efa64f684304a1d9322",)*5),
}
STATES = ("improved","worsened","ambiguous","other")


def exact_hash(value,notes):
    require(type(notes) is int and 0<=notes<=200000 and
            (notes==0 and value is None or notes>0 and isinstance(value,str) and SHA.fullmatch(value)),
            "Invalid MIDI hash")


def checked_programs(quality,truth,expected=None):
    require(quality["velocity_truth"]=="not-annotated" and quality["heldout_confirmed"] is False,
            "Expected unknown-velocity recorded annotation")
    engine=quality["native"]
    total=counts(engine["program_metrics"],truth)
    rows=engine["pitched_by_program"]
    require(isinstance(rows,list) and len(rows)<=128,"Invalid per-program rows")
    result={}
    for row in rows:
        program=row["program"]
        require(type(program) is int and 0<=program<128 and program not in result
                and row["velocity_mae"] is None,"Invalid instrument receipt")
        result[program]=counts(row,row["reference"])
    pitched=combine(list(result.values()))
    require(pitched[0]==total[0] and pitched[2]==total[2] and pitched[1]<=total[1],
            "Program totals do not balance")
    actual={p:t+fn for p,(t,fp,fn) in result.items() if t+fn}
    require(sum(actual.values())==truth and len(actual)>=2,"Invalid annotated instrument coverage")
    if expected is not None:
        require(actual==expected,"Variant changed reference instruments")
    return total,result,actual,total[1]-pitched[1]


def transitions(q,baseline,variant,upstream_base,upstream_variant,truth,original):
    require(type(q["identity_exact"]) is bool and type(q["accepted"]) is bool,
            "Invalid gate state")
    if not q["identity_exact"]:
        require(not q["accepted"],"Identity failure accepted")
        return None,["musical_identity_changed"]
    reasons=[]
    result={}
    for label,before,after,expected in (
        ("annotation",baseline,variant,truth),("upstream",upstream_base,upstream_variant,original)):
        a=q[label]
        require(a["identity_exact"] is True and a["drum_events_exact"] is True
                and counts(a["before_program_parity"],expected)==before
                and counts(a["after_program_parity"],expected)==after,"Inconsistent candidate receipt")
        row={k:a[k] for k in (*STATES,"changed_notes")}
        require(all(type(n) is int and n>=0 for n in row.values())
                and sum(row[k] for k in STATES)>=row["changed_notes"]
                and sum(row[k] for k in STATES)<=before[0]+before[1]
                and row["changed_notes"]<=before[0]+before[1],
                "Invalid transition counters")
        for k in ("worsened","ambiguous","other"):
            if row[k]:
                reasons.append(label+"_"+k)
        if not q[label+"_nonregression"]:
            reasons.append(label+"_nonregression_failed")
        result[label]=row
    require(result["annotation"]["changed_notes"]==result["upstream"]["changed_notes"],
            "Changed-note counts disagree")
    partition=q["annotation_partition"]
    if not partition["complete"]:
        reasons.append("incomplete_annotation_partition")
    if not q["exact_annotation_partition"]:
        reasons.append("annotation_partition_not_exact")
    full_f1=q["upstream"]["after_program_parity"]["onset_f1"]
    require(type(full_f1) in (int,float) and math.isfinite(full_f1)
            and abs(full_f1-metrics(upstream_variant)["onset_f1"])<=1e-12
            and all(type(q[k]) is bool for k in ("exact_annotation_partition",
                   "annotation_nonregression","upstream_nonregression")),"Invalid gate metrics")
    if full_f1<.90:
        reasons.append("upstream_full_gm_below_gate")
    require(q["accepted"]==(
        q["exact_annotation_partition"] and q["annotation_nonregression"]
        and q["upstream_nonregression"] and full_f1>=.90),
        "Candidate gate contradicts component gates")
    return result,reasons


def review(evaluations):
    require(1<=len(evaluations)<=8,"Invalid evaluation count")
    records=[]
    seen=set()
    native_builds=set()
    failed=[]
    for e in evaluations:
        require(e["schema"]=="pianino-dettato-long-evaluation-v1"
                and e["model_lock_sha256"]==LOCK and e["original_source_commit"]==SOURCE
                and isinstance(e["native_sha256"],str) and SHA.fullmatch(e["native_sha256"])
                and e["partition_replay_requested"] is True,"Wrong evaluation identity")
        native_builds.add(e["native_sha256"])
        require(isinstance(e["results"],list) and 1<=len(e["results"])<=64,"Invalid evaluation rows")
        for r in e["results"]:
            source=r["source_sha256"]
            require(isinstance(source,str) and SHA.fullmatch(source) and source not in seen
                    and r["kind"]=="recorded" and 16<r["source_seconds"]<=128,"Invalid or duplicate source")
            seen.add(source)
            if r["measured"] is not True:
                failed.append(r["case"])
            records.append(r)
        if all(r["measured"] is True for r in e["results"]):
            require(e["partition_replay_complete"] is True,"Incomplete evaluation replay")
    require(len(records)<=64,"Too many real records")
    if failed:
        return dict(schema="pianino-dettato-policy-audit-v1",complete=False,
                    missing_cases=sorted(failed),policies=[],promoted=False,release_accepted=False)
    policies=defaultdict(list)
    for r in records:
        source=r["source_sha256"]
        truth=r["native_truth"]["reference"]
        quality=r["source_instrument_quality"]
        require(quality["dataset"] in ("musicnet","urmp"),"Wrong real dataset")
        base,bp,expected,base_drums=checked_programs(quality,truth)
        original=r["reference_truth"]["predicted"]
        upstream_base=counts(r["parity_program"],original)
        require(base[0]+base[1]==upstream_base[0]+upstream_base[1],"Baseline predictions differ")
        exact_hash(r["midi_sha256"],base[0]+base[1])
        replay=r["partition_replay"]
        require(replay["schema"]=="pianino-dettato-partition-replay-v2" and replay["complete"] is True
                and tuple(v["min_notes"] for v in replay["variants"])==REPLAY_MIN_NOTES,
                "Wrong fixed replay policies")
        for pos,v in enumerate(replay["variants"]):
            minimum=v["min_notes"]
            policy="distinct-evidence-v1" if minimum==30 else "fixed-minimum"
            require(v["policy"]==policy and v["shared_neural_predictions"] is True
                    and v["production_default_changed"] is False,"Unexpected replay policy")
            require(v["source_instrument_quality"]["dataset"]==quality["dataset"],"Replay dataset changed")
            after,ap,_,drums=checked_programs(v["source_instrument_quality"],truth,expected)
            require(counts(v["source_program"],truth)==after and v["notes"]==after[0]+after[1],
                    "Strict variant metrics differ")
            up=counts(v["upstream_program"],original)
            pitch=counts(v["source_pitch"],truth)
            require(up[0]+up[1]==pitch[0]+pitch[1]==v["notes"],"Variant predictions differ")
            exact_hash(v["midi_sha256"],v["notes"])
            changes,reasons=transitions(v["quality"],base,after,upstream_base,up,truth,original)
            known=KNOWN.get(source)
            programs=[]
            for program in sorted(set(bp)|set(ap)):
                before=metrics(bp.get(program,(0,0,0)))
                current=metrics(ap.get(program,(0,0,0)))
                programs.append(dict(program=program,before=before,after=current,
                                     delta_f1=current["onset_f1"]-before["onset_f1"]))
            policies[minimum].append(dict(case=r["case"],dataset=quality["dataset"],source_sha256=source,
                before=metrics(base),after=metrics(after),upstream_before=metrics(upstream_base),
                upstream_after=metrics(up),programs=programs,baseline_false_drums=base_drums,
                candidate_false_drums=drums,changes=changes,gate_reasons=reasons,
                accepted=v["quality"]["accepted"],identity_exact=v["quality"]["identity_exact"],
                unchanged=r["midi_sha256"]==v["midi_sha256"],
                historical_midi_exact=None if known is None else
                    r["midi_sha256"]==known[0] and v["midi_sha256"]==known[1][pos]))
    result=[]
    for minimum,rows in sorted(policies.items()):
        programs=defaultdict(lambda:[[],[]])
        for r in rows:
            for p in r["programs"]:
                programs[p["program"]][0].append(counts(p["before"],p["before"]["reference"]))
                programs[p["program"]][1].append(counts(p["after"],p["after"]["reference"]))
        merged=[]
        for p,(a,b) in sorted(programs.items()):
            before,after=metrics(combine(a)),metrics(combine(b))
            merged.append(dict(program=p,before=before,after=after,delta_f1=after["onset_f1"]-before["onset_f1"]))
        result.append(dict(min_notes=minimum,recordings=len(rows),per_recording=rows,per_program=merged,
            worsened_recordings=sorted(r["case"] for r in rows if r["after"]["onset_f1"]<r["before"]["onset_f1"]),
            changed_instrument_regressions=[dict(case=r["case"],program=p["program"],delta_f1=p["delta_f1"])
                for r in rows for p in r["programs"] if p["delta_f1"]<0],
            candidate_gate_all=all(r["accepted"] for r in rows)))
    return dict(schema="pianino-dettato-policy-audit-v1",complete=True,
                recordings=len(records),native_builds=sorted(native_builds),
                mixed_builds=len(native_builds)>1,policies=result,
                heldout_confirmed=False,promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--evaluation",type=Path,action="append",required=True)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    report=review([read(path) for path in a.evaluation])
    with a.output.open("x",encoding="utf-8") as f:
        json.dump(report,f,indent=2,allow_nan=False,sort_keys=True)
        f.write("\n")
    print("M1_DETTATO_POLICY_AUDIT",report["complete"],flush=True)
    if not report["complete"]:
        raise SystemExit(2)


if __name__=="__main__":
    main()
