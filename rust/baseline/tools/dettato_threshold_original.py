"""Opt-in original-weight Dettato threshold-margin survey on original MusicNet.

Exact pinned 2382/2416 Windows/Linux historical-log receipts are reused, not
rerun. Each new research process repeats only the historical-log policy with
read-only map-threshold statistics. Original SMF parser, labels and quality
are checked independently. No WAV, raw probability maps, MIDI or note data
are retained. No release/dispatch/tuning policy can be inferred from bins.
"""
import argparse
import json
import math
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile

from dettato_build_comparison import environment, measured_host
from dettato_corpus import write_json
from dettato_cross_os_proof import PRIOR_CORPUS
from dettato_cross_platform import valid_sha
from dettato_eval import LOCK, digest, verify_models
from dettato_frontend_extension import (FIXED, TRUTH, process_ok, proof, validate_build)
from dettato_frontend_inference_study import (
    HISTORICAL_POLICY, decode_host, LOG_CAPABILITY,
)
from dettato_historical_expanded import (
    NEW, checked_platform as checked_previous, checked_source_proofs,
)
from dettato_musicnet_verified import bounded_read
from dettato_recording_summary import read, require
from dettato_tuning_recordings import source_corpus
from dettato_t18_research_ledger import EXPANDED_COMMIT

SCHEMA="pianino-dettato-original-threshold-platform-v1"
REVIEW="pianino-dettato-original-threshold-cross-os-review-v1"
HOST_SCHEMA="pianino-dettato-frontend-inference-threshold-v2"
STUDY_SCHEMA="pianino-dettato-threshold-v1"
CAPABILITY=("PIANINO_THRESHOLD_RESEARCH_V2;policies=native,historical-log;"
            "maps=read-only;output=aggregate;dispatch=none;checkpoint=none;writes=none")
STUDY_FIELDS={"schema","segments","raw_probability_maps_retained",
              "notes_modified","thresholds_modified","new_decoding"}
SURVEY_FIELDS={"frames","candidates","offset_bits","frame_bits",
               "low_frames","suppression","heads"}
HEAD_FIELDS={"slot","present","onset_bits","local_peaks","onset_above",
             "onset_below","raw_onsets","retained_onsets",
             "offset_peak_above","offset_peak_below","frame_above","frame_below"}
BUCKETS=("onset_above","onset_below","offset_peak_above","offset_peak_below",
         "frame_above","frame_below")
NUMERIC=re.compile(r"[0-9a-f]{8}\Z")
CASE_COUNT=2


def threshold_bits(value):
    require(type(value) is str and bool(NUMERIC.fullmatch(value)),
            "Invalid pinned threshold bits")
    number=struct.unpack(">f",bytes.fromhex(value))[0]
    require(math.isfinite(number) and 0<=number<=1,"Invalid probability threshold")
    return number


def counters(row):
    require(set(row)==HEAD_FIELDS and type(row["slot"]) is int
            and row["slot"] in (1,2) and type(row["present"]) is bool,
            "Missing original threshold head identity")
    value=threshold_bits(row["onset_bits"])
    if not row["present"]:
        require(value==0.,"Absent original second voice has a cutoff")
    for key in ("local_peaks","raw_onsets","retained_onsets"):
        require(type(row[key]) is int and row[key]>=0,
                "Invalid immutable candidate-count evidence")
    for key in BUCKETS:
        a=row[key]
        require(type(a) is list and len(a)==7
                and all(type(n) is int and n>=0 for n in a),
                "Invalid diagnostic-margin counter")
    if not row["present"]:
        require(all(row[key]==0 for key in ("local_peaks","raw_onsets","retained_onsets"))
                and all(not any(row[key]) for key in BUCKETS),
                "Unconfigured second voice counted candidates")
    require(sum(row["onset_above"])==row["raw_onsets"]
            and sum(row["onset_above"])+sum(row["onset_below"])==row["local_peaks"]
            and 0<=row["retained_onsets"]<=row["raw_onsets"],
            "Onset diagnostic counters violate the unchanged decoder")
    return row


