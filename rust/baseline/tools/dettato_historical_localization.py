"""Original-weight historical MIDI first-observed-boundary attribution.

Offline reuse of immutable original MusicNet 2382/2416 Windows/Linux
diagnostic receipts. No weights, WAV, MIDI or inference. A changed hashed
stage localizes the *first observed boundary*, not the numerical root cause.
"""
import argparse
import json
from pathlib import Path

from dettato_corpus import write_json
from dettato_recording_summary import read, require
from dettato_frontend_extension import trace_differences
from dettato_frontend_inference_study import HISTORICAL_POLICY
from dettato_historical_expanded import (NEW, REVIEW_SCHEMA, FIXED,
    checked_platform, checked_source_proofs)
from dettato_t18_research_ledger import EXPANDED_COMMIT

SCHEMA="pianino-dettato-original-historical-stage-localization-v1"
PHASES=("transcriber","evidence","grouper_input")


def stage_boundary(a,b):
    differences=trace_differences(a,b)
    different=[row for row in differences if row["differing"]]
    if different:
        first=different[0]
        return dict(kind="hashed-neural-stage",
                    segment=first["segment"],phase=first["phase"],
                    differing_fields=first["differing"],
                    changed_stage_batches=len(different))
    stitch=[key for key in ("count","lineage","onsets","offsets")
            if a["stitched"][key]!=b["stitched"][key]]
    if stitch:
        return dict(kind="unrounded-stitched-events",
                    differing_fields=stitch,changed_stage_batches=0)
    if a["midi_sha256"]!=b["midi_sha256"]:
        return dict(kind="midi-output-serialization",
                    differing_fields=["midi_sha256"],changed_stage_batches=0)
    return dict(kind="none",differing_fields=[],changed_stage_batches=0)


def fingerprints(a,b):
    result={}
    for key in ("all_events","routing"):
        result[key]=a["midi_fingerprints"][key]!=b["midi_fingerprints"][key]
    for key in ("without","marginal"):
        x,y=a["midi_fingerprints"][key],b["midi_fingerprints"][key]
        require(set(x)==set(y),"Different MIDI fingerprint schemas")
        result[key]=sorted(field for field in x if x[field]!=y[field])
    return result


