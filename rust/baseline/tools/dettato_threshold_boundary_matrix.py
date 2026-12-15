"""Dettato original-weight Transcriber threshold evidence triage (read-only).

Combine three exact, historically measured *diagnostic* sources and a pinned
MusicNet quality ledger. This tests whether the observed aggregate threshold
differences are sufficient evidence of the final MIDI/quality mismatch.
They are not a proof of numerical cause, nor a reason to change a cutoff,
note event, metric, model, dispatch or stable release.
"""
import argparse
import json
from pathlib import Path

from dettato_frontend_extension import FIXED
from dettato_recording_summary import require, read
from dettato_t18_research_ledger import valid_failure
from dettato_corpus import write_json

SCHEMA="pianino-dettato-threshold-causal-limit-review-v1"
SOURCE_SCHEMA="pianino-dettato-measured-threshold-margins-compact-v1"
PREVIOUS_SCHEMA="pianino-dettato-original-historical-stage-localization-v1"
THRESHOLD_SCHEMA="pianino-dettato-original-threshold-cross-os-review-v1"
LEDGER_SCHEMA="pianino-dettato-T18-research-ledger-v1"
PINNED_ORIGINAL="b154055d4909c3dc97d0b49868328d282d45abe3"
PINNED_THRESHOLD="69199cc49a863ab8914a8828385ea402340fd352"
KEYS=("onset_above","onset_below","offset_peak_above","offset_peak_below",
      "frame_above","frame_below")
CASES=("musicnet-2382-10206-1244126","musicnet-2416-10206-1242078")


