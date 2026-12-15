"""Offline T18 half-tick audit convergence on *actual* original-weight MIDI.

Read immutable Windows/Linux source-locked three-track tick-risk review and the
existing original-weight quality + temporal measurements. Strictly diagnostic:
a one-ULP *possibility* in existing times is not proof that the learned output
changed by one ULP, and no histogram can override actual historical MIDI/GM.
"""
import argparse
import json
from pathlib import Path

from dettato_corpus import write_json
from dettato_cross_platform import REAL_CASE
from dettato_frontend_extension import FIXED
from dettato_historical_expanded import NEW, PREVIOUS
from dettato_recording_summary import read, require
from dettato_t18_research_ledger import EXPANDED_COMMIT

SCHEMA="pianino-dettato-original-tick-risk-T18-convergence-v1"
REVIEW_SCHEMA="pianino-dettato-original-tick-risk-review-v1"
LEDGER_SCHEMA="pianino-dettato-T18-research-ledger-v1"
TEMPORAL_SCHEMA="pianino-dettato-original-timing-propagation-v1"
CASES=(REAL_CASE,)+NEW
GROUPS=("all","gm42","other_melodic","drums")
STATUS={
    REAL_CASE:(True,False,True),
    NEW[0]:(False,False,True),
    NEW[1]:(True,True,True),
}
NOTES={REAL_CASE:407,NEW[0]:414,NEW[1]:284}


