"""Extend the measured Dettato frontend candidate without repeating its controls.

The two hybrid policies run on the original 2628 excerpt; the measured
native and combined-portable receipts from d6350d6 remain reference only.
Two additional, already pinned recordings receive fresh same-host A/B.
No result can replace the historical MIDI pin or authorize activation.
"""
import argparse
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile

from dettato_build_comparison import environment, measured_host
from dettato_corpus import write_json
from dettato_cross_os_proof import PRIOR_CORPUS
from dettato_cross_platform import REAL_CASE, valid_sha
from dettato_eval import LOCK, digest, verify_models
from dettato_frontend_inference_study import (
    FIXED as CONTROL, checked as checked_control, check_fingerprints,
    decode_host, identity_except_offset, offset_delta, quality_nonregression,
    validate_quality, validate_trace,
)
from dettato_musicnet_verified import bounded_read
from dettato_numeric_review import COMMIT
from dettato_policy_audit import KNOWN
from dettato_recording_summary import read, require

BASELINE_COMMIT = "d6350d62b939c5e7fefef1b70054f86f698db2b0"
ADDITIONAL = {
    "musicnet-2382-10206-1244126": (
        "a14340b3a3c055780af1867ec7756f48b569791b1713190d97223b0679dfda08",
        44100, 1244126 - 10206, 455),
    "musicnet-2416-10206-1242078": (
        "ce74cea8c56d1b38ed7b30572a376e2867e0984c4bce8dd344d46cec3a2a3e37",
        44100, 1242078 - 10206, 295),
}
FIXED = {name: (source, rate, frames, KNOWN[source][0])
         for name, (source, rate, frames, _) in ADDITIONAL.items()}
FIXED[REAL_CASE] = CONTROL[REAL_CASE]
TRUTH = {name: row[3] for name, row in ADDITIONAL.items()}
TRUTH[REAL_CASE] = 408
HYBRIDS = ("lane-only", "grouper-only")
SCHEDULE = {REAL_CASE: HYBRIDS, **{name: ("native", "portable") for name in ADDITIONAL}}
STAGE_FIELDS = ("count", "lineage", "onsets", "offsets", "confidence")


def proof(folder):
    data, checksum = bounded_read(folder / "source-proof.json")
    require(data["schema"] == "pianino-dettato-cross-os-source-proof-v1"
            and data["corpus_json_sha256"] == PRIOR_CORPUS
            and data["all_proof_fields_equal"] is True
            and data["original_pairs_and_pcm_reverified"] is True
            and data["heldout_confirmed"] is False
            and data["release_accepted"] is False, "Wrong verified source proof")
    return data, checksum


def prior(folder, platform, current_proof):
    require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip()==BASELINE_COMMIT,
            "Wrong completed baseline commit")
    source, source_sha = proof(folder)
    require(source==current_proof, "Source proof differs from the completed control")
    report, checksum = bounded_read(folder/"inference.json")
    rows = checked_control(report, platform)
    real = rows[REAL_CASE]
    require(real["native_reproduced"] is True
            and real["identity_except_offset"] is True
            and real["quality_nonregression"] is True
            and real["portable_historical_exact"] is False,
            "The previous control does not reproduce the observed boundary")
    return real, checksum, source_sha


def truth_identity(q):
    # A predicted-only instrument must not be interpreted as a different
    # annotation. Reference counts are compared independently of predictions.
    return (q["pitch"]["reference"], q["program"]["reference"],
            [(r["drum"],r["program"],r["metrics"]["reference"])
             for r in q["per_program"] if r["metrics"]["reference"]])


def trace_differences(a,b):
    require(len(a["trace"])==len(b["trace"]), "Different context counts")
    rows=[]
    for x,y in zip(a["trace"],b["trace"]):
        require((x["segment"],x["phase"])==(y["segment"],y["phase"]),
                "Different trace geometry")
        rows.append(dict(segment=x["segment"],phase=x["phase"],
                         differing=[k for k in STAGE_FIELDS if x[k]!=y[k]]))
    return rows


def compare_pair(a,b):
    require(truth_identity(a["quality"])==truth_identity(b["quality"]),
            "The annotation changed between policies")
    same_midi=a["midi_sha256"]==b["midi_sha256"]
    if same_midi:
        require(a["midi_fingerprints"]==b["midi_fingerprints"],
                "Identical MIDI bytes have contradictory projections")
    trace=trace_differences(a,b)
    return dict(midi_exact=same_midi,
                identity_except_offset=identity_except_offset(a["midi_fingerprints"],
                                                             b["midi_fingerprints"]),
                quality_nonregression=quality_nonregression(a["quality"],b["quality"]),
                trace=trace,stitched_differing=[k for k in a["stitched"]
                                              if a["stitched"][k]!=b["stitched"][k]])