def validate(measured, historical, threshold, ledger):
    require(measured["schema"]==SOURCE_SCHEMA
            and measured["margin_run_id"]==49587660766
            and measured["original_threshold_run_id"]==49581742458
            and measured["source_artifact_id"]==16902484809
            and measured["original_source_commit"]==PINNED_THRESHOLD
            and measured["previous_original_weight_commit"]==PINNED_ORIGINAL
            and all(measured[k] is True for k in
                    ("original_wav_csv_and_weights_pinned",
                     "both_operating_systems_verified",
                     "original_midi_and_quality_unchanged",
                     "generated_original_model_threshold_values_unchanged",
                     "derived_from_exact_source_artifact"))
            and all(measured[k] is False for k in
                    ("notes_performance_or_original_maps_retained",
                     "decoder_modified","quality_threshold_relaxed",
                     "root_cause_proven","holdout_confirmed",
                     "full_T18_accepted","promoted","release_accepted")),
            "Wrong actual original-weight threshold-margin provenance")
    require(historical["schema"]==PREVIOUS_SCHEMA
            and historical["commit"]==PINNED_ORIGINAL
            and historical["model_and_original_source_provenance_exact"] is True
            and historical["numeric_root_cause_proven"] is False
            and historical["full_T18_accepted"] is False
            and historical["promoted"] is False,
            "Changed prior original-weight stage localization")
    require(threshold["schema"]==THRESHOLD_SCHEMA
            and threshold["commit"]==PINNED_THRESHOLD
            and threshold["prior_original_weight_commit"]==PINNED_ORIGINAL
            and threshold["model_threshold_configuration_exact"] is True
            and threshold["original_midi_and_quality_reproduced"] is True
            and threshold["root_cause_proven"] is False
            and threshold["historical_all_midi_exact"] is False
            and threshold["strict_music_quality_accepted"] is False
            and threshold["release_accepted"] is False,
            "Original-weight measured threshold report changed")
    require(ledger["schema"]==LEDGER_SCHEMA
            and ledger["historical_expanded_commit"]==PINNED_ORIGINAL
            and ledger["additional_strict_gate"] is False
            and ledger["additional_historical_midi_exact"] is False
            and ledger["source_proof_structural_exact"] is True
            and ledger["portable_tuning_27_cross_os_exact"] is True
            and ledger["full_T18_accepted"] is False
            and ledger["release_accepted"] is False
            and "fixed-2628-strict-windows-offset-mae" in ledger["failures"],
            "An earlier original MIDI or strict-quality rejection was waived")
    a,b,c,d=(source["recordings" if i!=1 and i!=3 else
                    ("cases" if i==1 else "additional_recordings")]
             for i,source in enumerate((measured,historical,threshold,ledger)))
    require(all(type(rows) is list and
                [row["case"] for row in rows]==list(CASES)
                for rows in (a,b,c,d)),
            "A pinned MusicNet source case or independent reviewer is missing")
    case_results=[]
    signatures=[]
    for idx,case in enumerate(CASES):
        margin,history,baseline,quality=(rows[idx] for rows in (a,b,c,d))
        expected=idx==1
        require(case in FIXED and len(FIXED[case][0])==64
                and margin["final_notes"]==quality["truth_note_count"]["linux"]
                ==quality["truth_note_count"]["windows"]
                and margin["candidate_cross_os_midi_exact"] is expected
                and history["cross_os_midi_exact"] is expected
                and baseline["midi_exact"] is expected
                and quality["cross_os_midi_exact"] is expected
                and quality["nonregression"] is expected
                and (not quality["historical_midi_exact"]) is (not expected)
                and quality["native_reproduced"] is True,
                "Changed original MusicNet notes, MIDI or strict GM acceptance")
        early=history["first_cross_os"]
        require(early["kind"]=="hashed-neural-stage"
                and early["segment"]==1 and early["phase"]=="transcriber"
                and early["differing_fields"]==["onsets","offsets","confidence"],
                "First observed original-weight model boundary changed")
        before=baseline["first_differing_threshold_aggregate"]
        require(before["segment"]==1 and before["slot"]==2
                and before["differing_aggregates"]==["offset_peak_below"]
                and before["retained_linux"]==before["retained_windows"],
                "Unexpected first changed threshold aggregate")
        require(margin["contexts"][0]["heads"][1]["selected_attacks_linux"]
                ==before["retained_linux"],
                "Original measured head and original decoder disagree")
        assert_counts=[]
        signature=[]
        context_counts=[]
        for j,context in enumerate(margin["contexts"]):
            heads=context["heads"]
            require(context["segment"]==j+1 and
                    len(heads)==2 and
                    [head["slot"] for head in heads]==[1,2],
                    "Missing original voice or context")
            require(context["original_candidate_count_linux"]
                    ==context["original_candidate_count_windows"]
                    ==baseline["candidate_counts"][j]
                    ==sum(h["selected_attacks_linux"] for h in heads)
                    ==sum(h["selected_attacks_windows"] for h in heads),
                    "Unchanged original Transcriber candidates were not reproduced")
            context_counts.append(context["original_candidate_count_linux"])
            for k,head in enumerate(heads):
                f=head["history_six_histogram_l1"]
                require(set(f)==set(KEYS)
                        and all(type(n) is int and n>=0 for n in f.values())
                        and head["selected_attacks_linux"]
                            ==head["selected_attacks_windows"]
                        and head["near_onset_above_below_five_bins_exact"] is True
                        and head["near_onset_first_five_bins_all_zero"] is True
                        and f["onset_above"]==f["onset_below"]==0,
                        "Original near-onset or candidate-count agreement was forged")
                expected_diff=j==0 and k==1
                require(f["offset_peak_below"]==int(expected_diff)
                        and all(f[key]==0 for key in KEYS if key!="offset_peak_below"),
                        "Unexplained original threshold histogram difference")
                signature.append((j+1,k+1,tuple(f[name] for name in KEYS)))
                assert_counts.append(sum(f.values()))
        require(sum(assert_counts)==1
                and context_counts==baseline["candidate_counts"]
                and baseline["differing_thresholds"]==1,
                "Measured first threshold difference was altered")
        signatures.append(signature)
        witnesses=quality["quality_failure_witnesses"]["windows"]
        require(witnesses==history["windows_quality_failures"]
                and bool(witnesses)==(not expected)
                and all(valid_failure(x) for x in witnesses),
                "Changed strict Windows GM failure witness")
        case_results.append(dict(case=case,source_sha256=FIXED[case][0],
            same_original_model_and_immutable_quality=True,
            model_transcriber_stage_differs_across_os=True,
            threshold_configuration_exact=True,
            original_near_onset_counts_equal=True,
            original_candidate_counts_equal=True,
            original_candidate_counts=context_counts,
            first_threshold_aggregate="context-1/voice-2/offset_peak_below",
            difference_count_l1=1,
            historical_midi_cross_os_exact=expected,
            original_windows_gm_strict_nonregression=expected,
            windows_gm_failure_witnesses=witnesses,
            threshold_aggregate_difference_proves_midi_cause=False,
            event_identity_exact_from_aggregate_counts=False,
            root_cause_proven=False,
            heldout_confirmed=False,
            production_activation=False,
            full_T18_accepted=False))
    require(signatures[0]==signatures[1],
            "The controlled pass/fail comparison no longer shares the same aggregate pattern")
    return dict(schema=SCHEMA,
        source_threshold_run=49581742458,
        source_measured_margin_run=49587660766,
        original_weight_commit=PINNED_ORIGINAL,
        original_threshold_commit=PINNED_THRESHOLD,
        cases=case_results,
        shared_aggregate_difference_with_opposite_final_midi_outcomes=True,
        aggregate_onset_counts_equal_not_note_identity_proof=True,
        observed_threshold_histogram_cannot_explain_midi_identity_alone=True,
        exact_causal_neural_source_unknown=True,
        relative_bin_magnitude_is_not_quality_tolerance=True,
        model_and_source_proof_pinned=True,
        root_cause_proven=False,independent_holdout_confirmed=False,
        strict_original_gm_accepted=False,full_T18_accepted=False,
        production_tuning_changed=False,production_arithmetic_changed=False,
        thresholds_modified=False,automatic_dispatch_changed=False,
        promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for field in ("measured","historical","threshold","ledger","output"):
        p.add_argument("--"+field,required=True,type=Path)
    a=p.parse_args()
    require(not a.output.exists(),"Cannot overwrite existing T18 threshold diagnosis")
    inputs=[a.measured,a.historical,a.threshold,a.ledger]
    for path in inputs:
        require(path.is_file() and not path.is_symlink()
                and 0<path.stat().st_size<=512*1024,
                "Missing pinned original-weight provenance file")
    report=validate(*(read(path) for path in inputs))
    write_json(a.output,report)
    print("M1_THRESHOLD_CAUSAL_LIMIT",json.dumps(report,allow_nan=False),flush=True)


if __name__=="__main__":
    main()