def integrate(report,ledger,temporal):
    require(type(report) is dict and set(report)=={
            "schema","commit","cases",
            "complete_same_commit_candidate_risk_observation",
            "historical_midi_exact_all_three","strict_original_quality_accepted",
            "all_original_musicnet_same_commit_strict_gate",
            "original_model_and_source_checksums_pinned",
            "original_stitched_time_one_ulp_risk_diagnostic_only",
            "original_weight_inference_performed","raw_notes_or_midi_retained",
            "thresholds_modified","model_math_changed",
            "experimental_tuning_activated","production_dispatch_changed",
            "root_cause_proven","heldout_confirmed","full_T18_accepted",
            "promoted","release_accepted"},
            "Wrong original-weight reviewer data shape")
    # Exact research commit SHA is 40 hexadecimal characters, unlike a
    # 64-character SHA-256 of the pinned source WAV or model graph.
    require(report["schema"]==REVIEW_SCHEMA
            and type(report["commit"]) is str
            and len(report["commit"])==40
            and all(c in "0123456789abcdef" for c in report["commit"])
            and report["complete_same_commit_candidate_risk_observation"] is True
            and report["original_model_and_source_checksums_pinned"] is True
            and report["original_stitched_time_one_ulp_risk_diagnostic_only"] is True
            and report["original_weight_inference_performed"] is True
            and all(report[k] is False for k in
                    ("historical_midi_exact_all_three",
                     "strict_original_quality_accepted",
                     "all_original_musicnet_same_commit_strict_gate",
                     "raw_notes_or_midi_retained","thresholds_modified",
                     "model_math_changed","experimental_tuning_activated",
                     "production_dispatch_changed","root_cause_proven",
                     "heldout_confirmed","full_T18_accepted",
                     "promoted","release_accepted")),
            "Original-weight risk report cannot authorize production")
    require(ledger["schema"]==LEDGER_SCHEMA
            and ledger["historical_expanded_commit"]==EXPANDED_COMMIT
            and ledger["model_and_source_provenance_pinned"] is True
            and ledger["original_midi_pinned_2628_cross_os"] is True
            and ledger["additional_native_reproduced"] is True
            and ledger["original_2628_strict_windows_nonregression"] is False
            and ledger["additional_strict_gate"] is False
            and ledger["historical_three_recording_quality_gate"] is False
            and ledger["portable_tuning_27_cross_os_exact"] is True
            and ledger["root_cause_proven"] is False
            and ledger["full_T18_accepted"] is False
            and ledger["release_accepted"] is False,
            "T18 original GM conflict or model provenance was altered")
    require(temporal["schema"]==TEMPORAL_SCHEMA
            and temporal["original_weight_commit"]==EXPANDED_COMMIT
            and temporal["stage_case_count"]==2
            and temporal["strict_gm_quality_accepted"] is False
            and temporal["full_T18_accepted"] is False
            and temporal["numeric_root_cause_proven"] is False
            and temporal["release_accepted"] is False,
            "Historical original timing/GM control changed")

    cases=report["cases"]
    require(type(cases) is list and [v["case"] for v in cases]==list(CASES),
            "Missing original-weight MusicNet track")
    prior={v["case"]:v for v in ledger["additional_recordings"]}
    stages={v["case"]:v for v in temporal["cases"]}
    require(set(prior)==set(NEW) and set(stages)==set(NEW),
            "Missing strict pitch/GM or stage history")
    out=[]
    for row in cases:
        name=row["case"]
        expect=STATUS[name]
        historical_equal, windows_strict, linux_strict=expect
        require(set(row)=={
                    "case","original_source_sha256","source_reference_commit",
                    "historical_candidate_cross_os_midi_exact",
                    "historical_midi_pinned_linux","historical_midi_pinned_windows",
                    "original_windows_strict_quality_nonregression",
                    "original_linux_strict_quality_nonregression",
                    "original_same_host_midi_and_gm_reproduced",
                    "note_groups","root_cause_proven"}
                and row["original_source_sha256"]==FIXED[name][0]
                and row["source_reference_commit"]==(
                    PREVIOUS if name==REAL_CASE else EXPANDED_COMMIT)
                and row["historical_midi_pinned_linux"] is True
                and row["historical_midi_pinned_windows"] is (name!=NEW[0])
                and row["historical_candidate_cross_os_midi_exact"] is historical_equal
                and row["original_windows_strict_quality_nonregression"] is windows_strict
                and row["original_linux_strict_quality_nonregression"] is linux_strict
                and row["original_same_host_midi_and_gm_reproduced"] is True
                and row["root_cause_proven"] is False,
                "Pinned original score or annotated source was substituted")
        if name in stages:
            require(stages[name]["same_midi"] is historical_equal
                    and stages[name]["shared_identity_projection"] is True
                    and prior[name]["cross_os_midi_exact"] is historical_equal
                    and prior[name]["nonregression"] is windows_strict
                    and prior[name]["historical_midi_exact"] is (name!=NEW[0])
                    and (len(prior[name]["quality_failure_witnesses"]["windows"])==0)
                        is windows_strict,
                    "Original 2382/2416 quality and stage provenance changed")
        groups=row["note_groups"]
        require(type(groups) is list and [g["scope"] for g in groups]==list(GROUPS),
                "Original GM/drum risk groups incomplete")
        for g in groups:
            require(type(g["notes_equal"]) is bool
                    and type(g["onset_bins_equal"]) is bool
                    and type(g["offset_bins_equal"]) is bool
                    and all(type(g[k]) is int and g[k]>=0 for k in
                            ("linux_note_count","windows_note_count",
                             "onset_one_ulp_flip_linux","onset_one_ulp_flip_windows",
                             "offset_one_ulp_flip_linux","offset_one_ulp_flip_windows"))
                    and g["notes_equal"] is (
                        g["linux_note_count"]==g["windows_note_count"]),
                    "Incorrect original note group or equal-count comparison")
            for platform in ("linux","windows"):
                count=g[f"{platform}_note_count"]
                require(g[f"onset_one_ulp_flip_{platform}"]<=count
                        and g[f"offset_one_ulp_flip_{platform}"]<=count,
                        "One-ULP risk cannot exceed original note census")
        require(all(groups[0][f"{os}_note_count"]==NOTES[name]
                    ==sum(g[f"{os}_note_count"] for g in groups[1:])
                    for os in ("linux","windows")),
                "Original source totals or GM partitions differ from pinned MIDI")
        if name==NEW[1]:
            # This recording has exact original stitched binary64 source-clock
            # hashes and exact MIDI routing on both operating systems.
            require(all(g["notes_equal"] and g["onset_bins_equal"] and
                        g["offset_bins_equal"] and
                        g["onset_one_ulp_flip_linux"]==g["onset_one_ulp_flip_windows"]
                        and g["offset_one_ulp_flip_linux"]==g["offset_one_ulp_flip_windows"]
                        for g in groups),
                    "Identical 2416 stitched original timestamps disagree on half-tick risk")
        out.append(dict(
            case=name,
            original_source_sha256=FIXED[name][0],
            total_original_notes=NOTES[name],
            historical_midi_exact_cross_os=historical_equal,
            strict_windows_gm_quality_pass=windows_strict,
            original_candidate_midi_and_gm_reproduced=True,
            risk_bins_equal_all_program_groups=all(
                g["onset_bins_equal"] and g["offset_bins_equal"] for g in groups),
            one_ulp_onset_risk_linux=groups[0]["onset_one_ulp_flip_linux"],
            one_ulp_onset_risk_windows=groups[0]["onset_one_ulp_flip_windows"],
            one_ulp_offset_risk_linux=groups[0]["offset_one_ulp_flip_linux"],
            one_ulp_offset_risk_windows=groups[0]["offset_one_ulp_flip_windows"],
            gm42_onset_risk_linux=groups[1]["onset_one_ulp_flip_linux"],
            gm42_onset_risk_windows=groups[1]["onset_one_ulp_flip_windows"],
            gm42_offset_risk_linux=groups[1]["offset_one_ulp_flip_linux"],
            gm42_offset_risk_windows=groups[1]["offset_one_ulp_flip_windows"],
            original_one_ulp_change_observed=False,
            causal_numerical_root_proven=False,
            research_only_no_release_approval=True))
    return dict(
        schema=SCHEMA,source_tick_risk_commit=report["commit"],
        original_three_musicnet_sources_pinned=True,
        same_host_original_midi_and_quality_unmodified=True,
        one_ulp_risk_is_only_hypothetical=True,
        historical_all_midi_exact=False,
        strict_original_gm_accepted=False,heldout_confirmed=False,
        signed_model_supply_accepted=False,original_weight_30_minute_accepted=False,
        original_source_numerical_causation_proven=False,
        production_tuning_changed=False,production_arithmetic_changed=False,
        threshold_relaxed=False,automatic_dispatch_changed=False,
        full_T18_accepted=False,promoted=False,release_accepted=False,
        recordings=out)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for k in ("review","ledger","temporal","output"):
        p.add_argument("--"+k,type=Path,required=True)
    a=p.parse_args()
    require(not a.output.exists(),"Never overwrite a previously reviewed T18 original result")
    for path in (a.review,a.ledger,a.temporal):
        require(path.is_file() and not path.is_symlink()
                and 0<path.stat().st_size<=512*1024,
                "Missing bounded pinned original-weight research evidence")
    out=integrate(*(read(p) for p in (a.review,a.ledger,a.temporal)))
    write_json(a.output,out)
    print("M1_TICK_RISK_T18",json.dumps(out,ensure_ascii=False,allow_nan=False),flush=True)


if __name__=="__main__":
    main()