def hybrid_result(native,portable,hybrid,policy):
    # Before Grouper, LaneNet and Evidence should correspond to the
    # selected LaneNet path. These are prior-commit diagnostic references,
    # not a substitute for a new same-commit acceptance measurement.
    require(policy in HYBRIDS,"Unknown hybrid")
    own=compare_pair(native,hybrid)
    other=compare_pair(portable,hybrid)
    upstream=other if policy=="lane-only" else own
    return dict(matches_prior_native=own["midi_exact"],
                matches_prior_portable=other["midi_exact"],
                identity_except_offset_vs_prior_native=own["identity_except_offset"],
                quality_nonregression_vs_prior_native=own["quality_nonregression"],
                upstream_matches_selected_prior=all(not r["differing"] for r in upstream["trace"]
                                                     if r["phase"]!="grouper_input"),
                trace_vs_prior_native=own["trace"],
                trace_vs_prior_portable=other["trace"],
                stitched_vs_prior_native=own["stitched_differing"])


def process_ok(proc,platform):
    metric="windows-peak-working-set" if platform=="windows" else "linux-gnu-time-max-rss"
    require(type(proc["exit_code"]) is int and proc["exit_code"]==0
            and proc["timeout"] is False and type(proc["wall_seconds"]) in (float,int)
            and math.isfinite(proc["wall_seconds"]) and proc["wall_seconds"]>0
            and type(proc["peak_rss_kib"]) is int and proc["peak_rss_kib"]>0
            and proc.get("peak_memory_metric")==metric
            and type(proc.get("peak_memory_final_read")) is bool,
            "Invalid isolated process measurement")
    return proc["peak_memory_final_read"]


def validate_build(row,case,policy,platform):
    _,rate,frames,_=FIXED[case]
    require(row["schema"]=="pianino-dettato-frontend-inference-v1"
            and row["policy"]==policy and row["rate"]==rate and row["frames"]==frames
            and row["dense_kernel"]=="wide" and valid_sha(row["midi_sha256"])
            and all(row[k] is False for k in ("checkpoint","writes","activation"))
            and "midi_hex" not in row,"Wrong bounded research receipt")
    validate_trace(row,frames,rate)
    check_fingerprints(row["midi_fingerprints"],row["notes"],frames,rate)
    validate_quality(row["quality"],row["notes"],True)
    require(row["quality"]["pitch"]["reference"]==TRUTH[case],"Wrong annotated source")
    process_ok(row["process"],platform)


def check_delta(delta,a,b):
    f,g=a["midi_fingerprints"],b["midi_fingerprints"]
    identity=identity_except_offset(f,g)
    if delta is None:
        require(not identity,"Missing comparable offset multiset")
        return
    keys={"notes","changed_offsets","max_abs_ticks","sum_abs_ticks","ambiguous_identity_groups"}
    require(set(delta)==keys and all(type(x) is int and x>=0 for x in delta.values())
            and delta["notes"]==f["notes"]==g["notes"]
            and delta["changed_offsets"]<=delta["notes"]
            and delta["ambiguous_identity_groups"]<=delta["notes"]//2
            and delta["max_abs_ticks"]<=delta["sum_abs_ticks"]
            and delta["sum_abs_ticks"]<=delta["changed_offsets"]*delta["max_abs_ticks"]
            and (delta["sum_abs_ticks"]==0)==(delta["changed_offsets"]==0),
            "Invalid offset multiset aggregate")
    if a["midi_sha256"]==b["midi_sha256"]:
        require(delta["changed_offsets"]==0,"Identical MIDI cannot have changed offsets")


def measure(host,models,case,work,evidence,platform):
    name=case["id"]
    source,rate,frames,historical=FIXED[name]
    wav=work/"corpus"/case["file"]
    require(case["source_sha256"]==source and digest(wav)==source
            and case["rate"]==rate and case["seconds"]==frames/rate
            and len(case["truth"])==TRUTH[name] and case["velocity_truth"]=="not-annotated",
            "Wrong pinned recording or annotation")
    policies=SCHEDULE[name]
    # Alternate the order for the independent new recordings.
    order=policies[::-1] if name.startswith("musicnet-2416-") else policies
    builds={}
    clocks={}
    for policy in order:
        proc,stdout=measured_host([host,"--"+policy,models,wav],evidence,
                                 name+"-"+policy,1200,environment())
        process_ok(proc,platform)
        row,clock=decode_host(stdout,case,policy,FIXED)
        row["process"]=proc
        validate_build(row,name,policy,platform)
        builds[policy]=row
        clocks[policy]=clock
        require(digest(wav)==source,"Source changed during inference")
    delta=None if name==REAL_CASE else offset_delta(clocks["native"],clocks["portable"])
    result=dict(case=name,source_sha256=source,policies=builds,offset_delta=delta)
    print("M1_FRONTEND_EXTENSION_CASE",json.dumps(dict(case=name,
          midi={k:v["midi_sha256"] for k,v in builds.items()},
          historical={k:v["midi_sha256"]==historical for k,v in builds.items()},
          offset_delta=delta),allow_nan=False),flush=True)
    return result