def checked_study(payload, frames, trace):
    require(type(payload) is dict and set(payload)==STUDY_FIELDS
            and payload["schema"]==STUDY_SCHEMA
            and all(payload[key] is False for key in
                    ("raw_probability_maps_retained","notes_modified",
                     "thresholds_modified","new_decoding")),
            "Wrong original threshold research scope")
    rows=payload["segments"]
    require(type(rows) is list and len(rows)==len(trace)//3
            and 1<=len(rows)<=3,
            "Incomplete or unbounded model-context study")
    config=None
    for i,entry in enumerate(rows):
        require(set(entry)=={"segment","survey"}
                and entry["segment"]==i+1,"Wrong model-context ownership")
        row=entry["survey"]
        require(set(row)==SURVEY_FIELDS
                and type(row["frames"]) is int and 1<=row["frames"]<=1250
                and type(row["candidates"]) is int
                and row["candidates"]==trace[i*3]["count"]
                and type(row["low_frames"]) is int and 1<=row["low_frames"]<=1250
                and type(row["suppression"]) is int and 0<=row["suppression"]<=1250,
                "Changed original context, note count or cutoff configuration")
        threshold_bits(row["offset_bits"])
        threshold_bits(row["frame_bits"])
        heads=row["heads"]
        require(type(heads) is list and len(heads)==2
                and [head["slot"] for head in heads]==[1,2],
                "Wrong original voice order")
        for head in heads:
            counters(head)
            if head["present"]:
                require(sum(head["frame_above"])+sum(head["frame_below"])
                        ==row["frames"]*88
                        and sum(head["offset_peak_above"])+sum(head["offset_peak_below"])
                            <=row["frames"]*88,
                        "Original head map geometry changed")
        require(sum(head["retained_onsets"] for head in heads)==row["candidates"],
                "Raw model survey cannot reproduce existing decoder candidates")
        identity=(row["offset_bits"],row["frame_bits"],row["low_frames"],
                  row["suppression"],tuple((h["present"],h["onset_bits"]) for h in heads))
        if config is None:
            config=identity
        else:
            require(identity==config,"Loaded threshold configuration changed between contexts")
    require(sum(entry["survey"]["candidates"] for entry in rows)
            ==sum(x["count"] for x in trace if x["phase"]=="transcriber"),
            "Survey dropped actual original candidate notes")
    return rows


def decode_threshold(stdout,case):
    require(type(stdout) is str and len(stdout)<=34*1024*1024,
            "Wrong bounded explicit research transport")
    host=json.loads(stdout)
    require(host["schema"]==HOST_SCHEMA and host["policy"]==HISTORICAL_POLICY
            and "threshold_study" in host, "Host did not run opt-in read-only threshold mode")
    study=host.pop("threshold_study")
    host["schema"]="pianino-dettato-frontend-inference-v1"
    row,clock=decode_host(json.dumps(host,allow_nan=False),case,HISTORICAL_POLICY,FIXED)
    checked_study(study,case["rate"],row["trace"])
    return row,study,clock


def exact_old(row,old,name):
    require(row["midi_sha256"]==old["midi_sha256"]
            and row["midi_fingerprints"]==old["midi_fingerprints"]
            and row["trace"]==old["trace"]
            and row["stitched"]==old["stitched"]
            and row["quality"]==old["quality"]
            and row["notes"]==old["notes"]
            and row["rate"]==old["rate"]
            and row["frames"]==old["frames"],
            "New read-only threshold observation changed original MIDI or model stages: "+name)


def checked_platform(report,platform,previous):
    require(report["schema"]==SCHEMA and report["platform"]==platform
            and len(report["commit"])==40
            and report["corpus_sha256"]==PRIOR_CORPUS
            and report["model_lock_sha256"]==LOCK
            and valid_sha(report["host_sha256"])
            and report["previous_commit"]==EXPANDED_COMMIT
            and valid_sha(report["previous_receipt_sha256"])
            and report["complete"] is True
            and all(report[k] is False for k in
                    ("raw_audio_retained","raw_midi_retained","raw_maps_retained",
                     "thresholds_changed","new_decoding","production_dispatch_changed",
                     "promoted","release_accepted")),
            "Wrong pinned historical threshold research provenance")
    originals=checked_previous(previous,platform)
    rows=report["results"]
    require(type(rows) is list and [r["case"] for r in rows]==list(NEW),
            "Missing or reordered original-weight MusicNet threshold results")
    for item in rows:
        name=item["case"]
        old=originals[name]["policies"][HISTORICAL_POLICY]
        require(item["source_sha256"]==FIXED[name][0]
                and item["previous_midi_sha256"]==old["midi_sha256"]
                and item["unchanged_model_midi"] is True
                and item["unchanged_trace"] is True
                and item["unchanged_quality"] is True,
                "Old historical original-weight reference was substituted")
        row=item["result"]
        require("midi_hex" not in row and row["policy"]==HISTORICAL_POLICY,
                "Raw MIDI or wrong research policy in acceptance receipt")
        validate_build(row,name,HISTORICAL_POLICY,platform)
        exact_old(row,old,name)
        checked_study(item["threshold_study"],FIXED[name][1],row["trace"])
        process_ok(row["process"],platform)
    return {row["case"]:row for row in rows}