def analyze(linux,windows,previous_review,proof_state):
    l,w=checked_platform(linux,"linux"),checked_platform(windows,"windows")
    require(linux["commit"]==windows["commit"]==EXPANDED_COMMIT,
            "Different source commit from original-weight inference")
    require(previous_review["schema"]==REVIEW_SCHEMA
            and previous_review["commit"]==EXPANDED_COMMIT
            and previous_review["cross_os_original_source_proof_exact"] is True
            and previous_review["original_source_proof_sha256_by_os"]
                ==proof_state["original_source_proof_sha256_by_os"]
            and previous_review["generated_proof_bytes_identical"]
                ==proof_state["generated_proof_bytes_identical"]
            and previous_review["original_source_proof_sha256_by_os"]
                ==dict(linux=linux["source_proof_sha256"],
                       windows=windows["source_proof_sha256"]),
            "Historical review changed from immutable source-proof receipt")
    rows=previous_review["additional_recordings"]
    require(type(rows) is list and [row["case"] for row in rows]==list(NEW),
            "Wrong exact MusicNet review cohort")
    report=[]
    for name,prior in zip(NEW,rows):
        a,b=l[name],w[name]
        require(a["source_sha256"]==b["source_sha256"]==prior["source_sha256"]
                ==FIXED[name][0],"Changed original recording source")
        left_native,left_candidate=(a["policies"][p] for p in ("native",HISTORICAL_POLICY))
        right_native,right_candidate=(b["policies"][p] for p in ("native",HISTORICAL_POLICY))
        require(prior["native_reproduced_both"]
                ==(a["native_historical_exact"] and b["native_historical_exact"])
                and prior["historical_both"]
                ==(a["candidate_historical_exact"] and b["candidate_historical_exact"])
                and prior["candidate_cross_os_exact"]
                ==(left_candidate["midi_sha256"]==right_candidate["midi_sha256"])
                and prior["quality_nonregression_both"]
                ==(a["quality_nonregression"] and b["quality_nonregression"])
                and prior["identity_except_offset_both"]
                ==(a["identity_except_offset"] and b["identity_except_offset"])
                and prior["linux_quality_failures"]==a["quality_failures"]
                and prior["windows_quality_failures"]==b["quality_failures"]
                and prior["windows_candidate_trace_differences"]
                   ==trace_differences(left_candidate,right_candidate),
                "Historical quality, original-weight trace or replay contradicts independent reviewer")
        original={"linux":a,"windows":b}
        local={}
        for platform,row in original.items():
            baseline,candidate=(row["policies"][policy] for policy in ("native",HISTORICAL_POLICY))
            local[platform]=dict(
                native_historical_exact=row["native_historical_exact"],
                candidate_historical_exact=row["candidate_historical_exact"],
                native_vs_candidate_midi_exact=baseline["midi_sha256"]==candidate["midi_sha256"],
                quality_nonregression=row["quality_nonregression"],
                quality_failure_witnesses=row["quality_failures"],
                release_only_comparable=row["offset_delta"] is not None,
                native_vs_candidate_offset=row["offset_delta"],
                first_observed_boundary=stage_boundary(baseline,candidate),
                midi_projection_changes=fingerprints(baseline,candidate),
            )
        cross=stage_boundary(left_candidate,right_candidate)
        require(prior["note_count"]==dict(
            linux=left_candidate["notes"],windows=right_candidate["notes"]),
            "Predicted note totals differ from original readback")
        if left_candidate["midi_sha256"]==right_candidate["midi_sha256"]:
            require(left_candidate["midi_fingerprints"]==right_candidate["midi_fingerprints"]
                    and left_candidate["quality"]==right_candidate["quality"],
                    "Same cross-platform MIDI cannot have different parsed scores")
        report.append(dict(
            case=name,
            exact_pinned_original_source=True,
            candidate_cross_os_midi_exact=left_candidate["midi_sha256"]==right_candidate["midi_sha256"],
            native_midi_historical_each_os=(
                a["native_historical_exact"] and b["native_historical_exact"]),
            first_observed_cross_os_candidate_boundary=cross,
            candidate_cross_os_midi_projection_changes=fingerprints(
                left_candidate,right_candidate),
            local=local,
            note_counts=prior["note_count"],
            numerically_causal_explanation_proven=False,
            new_inference_performed=False,
            candidate_accepted=False,
        ))
    return dict(schema=SCHEMA,commit=EXPANDED_COMMIT,
                model_and_original_source_provenance_exact=True,
                generated_proof_bytes_identical=proof_state["generated_proof_bytes_identical"],
                original_source_proof_structurally_exact=True,
                cases=report,
                historical_midi_uniformly_reproduced=all(
                    r["candidate_cross_os_midi_exact"] and
                    all(r["local"][p]["candidate_historical_exact"] for p in ("linux","windows"))
                    for r in report),
                strict_music_quality_accepted=False,
                numeric_root_cause_proven=False,
                heldout_confirmed=False,
                original_weight_inference=False,
                midi_rewritten=False,threshold_relaxed=False,
                production_arithmetic_changed=False,
                production_tuning_changed=False,
                promoted=False,release_accepted=False,full_T18_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for field in ("linux","windows","review","output"):
        p.add_argument("--"+field,required=True,type=Path)
    args=p.parse_args()
    require(not args.output.exists(),"Do not overwrite the measured research receipt")
    l,w=read(args.linux/"expanded.json"),read(args.windows/"expanded.json")
    state=checked_source_proofs(args.linux,args.windows,l,w)
    report=analyze(l,w,read(args.review),state)
    write_json(args.output,report)
    # Bounded summary without per-note WAV, MIDI, original samples or weights.
    print("M1_HISTORICAL_STAGE_LOCALIZATION",json.dumps({
        k:v for k,v in report.items() if k!="cases"
    },allow_nan=False),flush=True)
    for row in report["cases"]:
        print("M1_HISTORICAL_STAGE_CASE",json.dumps(
            dict(case=row["case"],
                 cross_os_midi_exact=row["candidate_cross_os_midi_exact"],
                 first_cross_os=row["first_observed_cross_os_candidate_boundary"],
                 windows_native_vs_candidate=row["local"]["windows"]["first_observed_boundary"],
                 windows_release_only_comparable=row["local"]["windows"]["release_only_comparable"],
                 windows_quality_failures=row["local"]["windows"]["quality_failure_witnesses"]),
            allow_nan=False),flush=True)


if __name__=="__main__":
    main()