def run(host,work,reference,output):
    require(not output.exists(),"Use new extension evidence path")
    platform="windows" if sys.platform=="win32" else "linux"
    source, _=proof(output.parent)
    _, prior_sha, prior_source_sha=prior(reference,platform,source)
    models=work/"models"
    weights=verify_models(models)
    exe=digest(host)
    capability=subprocess.run([str(host),"--research-policies"],capture_output=True,
                              text=True,timeout=30)
    require(capability.returncode==0 and capability.stdout.strip()==
            "PIANINO_FRONTEND_RESEARCH_V2;policies=native,portable,lane-only,grouper-only;dispatch=none;checkpoint=none;writes=none",
            "Wrong explicit research host")
    corpus,checksum=bounded_read(work/"evidence/corpus.json")
    require(checksum==PRIOR_CORPUS and len(corpus)==len(FIXED)
            and {c["id"] for c in corpus}==set(FIXED),"Wrong fixed recording cohort")
    lookup={c["id"]:c for c in corpus}
    with tempfile.TemporaryDirectory(prefix="pn-frontend-extension-") as temp:
        results=[measure(host,models,lookup[name],work,Path(temp),platform)
                 for name in (REAL_CASE,*sorted(ADDITIONAL))]
    require(digest(host)==exe and verify_models(models)==weights
            and digest(work/"evidence/corpus.json")==checksum,"Research inputs changed")
    _, final_sha, final_source_sha=prior(reference,platform,source)
    require((prior_sha,prior_source_sha)==(final_sha,final_source_sha),"Reference evidence changed")
    write_json(output,dict(schema="pianino-dettato-frontend-extension-v1",
        platform=platform,host_sha256=exe,model_lock_sha256=LOCK,corpus_sha256=checksum,
        baseline_commit=BASELINE_COMMIT,baseline_sha256=prior_sha,baseline_source_sha256=prior_source_sha,
        complete=True,results=results,raw_midi_retained=False,
        production_dispatch_changed=False,promoted=False,release_accepted=False))


def checked(report,platform,reference_sha,reference_source_sha):
    require(report["schema"]=="pianino-dettato-frontend-extension-v1"
            and report["platform"]==platform and valid_sha(report["host_sha256"])
            and report["model_lock_sha256"]==LOCK and report["corpus_sha256"]==PRIOR_CORPUS
            and report["baseline_commit"]==BASELINE_COMMIT
            and report["baseline_sha256"]==reference_sha
            and report["baseline_source_sha256"]==reference_source_sha
            and report["complete"] is True and all(report[k] is False for k in
                ("raw_midi_retained","production_dispatch_changed","promoted","release_accepted")),
            "Wrong extension identity or reference binding")
    rows=report["results"]
    require(isinstance(rows,list) and len(rows)==len(FIXED)
            and {r["case"] for r in rows}==set(FIXED),"Incomplete extension cohort")
    for r in rows:
        name=r["case"]
        require(r["source_sha256"]==FIXED[name][0]
                and set(r["policies"])==set(SCHEDULE[name]),"Unexpected source or research policy")
        for policy,row in r["policies"].items():
            validate_build(row,name,policy,platform)
        if name==REAL_CASE:
            require(r["offset_delta"] is None,"Old raw note data was not retained")
        else:
            a,b=(r["policies"][k] for k in ("native","portable"))
            check_delta(r["offset_delta"],a,b)
    return {r["case"]:r for r in rows}