def run(host,work,previous,output,commit):
    require(not output.exists() and len(commit)==40 and
            all(c in "0123456789abcdef" for c in commit),
            "Invalid immutable research output or exact commit")
    platform="windows" if sys.platform=="win32" else "linux"
    old,old_digest=bounded_read(previous/"expanded.json")
    previous_rows=checked_previous(old,platform)
    source,_=proof(previous)
    require(source["corpus_json_sha256"]==PRIOR_CORPUS
            and source["original_pairs_and_pcm_reverified"] is True
            and digest(work/"evidence"/"corpus.json")==PRIOR_CORPUS,
            "Different original pinned MusicNet corpus or source proof")
    cases={c["id"]:c for c in source_corpus(work)}
    require(set(cases)==set(FIXED),"Missing original recording from pinned corpus")
    weights=verify_models(work/"models")
    exe=digest(host)
    cap=subprocess.run([str(host),"--threshold-capability"],
                       capture_output=True,text=True,timeout=30)
    require(cap.returncode==0 and cap.stdout.strip()==CAPABILITY,
            "Research host did not expose explicit bounded threshold capability")
    result=[]
    with tempfile.TemporaryDirectory(prefix="pianino-original-threshold-") as temp:
        for name in NEW:
            case=cases[name]
            path=work/"corpus"/case["file"]
            expected=FIXED[name][0]
            require(case["source_sha256"]==expected and digest(path)==expected
                    and len(case["truth"])==TRUTH[name],
                    "Original source or annotation changed before survey")
            proc,stdout=measured_host(
                [host,"--historical-log-threshold",work/"models",path],
                Path(temp),name+"-threshold",1200,environment())
            require(process_ok(proc,platform),"Incomplete CPU process receipt")
            row,study,_=decode_threshold(stdout,case)
            row["process"]=proc
            validate_build(row,name,HISTORICAL_POLICY,platform)
            exact_old(row,previous_rows[name]["policies"][HISTORICAL_POLICY],name)
            require(digest(path)==expected,"Original WAV modified during survey")
            result.append(dict(case=name,source_sha256=expected,result=row,
                threshold_study=study,
                previous_midi_sha256=previous_rows[name]["policies"][HISTORICAL_POLICY]["midi_sha256"],
                unchanged_model_midi=True,unchanged_trace=True,unchanged_quality=True))
            print("M1_THRESHOLD_ORIGINAL_CASE",json.dumps(dict(
                case=name,windows_or_linux=platform,notes=row["notes"],
                original_midi_unchanged=True,contexts=len(study["segments"]),
                candidate_counts=[s["survey"]["candidates"] for s in study["segments"]]),
                allow_nan=False),flush=True)
    require(verify_models(work/"models")==weights and digest(host)==exe
            and digest(work/"evidence"/"corpus.json")==PRIOR_CORPUS
            and digest(previous/"expanded.json")==old_digest,
            "Source/model/host or original-weight prior receipt changed")
    report=dict(schema=SCHEMA,platform=platform,commit=commit,host_sha256=exe,
                corpus_sha256=PRIOR_CORPUS,model_lock_sha256=LOCK,
                previous_commit=EXPANDED_COMMIT,previous_receipt_sha256=old_digest,
                complete=True,results=result,raw_audio_retained=False,
                raw_midi_retained=False,raw_maps_retained=False,
                thresholds_changed=False,new_decoding=False,
                production_dispatch_changed=False,promoted=False,release_accepted=False)
    checked_platform(report,platform,old)
    write_json(output,report)


