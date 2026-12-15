"""Original-weight Dettato exact source MIDI half-tick boundary risk.

Three real pinned MusicNet original WAV/CSV excerpts and original model
weights. Research-only historical-log policy; compare every new source,
MIDI SHA, parsed GM score and per-stage fingerprint to the immutable
previous *same-host* original-weight results (two different prior commits).
Only seven-bin per-program aggregate timing counts survive; no raw note
timing, model maps, MIDI or audio in retained artifacts.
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
from dettato_cross_platform import valid_sha
from dettato_eval import LOCK, digest, verify_models
from dettato_frontend_extension import (FIXED, TRUTH, proof,
                                        validate_build, process_ok)
from dettato_frontend_inference_study import (
    HISTORICAL_POLICY, checked as checked_old, decode_host,
)
from dettato_historical_expanded import (
    PREVIOUS, PREVIOUS_2628, NEW, checked_platform as checked_expanded,
    checked_source_proofs,
)
from dettato_musicnet_verified import bounded_read
from dettato_recording_summary import read, require
from dettato_tuning_recordings import source_corpus
from dettato_t18_research_ledger import EXPANDED_COMMIT

SCHEMA="pianino-dettato-original-tick-risk-platform-v1"
REVIEW_SCHEMA="pianino-dettato-original-tick-risk-review-v1"
HOST_SCHEMA="pianino-dettato-frontend-inference-tick-v2"
RISK_SCHEMA="pianino-dettato-original-tick-risk-v1"
CAPABILITY=("PIANINO_TICK_RISK_V1;policy=historical-log;writer=unchanged;"
            "source=original;notes=aggregate;dispatch=none;checkpoint=none;writes=none")
CASES=(PREVIOUS_2628,)+NEW
GROUPS=("all","gm42","other_melodic","drums")
BINS=("onset_half_tick_bins","offset_half_tick_bins")
FLIPS=("onset_one_ulp_tick_flip","offset_one_ulp_tick_flip")
EDGES=[0.,1e-12,1e-10,1e-8,1e-6,1e-4]
PLATFORM_FIELDS=("source_sha256","reference_commit","midi_historical_exact",
                 "previous_strict_quality_nonregression","tick_risk","result")


def study_checked(study,n):
    require(type(study) is dict and
            set(study)=={"schema","tick_rate","diagnostic_edges_ticks","groups",
                         "original_notes_unchanged","raw_note_times_retained",
                         "midi_rewritten","thresholds_modified",
                         "production_activation","promotion_allowed"}
            and study["schema"]==RISK_SCHEMA and study["tick_rate"]==9600
            and study["diagnostic_edges_ticks"]==EDGES
            and study["original_notes_unchanged"] is True
            and all(study[k] is False for k in
                    ("raw_note_times_retained","midi_rewritten",
                     "thresholds_modified","production_activation",
                     "promotion_allowed")),
            "Invalid original note timing study or relaxed MIDI gate")
    rows=study["groups"]
    require(type(rows) is list and len(rows)==4 and
            [x["scope"] for x in rows]==list(GROUPS),
            "Missing exact original note timing group")
    for group in rows:
        require(type(group) is dict and
                set(group)=={"scope","notes",*BINS,*FLIPS}
                and type(group["notes"]) is int and group["notes"]>=0,
                "Invalid original-program note census")
        for key in BINS:
            vals=group[key]
            require(type(vals) is list and len(vals)==7
                    and all(type(x) is int and x>=0 for x in vals)
                    and sum(vals)==group["notes"],
                    "Missing or negative original half-tick histogram")
        for key in FLIPS:
            require(type(group[key]) is int
                    and 0<=group[key]<=group["notes"]
                    and group[key]<=sum(group[("onset_half_tick_bins"
                        if key.startswith("onset") else "offset_half_tick_bins")][:4]),
                    "One-ULP change claimed far from an actual half-tick")
    require(rows[0]["notes"]==n==
            sum(row["notes"] for row in rows[1:]),
            "Original MIDI program partitions do not reconcile")
    for key in (*BINS,*FLIPS):
        for k in range(7) if key in BINS else (None,):
            total=(sum(row[key][k] for row in rows[1:])
                   if key in BINS else sum(row[key] for row in rows[1:]))
            all_value=rows[0][key][k] if key in BINS else rows[0][key]
            require(total==all_value,
                    "A research-only original program risk counter was forged")
    return {row["scope"]:row for row in rows}


def old_rows(expanded, old_2628, platform):
    rows=checked_expanded(expanded,platform)
    previous=checked_old(old_2628,platform,HISTORICAL_POLICY)
    require(PREVIOUS_2628 in previous
            and previous[PREVIOUS_2628]["candidate_historical_exact"] is True
            and previous[PREVIOUS_2628]["source_sha256"]==FIXED[PREVIOUS_2628][0],
            "2628 original-weight historical result not independently pinned")
    return {**previous,**rows}


def validate_same_host(result,previous,name,platform):
    previous_note=previous["policies"][HISTORICAL_POLICY]
    validate_build(result,name,HISTORICAL_POLICY,platform)
    require(result["midi_sha256"]==previous_note["midi_sha256"]
            and result["midi_fingerprints"]==previous_note["midi_fingerprints"]
            and result["quality"]==previous_note["quality"]
            and result["trace"]==previous_note["trace"]
            and result["stitched"]==previous_note["stitched"]
            and result["notes"]==previous_note["notes"]
            and result["rate"]==previous_note["rate"]
            and result["frames"]==previous_note["frames"],
            "New note-risk collector modified immutable original MIDI or GM score: "+name)
    return result


def decode_tick(stdout,case):
    require(type(stdout) is str and len(stdout)<=34*1024*1024,
            "Invalid bounded original-weight research transport")
    data=json.loads(stdout)
    require(data["schema"]==HOST_SCHEMA
            and data["policy"]==HISTORICAL_POLICY
            and "tick_risk" in data,
            "Research host failed to activate explicit original MIDI risk mode")
    study=data.pop("tick_risk")
    data["schema"]="pianino-dettato-frontend-inference-v1"
    row,clock=decode_host(json.dumps(data,allow_nan=False),case,HISTORICAL_POLICY,FIXED)
    study_checked(study,row["notes"])
    return row,study,clock


def checked_report(report,expanded,old_2628,platform):
    require(type(report) is dict and report["schema"]==SCHEMA
            and report["platform"]==platform and len(report["commit"])==40
            and valid_sha(report["host_sha256"])
            and report["model_lock_sha256"]==LOCK
            and report["corpus_sha256"]==PRIOR_CORPUS
            and report["reference_commits"]==dict(
                previous_2628=PREVIOUS,extended_2382_2416=EXPANDED_COMMIT)
            and report["complete"] is True
            and report["original_weight_inference_performed"] is True
            and all(report[k] is False for k in
                    ("raw_midi_retained","raw_audio_retained","raw_note_times_retained",
                     "thresholds_modified","model_math_changed",
                     "production_dispatch_changed","promoted","release_accepted")),
            "Wrong source/host/production scope for original half-tick risk")
    old=old_rows(expanded,old_2628,platform)
    rows=report["results"]
    require(type(rows) is list and [r["case"] for r in rows]==list(CASES),
            "Incomplete original three-recording audit")
    for item in rows:
        require(type(item) is dict and
                set(item)=={"case",*PLATFORM_FIELDS}
                and item["source_sha256"]==FIXED[item["case"]][0]
                and item["reference_commit"]==(
                    PREVIOUS if item["case"]==PREVIOUS_2628 else EXPANDED_COMMIT)
                and item["midi_historical_exact"] is (
                    item["result"]["midi_sha256"]==FIXED[item["case"]][3])
                and item["previous_strict_quality_nonregression"]
                    is old[item["case"]]["quality_nonregression"],
                "Original source, matched code reference or same-host quality gate changed")
        validate_same_host(item["result"],old[item["case"]],item["case"],platform)
        study_checked(item["tick_risk"],item["result"]["notes"])
    return {x["case"]:x for x in rows}


def run(host,work,prior_expanded,prior_2628,output,commit,routing=False):
    require(not output.exists() and len(commit)==40
            and all(c in "0123456789abcdef" for c in commit),
            "Missing exact new source commit or previous research overwritten")
    platform="windows" if sys.platform=="win32" else "linux"
    require((prior_expanded/"commit.txt").read_text(encoding="utf-8-sig").strip()==EXPANDED_COMMIT
            and (prior_2628/"commit.txt").read_text(encoding="utf-8-sig").strip()==PREVIOUS,
            "Prior controls are not the exact completed original-weight sources")
    expanded,expanded_sha=bounded_read(prior_expanded/"expanded.json")
    previous,previous_sha=bounded_read(prior_2628/"inference.json")
    old=old_rows(expanded,previous,platform)
    source,_=proof(prior_expanded)
    require(source["corpus_json_sha256"]==PRIOR_CORPUS
            and digest(work/"evidence"/"corpus.json")==PRIOR_CORPUS,
            "Reused source, PCM clock or MusicNet corpus modified")
    cases={x["id"]:x for x in source_corpus(work)}
    require(set(cases)==set(FIXED),"Missing original pinned source recording")
    models=verify_models(work/"models")
    exe=digest(host)
    capability=subprocess.run([str(host),"--tick-risk-capability"],
                              capture_output=True,text=True,timeout=30)
    require(capability.returncode==0 and capability.stdout.strip()==CAPABILITY,
            "Research-only MIDI risk capability absent")
    observations=[]
    routes=dict(commit=commit,platform=platform,cases={})
    mode="--historical-log-route" if routing else "--historical-log-tick"
    with tempfile.TemporaryDirectory(prefix="pianino-original-tick-") as tmp:
        for name in CASES:
            case=cases[name]
            wav=work/"corpus"/case["file"]
            source_sha,rate,frames,_=FIXED[name]
            require(case["source_sha256"]==source_sha and digest(wav)==source_sha
                    and case["rate"]==rate and case["seconds"]==frames/rate
                    and len(case["truth"])==TRUTH[name],
                    "Original WAV, annotation or clock differs from pinned control")
            proc,stdout=measured_host(
                [host,mode,work/"models",wav],
                Path(tmp),name+"-tick",1200,environment())
            require(process_ok(proc,platform),"Incomplete original-weight research process")
            if routing:
                transport=json.loads(stdout)
                routes["cases"][name]=transport.pop("routing")
                stdout=json.dumps(transport,allow_nan=False)
            row,study,_=decode_tick(stdout,case)
            row["process"]=proc
            validate_same_host(row,old[name],name,platform)
            require(digest(wav)==source_sha,"Original source WAV changed during inference")
            observations.append(dict(
                case=name,source_sha256=source_sha,
                reference_commit=PREVIOUS if name==PREVIOUS_2628 else EXPANDED_COMMIT,
                midi_historical_exact=row["midi_sha256"]==FIXED[name][3],
                previous_strict_quality_nonregression=old[name]["quality_nonregression"],
                tick_risk=study,result=row))
            print("M1_REAL_TICK_RISK_CASE",json.dumps(dict(
                case=name,platform=platform,notes=row["notes"],
                original_midi_exact=True,
                gm42_notes=study["groups"][1]["notes"],
                gm42_onset_flip=study["groups"][1]["onset_one_ulp_tick_flip"],
                gm42_offset_flip=study["groups"][1]["offset_one_ulp_tick_flip"]),
                allow_nan=False),flush=True)
    require(digest(host)==exe and verify_models(work/"models")==models
            and digest(work/"evidence"/"corpus.json")==PRIOR_CORPUS
            and digest(prior_expanded/"expanded.json")==expanded_sha
            and digest(prior_2628/"inference.json")==previous_sha,
            "Original source/model/host or prior reference changed after measurements")
    report=dict(schema=SCHEMA,commit=commit,platform=platform,
                host_sha256=exe,model_lock_sha256=LOCK,corpus_sha256=PRIOR_CORPUS,
                reference_commits=dict(previous_2628=PREVIOUS,
                                        extended_2382_2416=EXPANDED_COMMIT),
                complete=True,original_weight_inference_performed=True,
                results=observations,raw_midi_retained=False,raw_audio_retained=False,
                raw_note_times_retained=False,thresholds_modified=False,
                model_math_changed=False,production_dispatch_changed=False,
                promoted=False,release_accepted=False)
    checked_report(report,expanded,previous,platform)
    if routing:
        import dettato_routes
        dettato_routes.checked(routes,report)
        write_json(output.with_name("routes.json"),routes)
    write_json(output,report)


def review(linux,windows,old_expanded_l,old_expanded_w,old_2628_l,old_2628_w):
    require(linux["commit"]==windows["commit"]
            and linux["corpus_sha256"]==windows["corpus_sha256"]==PRIOR_CORPUS
            and linux["model_lock_sha256"]==windows["model_lock_sha256"]==LOCK,
            "Not the same source, model and corpus experiment")
    a=checked_report(linux,old_expanded_l,old_2628_l,"linux")
    b=checked_report(windows,old_expanded_w,old_2628_w,"windows")
    result=[]
    for name in CASES:
        x,y=a[name],b[name]
        exact=x["result"]["midi_sha256"]==y["result"]["midi_sha256"]
        require(exact is (name!=NEW[0]),"Pinned original-weight historical MIDI status changed")
        if exact:
            require(x["result"]["midi_fingerprints"]==y["result"]["midi_fingerprints"]
                    and x["result"]["quality"]==y["result"]["quality"],
                    "Identical historical MIDI bytes but different score or routing")
        groups=[]
        for left,right in zip(x["tick_risk"]["groups"],y["tick_risk"]["groups"]):
            require(left["scope"]==right["scope"],"Changed original GM program scope")
            groups.append(dict(
                scope=left["scope"],notes_equal=left["notes"]==right["notes"],
                linux_note_count=left["notes"],windows_note_count=right["notes"],
                onset_bins_equal=left["onset_half_tick_bins"]==right["onset_half_tick_bins"],
                offset_bins_equal=left["offset_half_tick_bins"]==right["offset_half_tick_bins"],
                onset_one_ulp_flip_linux=left["onset_one_ulp_tick_flip"],
                onset_one_ulp_flip_windows=right["onset_one_ulp_tick_flip"],
                offset_one_ulp_flip_linux=left["offset_one_ulp_tick_flip"],
                offset_one_ulp_flip_windows=right["offset_one_ulp_tick_flip"]))
        strict_linux=x["previous_strict_quality_nonregression"]
        strict_windows=y["previous_strict_quality_nonregression"]
        require((strict_windows is False)==(name in (PREVIOUS_2628,NEW[0])),
                "Measured strict original Windows quality rejection no longer binding")
        result.append(dict(case=name,original_source_sha256=FIXED[name][0],
            source_reference_commit=x["reference_commit"],
            historical_candidate_cross_os_midi_exact=exact,
            historical_midi_pinned_linux=x["midi_historical_exact"],
            historical_midi_pinned_windows=y["midi_historical_exact"],
            original_windows_strict_quality_nonregression=strict_windows,
            original_linux_strict_quality_nonregression=strict_linux,
            original_same_host_midi_and_gm_reproduced=True,
            note_groups=groups,root_cause_proven=False))
    return dict(schema=REVIEW_SCHEMA,commit=linux["commit"],cases=result,
                complete_same_commit_candidate_risk_observation=True,
                historical_midi_exact_all_three=False,
                strict_original_quality_accepted=False,
                all_original_musicnet_same_commit_strict_gate=False,
                original_model_and_source_checksums_pinned=True,
                original_stitched_time_one_ulp_risk_diagnostic_only=True,
                original_weight_inference_performed=True,
                raw_notes_or_midi_retained=False,thresholds_modified=False,
                model_math_changed=False,experimental_tuning_activated=False,
                production_dispatch_changed=False,root_cause_proven=False,
                heldout_confirmed=False,full_T18_accepted=False,
                promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="action",required=True)
    runner=sub.add_parser("run")
    for field in ("host","work","prior-expanded","prior-2628","output"):
        runner.add_argument("--"+field,type=Path,required=True)
    runner.add_argument("--commit",required=True)
    audit=sub.add_parser("review")
    for field in ("linux","windows","prior-expanded-linux","prior-expanded-windows",
                  "prior-2628-linux","prior-2628-windows","output"):
        audit.add_argument("--"+field,type=Path,required=True)
    audit.add_argument("--commit",required=True)
    for command in (runner,audit):
        command.add_argument("--routing",action="store_true")
    args=p.parse_args()
    require(not args.output.exists(),"No overwriting previous original weight tick evidence")
    if args.action=="run":
        run(args.host.resolve(strict=True),args.work.resolve(strict=True),
            args.prior_expanded.resolve(strict=True),
            args.prior_2628.resolve(strict=True),
            args.output,args.commit,args.routing)
        return
    for folder in (args.linux,args.windows):
        require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip()==args.commit,
                "Wrong same source commit on cross-OS risk study")
    for folder, expected in (
        (args.prior_expanded_linux, EXPANDED_COMMIT),
        (args.prior_expanded_windows, EXPANDED_COMMIT),
        (args.prior_2628_linux, PREVIOUS),
        (args.prior_2628_windows, PREVIOUS),
    ):
        require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip()==expected,
                "Changed immutable original-weight reference commit")
    prior_l,prior_w=(read(folder/"expanded.json") for folder in
                     (args.prior_expanded_linux,args.prior_expanded_windows))
    source_proof=checked_source_proofs(
        args.prior_expanded_linux,args.prior_expanded_windows,prior_l,prior_w)
    require(source_proof["cross_os_original_source_proof_exact"] is True,
            "Original audio/CSV source proof differs across OS")
    platforms=[read(folder/"tick-risk.json") for folder in (args.linux,args.windows)]
    require(all(x["commit"]==args.commit for x in platforms),"Unexpected candidate commit")
    result=review(*platforms,
                  prior_l,prior_w,
                  read(args.prior_2628_linux/"inference.json"),
                  read(args.prior_2628_windows/"inference.json"))
    if args.routing:
        import dettato_routes
        route_review=dettato_routes.review(read(args.linux/"routes.json"),
                                           read(args.windows/"routes.json"),*platforms)
        write_json(args.output.with_name("original-route-review.json"),route_review)
        for item in route_review["cases"]:
            print("M1_GROUPER_ROUTE",json.dumps(item,allow_nan=False),flush=True)
    write_json(args.output,result)
    print("M1_ORIGINAL_TICK_RISK_REVIEW",json.dumps(
        {k:v for k,v in result.items() if k!="cases"},allow_nan=False),flush=True)
    for row in result["cases"]:
        print("M1_ORIGINAL_TICK_RISK_CASE",json.dumps(dict(
            case=row["case"],historical_midi_exact=row["historical_candidate_cross_os_midi_exact"],
            strict_windows_quality=row["original_windows_strict_quality_nonregression"],
            gm42=next(x for x in row["note_groups"] if x["scope"]=="gm42")),
            allow_nan=False),flush=True)


if __name__=="__main__":
    main()