def review(linux,windows,prior_l,prior_w):
    # New hybrid results are from one commit, reference controls are not.
    # This comparison must not become a release or historical-gate waiver.
    hybrids=[]
    for policy in HYBRIDS:
        a,b=(r[REAL_CASE]["policies"][policy] for r in (linux,windows))
        l=hybrid_result(prior_l["policies"]["native"],prior_l["policies"]["portable"],a,policy)
        w=hybrid_result(prior_w["policies"]["native"],prior_w["policies"]["portable"],b,policy)
        cross=compare_pair(a,b)
        historical=a["midi_sha256"]==b["midi_sha256"]==FIXED[REAL_CASE][3]
        further=(historical and cross["midi_exact"] and all(
            r["upstream_matches_selected_prior"]
            and r["quality_nonregression_vs_prior_native"]
            and r["identity_except_offset_vs_prior_native"] for r in (l,w)))
        hybrids.append(dict(policy=policy,linux=l,windows=w,
                            cross_os_midi_exact=cross["midi_exact"],
                            historical_both=historical,cross_os_trace=cross["trace"],
                            requires_fresh_same_commit_controls=True,
                            candidate_for_fresh_validation=further))
    recordings=[]
    for name in sorted(ADDITIONAL):
        rows=[r[name] for r in (linux,windows)]
        a,b=(r["policies"]["portable"] for r in rows)
        cross=compare_pair(a,b)
        local={}
        for platform,r in zip(("linux","windows"),rows):
            native,portable=(r["policies"][k] for k in ("native","portable"))
            pair=compare_pair(native,portable)
            n,p=(x["process"] for x in (native,portable))
            local[platform]=dict(native_historical_exact=native["midi_sha256"]==FIXED[name][3],
                portable_historical_exact=portable["midi_sha256"]==FIXED[name][3],
                identity_except_offset=pair["identity_except_offset"],
                quality_nonregression=pair["quality_nonregression"],
                offset_delta=r["offset_delta"],
                wall_ratio=p["wall_seconds"]/n["wall_seconds"],
                rss_ratio=p["peak_rss_kib"]/n["peak_rss_kib"],
                peak_memory_complete=process_ok(n,platform) and process_ok(p,platform),
                native_quality=native["quality"],portable_quality=portable["quality"])
        recordings.append(dict(case=name,source_sha256=FIXED[name][0],
            candidate_cross_os_exact=cross["midi_exact"],
            cross_os_trace=cross["trace"],cross_os_stitched_differing=cross["stitched_differing"],
            historical_both=all(r["portable_historical_exact"] for r in local.values()),
            quality_nonregression_both=all(r["quality_nonregression"] for r in local.values()),
            platforms=local))
    return dict(schema="pianino-dettato-frontend-extension-review-v1",
        baseline_commit=BASELINE_COMMIT,baseline_controls_reused=True,
        hybrids=hybrids,additional_recordings=recordings,
        additional_cross_os_exact=all(r["candidate_cross_os_exact"] for r in recordings),
        additional_historical_exact=all(r["historical_both"] for r in recordings),
        additional_quality_nonregression=all(r["quality_nonregression_both"] for r in recordings),
        heldout_confirmed=False,historical_gate_changed=False,full_T18_accepted=False,
        automatic_dispatch_changed=False,promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="action",required=True)
    r=sub.add_parser("run")
    for name in ("host","work","reference","output"):
        r.add_argument("--"+name,type=Path,required=True)
    c=sub.add_parser("review")
    for name in ("linux","windows","prior-linux","prior-windows","output"):
        c.add_argument("--"+name,type=Path,required=True)
    c.add_argument("--commit",required=True)
    a=p.parse_args()
    if a.action=="run":
        run(a.host.resolve(strict=True),a.work.resolve(strict=True),a.reference,a.output)
    else:
        require(COMMIT.fullmatch(a.commit),"Invalid expected commit")
        for folder in (a.linux,a.windows):
            require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip()==a.commit,
                    "New measurements use different commits")
        source_l,_=proof(a.linux)
        source_w,_=proof(a.windows)
        require(source_l==source_w,"New OS source proofs differ")
        base_l,sha_l,proof_l=prior(a.prior_linux,"linux",source_l)
        base_w,sha_w,proof_w=prior(a.prior_windows,"windows",source_w)
        linux=checked(read(a.linux/"extension.json"),"linux",sha_l,proof_l)
        windows=checked(read(a.windows/"extension.json"),"windows",sha_w,proof_w)
        result=review(linux,windows,base_l,base_w)
        result["commit"]=a.commit
        write_json(a.output,result)
        # Avoid logging every per-program score; the aggregate artifact
        # retains all of them without individual note or audio data.
        print("M1_FRONTEND_EXTENSION_REVIEW",json.dumps({
            k:v for k,v in result.items() if k!="additional_recordings"},allow_nan=False),flush=True)
        for row in result["additional_recordings"]:
            print("M1_FRONTEND_EXTENSION_RECORDING",json.dumps({
                k:v for k,v in row.items() if k!="platforms"},allow_nan=False),flush=True)


if __name__=="__main__":
    main()