def compare(linux,windows,old_linux,old_windows,expected_commit):
    require(linux["commit"]==windows["commit"]==expected_commit
            and linux["model_lock_sha256"]==windows["model_lock_sha256"]==LOCK
            and linux["corpus_sha256"]==windows["corpus_sha256"]==PRIOR_CORPUS,
            "Different original-weight source or threshold build")
    left,right=checked_platform(linux,"linux",old_linux),checked_platform(windows,"windows",old_windows)
    results=[]
    for case in NEW:
        a,b=left[case],right[case]
        thresholds_a=a["threshold_study"]["segments"]
        thresholds_b=b["threshold_study"]["segments"]
        require(len(thresholds_a)==len(thresholds_b),"Different model-context ownership")
        different=[]
        for i,(x,y) in enumerate(zip(thresholds_a,thresholds_b),1):
            p,q=x["survey"],y["survey"]
            require((p["frames"],p["offset_bits"],p["frame_bits"],p["low_frames"],p["suppression"])
                    ==(q["frames"],q["offset_bits"],q["frame_bits"],q["low_frames"],q["suppression"])
                    and [(v["present"],v["onset_bits"]) for v in p["heads"]]
                        ==[(v["present"],v["onset_bits"]) for v in q["heads"]],
                    "Different configured model cutoff or original context geometry")
            for h,(v,w) in enumerate(zip(p["heads"],q["heads"]),1):
                names=("local_peaks","raw_onsets","retained_onsets")+BUCKETS
                fields=[key for key in names if v[key]!=w[key]]
                if fields:
                    different.append(dict(segment=i,slot=h,differing_aggregates=fields,
                        onset_above_linux=v["onset_above"],
                        onset_above_windows=w["onset_above"],
                        onset_below_linux=v["onset_below"],
                        onset_below_windows=w["onset_below"],
                        retained_linux=v["retained_onsets"],
                        retained_windows=w["retained_onsets"]))
        original_midi_equal=(a["result"]["midi_sha256"]==b["result"]["midi_sha256"])
        results.append(dict(case=case,
            prior_historical_midi_cross_os_exact=original_midi_equal,
            first_differing_threshold_aggregate=(different[0] if different else None),
            differing_threshold_aggregates=different,
            aggregated_threshold_counters_exact=not different,
            candidate_counts=[s["survey"]["candidates"] for s in thresholds_a],
            source_audio_unchanged=True,threshold_configuration_exact=True,
            previous_candidate_midi_reproduced_both=True,
            candidate_quality_unmodified_both=True,
            numeric_root_cause_proven=False,
        ))
    return dict(schema=REVIEW,commit=expected_commit,
        prior_original_weight_commit=EXPANDED_COMMIT,
        case_count=CASE_COUNT,recordings=results,
        original_midi_and_quality_reproduced=True,
        model_threshold_configuration_exact=True,
        binary_threshold_continuity_diagnostic=True,
        root_cause_proven=False,independent_heldout_confirmed=False,
        historical_all_midi_exact=False,
        strict_music_quality_accepted=False,
        automatic_dispatch_changed=False,production_tuning_changed=False,
        promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="action",required=True)
    a=sub.add_parser("run")
    for k in ("host","work","previous","output"):
        a.add_argument("--"+k,type=Path,required=True)
    a.add_argument("--commit",required=True)
    b=sub.add_parser("compare")
    for k in ("linux","windows","prior-linux","prior-windows","output"):
        b.add_argument("--"+k,type=Path,required=True)
    b.add_argument("--commit",required=True)
    args=p.parse_args()
    if args.action=="run":
        run(args.host.resolve(strict=True),args.work.resolve(strict=True),
            args.previous.resolve(strict=True),args.output,args.commit)
        return
    require(not args.output.exists(),"Refuse previous threshold review overwrite")
    for folder in (args.linux,args.windows):
        require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip()==args.commit,
                "Different original-weight threshold source commits")
    rows=compare(read(args.linux/"threshold.json"),
                 read(args.windows/"threshold.json"),
                 read(args.prior_linux/"expanded.json"),
                 read(args.prior_windows/"expanded.json"),args.commit)
    write_json(args.output,rows)
    print("M1_THRESHOLD_ORIGINAL_REVIEW",json.dumps({
        k:v for k,v in rows.items() if k!="recordings"},allow_nan=False),flush=True)
    for row in rows["recordings"]:
        print("M1_THRESHOLD_ORIGINAL_RECORDING",json.dumps(dict(
            case=row["case"],midi_exact=row["prior_historical_midi_cross_os_exact"],
            first_differing_threshold_aggregate=row["first_differing_threshold_aggregate"],
            differing_thresholds=len(row["differing_threshold_aggregates"]),
            candidate_counts=row["candidate_counts"]),
            allow_nan=False),flush=True)


if __name__=="__main__":
    main()
