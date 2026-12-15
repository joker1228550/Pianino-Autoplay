"""Original-weight threshold margin sensitivity review; strictly diagnostic.

Reads the already-measured two-host threshold survey and previous original
MusicNet original-weight receipts, cross-checking exact first-order reviewer.
No model, audio, note output, threshold tolerance or policy selection.
"""
import argparse
import json
from pathlib import Path

from dettato_recording_summary import read, require
from dettato_corpus import write_json
from dettato_threshold_original import (compare, checked_platform, NEW,
                                         BUCKETS, REVIEW)
from dettato_t18_research_ledger import EXPANDED_COMMIT

SCHEMA = "pianino-dettato-threshold-margin-diagnostics-v1"
NEAR_BINS = 5
HEADS = (1, 2)

def counts(row, side):
    return tuple(row["onset_"+side][:NEAR_BINS])

def l1(a,b):
    require(type(a) is list and type(b) is list and len(a)==len(b)==7
            and all(type(v) is int and v>=0 for v in a+b),
            "Untrusted threshold histogram")
    return sum(abs(x-y) for x,y in zip(a,b))

def diagnose(left,right,prior_l,prior_w,review):
    exact=compare(left,right,prior_l,prior_w,left["commit"])
    require(exact==review and exact["schema"]==REVIEW
            and exact["strict_music_quality_accepted"] is False
            and exact["promoted"] is False,
            "Changed original pinned threshold review; refuse stale evidence")
    l,r=(checked_platform(report,name,prior)
         for report,name,prior in ((left,"linux",prior_l),(right,"windows",prior_w)))
    rows=[]
    for original in exact["recordings"]:
        name=original["case"]
        a=l[name]["threshold_study"]["segments"]
        b=r[name]["threshold_study"]["segments"]
        segments=[]
        for i,(x,y) in enumerate(zip(a,b),1):
            heads=[]
            for slot,(h,k) in enumerate(zip(x["survey"]["heads"],
                                             y["survey"]["heads"]),1):
                require(slot in HEADS and h["slot"]==k["slot"]==slot,
                        "Missing original predicted voice")
                changed={field:l1(h[field],k[field]) for field in BUCKETS}
                near_a={side:counts(h,side) for side in ("above","below")}
                near_b={side:counts(k,side) for side in ("above","below")}
                heads.append(dict(slot=slot,present=h["present"],
                                  near_onset_linux=near_a,
                                  near_onset_windows=near_b,
                                  near_cutoff_counter_exact=near_a==near_b,
                                  candidate_count_linux=h["retained_onsets"],
                                  candidate_count_windows=k["retained_onsets"],
                                  candidate_count_equal=h["retained_onsets"]==k["retained_onsets"],
                                  histogram_l1_by_field=changed,
                                  all_six_histograms_exact=not any(changed.values())))
            segments.append(dict(segment=i,
                                 candidate_count_linux=x["survey"]["candidates"],
                                 candidate_count_windows=y["survey"]["candidates"],
                                 original_candidate_count_exact=(
                                     x["survey"]["candidates"]==y["survey"]["candidates"]),
                                 heads=heads))
        require(len(segments) in (1,2,3),
                "Missing original audio segment evidence")
        rows.append(dict(case=name,
                         candidate_cross_os_midi_exact=original["prior_historical_midi_cross_os_exact"],
                         original_midi_unchanged_both=True,
                         annotated_quality_unmodified_both=True,
                         model_probability_map_bytes_available=False,
                         threshold_distance_is_not_error_tolerance=True,
                         near_cutoff_peak_counts_cannot_prove_causes=True,
                         segments=segments))
    require([r["case"] for r in rows]==list(NEW),
            "Original threshold MusicNet corpus incomplete")
    return dict(schema=SCHEMA,commit=left["commit"],prior_original_weight=EXPANDED_COMMIT,
                original_sources_and_weights_locked=True,
                original_note_decoding_unmodified=True,
                original_midi_and_quality_unmodified=True,
                probability_distance_bins_are_diagnostic_only=True,
                causal_arithmetic_root_proven=False,
                actual_music_accuracy_accepted=False,
                heldout_confirmed=False,
                thresholds_modified=False,thresholds_promoted=False,
                automatic_dispatch_changed=False,production_tuning_changed=False,
                full_T18_accepted=False,release_accepted=False,
                recordings=rows)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for field in ("linux","windows","old-linux","old-windows","review","output"):
        p.add_argument("--"+field,type=Path,required=True)
    args=p.parse_args()
    require(not args.output.exists(),"Do not overwrite an earlier threshold diagnostic")
    left,right=read(args.linux/"threshold.json"),read(args.windows/"threshold.json")
    old_l,old_w=read(args.old_linux/"expanded.json"),read(args.old_windows/"expanded.json")
    result=diagnose(left,right,old_l,old_w,read(args.review))
    write_json(args.output,result)
    print("M1_THRESHOLD_MARGINS",json.dumps(
        {k:v for k,v in result.items() if k!="recordings"},allow_nan=False),flush=True)
    for row in result["recordings"]:
        print("M1_THRESHOLD_MARGIN_CASE",json.dumps(dict(
            case=row["case"],candidate_cross_os_midi_exact=row["candidate_cross_os_midi_exact"],
            segments=[dict(segment=v["segment"],
                           original_candidate_count_exact=v["original_candidate_count_exact"],
                           head_peak_equal=[h["near_cutoff_counter_exact"] for h in v["heads"]])
                      for v in row["segments"]]),allow_nan=False),flush=True)


if __name__=="__main__":
    main()
