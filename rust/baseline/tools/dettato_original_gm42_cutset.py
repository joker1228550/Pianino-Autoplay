"""Original-weight GM42 path cutset: Transcriber→Evidence→Grouper→Stitched→MIDI.

Evidence-only exclusion proof: the original 2382 candidate's program-count
difference is present *before* the unchanged SMF writer (Stitched), and
cannot be explained solely by one-ULP rounding of an otherwise unchanged
final MIDI timestamp. Does not claim a particular upstream numerical cause,
individual affected notes, or acceptable program-42/offset quality.
"""
import argparse
import json
from pathlib import Path

from dettato_corpus import write_json
from dettato_frontend_extension import FIXED
from dettato_historical_expanded import NEW, PREVIOUS
from dettato_recording_summary import read, require
from dettato_t18_research_ledger import EXPANDED_COMMIT
from dettato_tick_risk_t18 import SCHEMA as T18_TICK_SCHEMA

SCHEMA="pianino-dettato-original-GM42-stitch-cutset-referee-v1"
MEASURED="pianino-dettato-original-GM42-cross-os-stitch-cutset-v1"
TEMPORAL="pianino-dettato-original-timing-propagation-v1"
LEDGER="pianino-dettato-T18-research-ledger-v1"
SOURCE_COMMIT="9f2fdc6d0d82106a3697a7a6437aff607de5899a"
GM_REVIEW_SHA="2355e2d5072fa157f19ea017dd7f58f64e37bf5265d3707c4485e79b5f5b5c9a"


