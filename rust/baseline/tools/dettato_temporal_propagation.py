"""Original-weight Dettato: hashed Transcriber temporal propagation, not causation.

Reuse complete immutable 2382/2416 original-weight research receipts from
both Windows and Linux and the earlier strict original threshold review.
Compare each of six pre-MIDI hashed stage batches without exposing note
content, probability maps, PCM or MIDI. A shared lineage digest means only
the recorded identity projection agrees, *not* equal timing or musical score.
"""
import argparse
import json
from pathlib import Path

from dettato_corpus import write_json
from dettato_recording_summary import read, require
from dettato_historical_expanded import (NEW, checked_source_proofs,
                                          FIXED, REVIEW_SCHEMA)
from dettato_threshold_original import (checked_platform, compare as threshold_compare,
                                         REVIEW as THRESHOLD_SCHEMA)
from dettato_t18_research_ledger import EXPANDED_COMMIT

SCHEMA="pianino-dettato-original-timing-propagation-v1"
PINNED_THRESHOLD="69199cc49a863ab8914a8828385ea402340fd352"
FIELDS=("count","lineage","onsets","offsets","confidence")
PHASES=("transcriber","evidence","grouper_input")


def inspect_pair(linux, windows, prior_linux, prior_windows, reviewed):
    require(linux["commit"]==windows["commit"]==PINNED_THRESHOLD,
            "Different actual source or threshold survey commit")
    checked_l=checked_platform(linux,"linux",prior_linux)
    checked_w=checked_platform(windows,"windows",prior_windows)
    actual=threshold_compare(linux,windows,prior_linux,prior_windows,PINNED_THRESHOLD)
    require(reviewed==actual and actual["schema"]==THRESHOLD_SCHEMA
            and actual["prior_original_weight_commit"]==EXPANDED_COMMIT
            and actual["original_midi_and_quality_reproduced"] is True
            and actual["model_threshold_configuration_exact"] is True
            and actual["strict_music_quality_accepted"] is False
            and actual["release_accepted"] is False,
            "Pinned original threshold review was altered")
    output=[]
    for name,reference in zip(NEW,actual["recordings"]):
        a,b=(rows[name]["result"] for rows in (checked_l,checked_w))
        require(reference["case"]==name and name in FIXED
                and a["rate"]==b["rate"]==FIXED[name][1]
                and a["frames"]==b["frames"]==FIXED[name][2]
                and a["notes"]==b["notes"],
                "Original recording, clock or candidate census differs")
        require(len(a["trace"])==len(b["trace"])==6,
                "Expected exactly two original pitched contexts")
        trace=[]
        count_equal=lineage_equal=True
        for i,(u,v) in enumerate(zip(a["trace"],b["trace"])):
            phase=PHASES[i%3]
            seg=i//3+1
            require(u["segment"]==v["segment"]==seg
                    and u["phase"]==v["phase"]==phase,
                    "Original neural stage phase out of order")
            differs=[key for key in FIELDS if u[key]!=v[key]]
            count_equal=count_equal and ("count" not in differs)
            lineage_equal=lineage_equal and ("lineage" not in differs)
            trace.append(dict(segment=seg,phase=phase,
                differences=differs,count_equal="count" not in differs,
                lineage_equal="lineage" not in differs,
                onset_bits_equal="onsets" not in differs,
                offset_bits_equal="offsets" not in differs,
                confidence_bits_equal="confidence" not in differs))
        midi_equal=a["midi_sha256"]==b["midi_sha256"]
        require(midi_equal is reference["prior_historical_midi_cross_os_exact"]
                and reference["previous_candidate_midi_reproduced_both"] is True
                and reference["candidate_quality_unmodified_both"] is True,
                "Same-run historical MIDI or original score changed")
        require(a["stitched"]["count"]==b["stitched"]["count"]
                and a["notes"]==b["notes"]==a["stitched"]["count"],
                "Original stitched note count changed")
        stitch={key:a["stitched"][key]==b["stitched"][key]
                for key in ("count","lineage","onsets","offsets")}
        midi={
            "routing":a["midi_fingerprints"]["routing"]
                         ==b["midi_fingerprints"]["routing"],
            "all_events":a["midi_fingerprints"]["all_events"]
                         ==b["midi_fingerprints"]["all_events"],
            "program_multiset":a["midi_fingerprints"]["marginal"]["program"]
                         ==b["midi_fingerprints"]["marginal"]["program"],
        }
        if midi_equal:
            require(all(stitch.values()) and all(midi.values())
                    and a["quality"]==b["quality"],
                    "Exact MIDI bytes claim contradictory original notes or scores")
        output.append(dict(case=name,source_sha256=FIXED[name][0],
            model_and_original_note_ownership_preserved=True,
            first_observed_hash_boundary=next(
                (dict(segment=row["segment"],phase=row["phase"],
                      differing_fields=row["differences"])
                 for row in trace if row["differences"]),None),
            stage_counts_equal=count_equal,stage_identity_projection_equal=lineage_equal,
            pre_midi_trace=trace,original_native_model_candidate_counts_preserved=True,
            stitched_fingerprints_equal=stitch,
            midi_projection_equal=midi,
            original_historical_candidate_cross_os_midi_exact=midi_equal,
            original_quality_equal_across_os=a["quality"]==b["quality"],
            causal_model_arithmetic_root_proven=False,
            thresholds_changed=False,
            model_weights_changed=False,
            production_accepted=False,
        ))
    return dict(schema=SCHEMA,
        original_weight_commit=EXPANDED_COMMIT,threshold_commit=PINNED_THRESHOLD,
        stage_case_count=len(NEW),recordings=output,
        raw_note_data_retained=False,raw_original_pcm_retained=False,
        raw_midi_retained=False,raw_probability_maps_retained=False,
        numeric_root_cause_proven=False,heldout_confirmed=False,
        experimental_tuning_activated=False,production_arithmetic_changed=False,
        default_decoder_changed=False,automatic_dispatch_changed=False,
        historical_three_recording_gate_accepted=False,
        strict_gm_quality_accepted=False,full_T18_accepted=False,
        promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for field in ("linux","windows","prior-linux","prior-windows",
                  "threshold-review","source-review","output"):
        p.add_argument("--"+field,type=Path,required=True)
    a=p.parse_args()
    require(not a.output.exists(),"No overwriting timing evidence")
    linux,windows=read(a.linux/"threshold.json"),read(a.windows/"threshold.json")
    prior_l,prior_w=read(a.prior_linux/"expanded.json"),read(a.prior_windows/"expanded.json")
    proof=checked_source_proofs(a.prior_linux,a.prior_windows,prior_l,prior_w)
    source=read(a.source_review/"expanded-review.json")
    require(source["schema"]==REVIEW_SCHEMA
            and source["cross_os_original_source_proof_exact"] is True
            and source["original_source_proof_sha256_by_os"]
                  ==proof["original_source_proof_sha256_by_os"]
            and source["additional_strict_gate"] is False,
            "Changed original pinned source proof or strictly rejected cohort")
    result=inspect_pair(linux,windows,prior_l,prior_w,
                        read(a.threshold_review/"threshold-review.json"))
    write_json(a.output,result)
    print("M1_TEMPORAL_PROPAGATION",json.dumps(
        {k:v for k,v in result.items() if k!="recordings"},allow_nan=False),flush=True)
    for row in result["recordings"]:
        print("M1_TEMPORAL_PROPAGATION_CASE",json.dumps(dict(
            case=row["case"],same_midi=row["original_historical_candidate_cross_os_midi_exact"],
            shared_identity_projection=row["stage_identity_projection_equal"],
            trace=[dict(segment=v["segment"],phase=v["phase"],
                        differs=v["differences"]) for v in row["pre_midi_trace"]],
            stitched=row["stitched_fingerprints_equal"],
            midi_projection=row["midi_projection_equal"]),
            allow_nan=False),flush=True)


if __name__=="__main__":
    main()