def cutset(measured, tick_convergence, temporal, ledger):
    require(measured["schema"]==MEASURED
            and measured["original_weight_run_id"]==49599346842
            and measured["original_weight_review_job_id"]==152752583254
            and measured["actual_review_artifact_id"]==16911915087
            and measured["original_review_json_sha256"]==GM_REVIEW_SHA
            and measured["actual_threshold_source_commit"]==SOURCE_COMMIT
            and measured["source_model_lock_sha256"]==
                "c351993f0a9e176d96cb8c3d6eb2660a19c07f75018ec2f6129c87b0ca7d9605"
            and measured["actual_original_stitched_not_midi_parsed"] is True
            and measured["source_and_model_pinned"] is True
            and measured["original_midi_and_GM_metrics_reproduced_same_host"] is True
            and measured["all_three_original_sources_complete"] is True
            and measured["original_raw_audio_midi_and_note_times_retained"] is False
            and measured["gm42_2382_linux_minus_windows"]==15
            and measured["other_2382_windows_minus_linux"]==15
            and measured["original_one_ulp_final_SMF_writer_only_cannot_explain_GM42_partition"] is True
            and all(measured[k] is False for k in
                    ("numerical_root_cause_proven","independent_holdout_confirmed",
                     "thirty_minute_original_weight_accepted",
                     "signed_model_supply_accepted","experimental_tuning_activated",
                     "production_arithmetic_changed","thresholds_modified",
                     "production_dispatch_changed","full_T18_accepted",
                     "promoted","release_accepted")),
            "Invalid original-weight program routing source or forged root cause")
    require(tick_convergence["schema"]==T18_TICK_SCHEMA
            and tick_convergence["source_tick_risk_commit"]==SOURCE_COMMIT
            and tick_convergence["source_run_id"]==49599346842
            and tick_convergence["source_review_job_id"]==152752583254
            and tick_convergence["measured_review_sha256"]==GM_REVIEW_SHA
            and tick_convergence["one_ulp_risk_is_only_hypothetical"] is True
            and tick_convergence["original_source_numerical_causation_proven"] is False
            and tick_convergence["strict_original_gm_accepted"] is False
            and tick_convergence["full_T18_accepted"] is False
            and tick_convergence["release_accepted"] is False,
            "Different checked original-weight MIDI and tick conclusion")
    require(temporal["schema"]==TEMPORAL
            and temporal["original_weight_commit"]==EXPANDED_COMMIT
            and temporal["stage_case_count"]==2
            and temporal["numeric_root_cause_proven"] is False
            and temporal["strict_gm_quality_accepted"] is False
            and temporal["release_accepted"] is False,
            "Changed original neural timing stage evidence")
    require(ledger["schema"]==LEDGER
            and ledger["historical_expanded_commit"]==EXPANDED_COMMIT
            and ledger["original_2628_strict_windows_nonregression"] is False
            and ledger["model_and_source_provenance_pinned"] is True
            and ledger["additional_strict_gate"] is False
            and ledger["full_T18_accepted"] is False
            and ledger["release_accepted"] is False,
            "Changed exact original MusicNet quality refusal")
    expected=("musicnet-2628-10718-1249246",)+NEW
    rows=measured["recordings"]
    tick_rows=tick_convergence["recordings"]
    require(type(rows) is list and [r["case"] for r in rows]==list(expected)
            and type(tick_rows) is list
            and [r["case"] for r in tick_rows]==list(expected),
            "Missing pinned original MusicNet source")
    old={v["case"]:v for v in ledger["additional_recordings"]}
    stages={v["case"]:v for v in temporal["cases"]}
    require(set(old)==set(NEW) and set(stages)==set(NEW),
            "Missing original pre-MIDI stage or GM controls")
    results=[]
    for i,(r,t) in enumerate(zip(rows,tick_rows)):
        name=r["case"]
        expected_ref=PREVIOUS if i==0 else EXPANDED_COMMIT
        expected_exact=i!=1
        expected_windows_quality=i==2
        expected_total=(407,414,284)[i]
        expected_gm=(0,114,0)[i]
        expected_windows_gm=(0,99,0)[i]
        require(r["source_sha256"]==t["original_source_sha256"]==FIXED[name][0]
                and r["reference_commit"]==expected_ref
                and r["predicted_notes_linux"]==r["predicted_notes_windows"]
                    ==t["total_original_notes"]==expected_total
                and r["historical_midi_exact_cross_os"]==t["historical_midi_exact_cross_os"]
                    is expected_exact
                and r["strict_windows_original_quality_nonregression"]
                    is t["strict_windows_gm_quality_pass"] is expected_windows_quality
                and r["gm42_count_linux"]==expected_gm
                and r["gm42_count_windows"]==expected_windows_gm
                and r["other_melodic_linux"]+r["gm42_count_linux"]
                    +r["drums_linux"]==expected_total
                and r["other_melodic_windows"]+r["gm42_count_windows"]
                    +r["drums_windows"]==expected_total
                and r["drums_linux"]==r["drums_windows"]==0
                and r["all_ulp_onset_and_offset_flips_zero_both"] is True
                and all(t[key]==0 for key in (
                    "one_ulp_onset_risk_linux","one_ulp_onset_risk_windows",
                    "one_ulp_offset_risk_linux","one_ulp_offset_risk_windows")),
                "Changed verified original source, time risk or GM path partition")
        if name in stages:
            stage=stages[name]
            previous=old[name]
            require(stage["same_midi"] is expected_exact
                    and stage["shared_identity_projection"] is True
                    and previous["nonregression"] is expected_windows_quality
                    and previous["historical_midi_exact"] is expected_exact
                    and previous["cross_os_midi_exact"] is expected_exact,
                    "Contradictory original MIDI musical or stage identity")
            if i==1:
                require(stage["stitched"]["lineage"] is False
                        and stage["midi_projection"]["program_multiset"] is False
                        and any(x["phase"]=="grouper_input"
                                and "onsets" in x["differs"]
                                and "offsets" in x["differs"]
                                for x in stage["trace"])
                        and len(previous["quality_failure_witnesses"]["windows"])==3
                        and all(w["scope"]=="program-0-42"
                                for w in previous["quality_failure_witnesses"]["windows"]),
                        "GM42 failure cannot be reduced to one final writer tick")
            else:
                require(stage["stitched"]["lineage"] is True
                        and stage["midi_projection"]["program_multiset"] is True,
                        "Passing 2416 instrument identity unexpectedly changed")
        results.append(dict(case=name,
            original_source_sha256=FIXED[name][0],
            total_notes=expected_total,
            gm42_linux=r["gm42_count_linux"],gm42_windows=r["gm42_count_windows"],
            other_melodic_linux=r["other_melodic_linux"],
            other_melodic_windows=r["other_melodic_windows"],
            historical_midi_exact_cross_os=expected_exact,
            strict_windows_quality_nonregression=expected_windows_quality,
            final_one_ulp_tick_risk_detected=False,
            source_pre_writer_gm42_difference=i==1,
            note_identity_inferred_from_aggregate_counts=False,
            upstream_numerical_root_proven=False,
            production_promotion_allowed=False))
    require(results[1]["gm42_linux"]-results[1]["gm42_windows"]==15
            and results[1]["other_melodic_windows"]
                -results[1]["other_melodic_linux"]==15,
            "2382 source-level 15-note instrument-count reallocation missing")
    return dict(schema=SCHEMA,
        original_weight_source_run=49599346842,
        original_timing_source_commit=SOURCE_COMMIT,
        original_reference_commits=[PREVIOUS,EXPANDED_COMMIT],
        original_model_and_source_provenance_exact=True,
        three_original_recordings_verified=True,
        musicnet_2382_gm42_count_difference_before_SMF_writer=15,
        musicnet_2382_gm42_cross_os_count_equal=False,
        writer_only_one_ulp_cannot_explain_2382_program_reallocation=True,
        musicnet_2628_original_windows_offset_quality_conflict_preserved=True,
        musicnet_2416_historical_midi_and_instrument_parity_preserved=True,
        original_note_ids_available_in_aggregate=False,
        actual_neural_numerical_root_proven=False,
        original_GM_quality_accepted=False,
        independent_holdout_confirmed=False,
        original_weight_30_minute_accepted=False,
        thresholds_modified=False,production_tuning_changed=False,
        automatic_dispatch_changed=False,full_T18_accepted=False,
        promoted=False,release_accepted=False,
        recordings=results)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for key in ("measured","tick-convergence","temporal","ledger","output"):
        p.add_argument("--"+key,type=Path,required=True)
    a=p.parse_args()
    require(not a.output.exists(),"Cannot overwrite a measured original-weight route result")
    paths=(a.measured,a.tick_convergence,a.temporal,a.ledger)
    for path in paths:
        require(path.is_file() and not path.is_symlink()
                and 0<path.stat().st_size<=512*1024,
                "Missing original-weight route source proof")
    out=cutset(*(read(x) for x in paths))
    write_json(a.output,out)
    print("M1_ORIGINAL_GM42_CUTSET",json.dumps(out,allow_nan=False),flush=True)


if __name__=="__main__":
    main()
