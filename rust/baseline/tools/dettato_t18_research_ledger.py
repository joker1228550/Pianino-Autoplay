"""Dettato T18 measured-evidence ledger; research statuses, never release gates.

Merge separately pinned, independently measured original-weight historical
MIDI, original-recording tuning and exact quality-conflict summaries. All
inputs must exist; failed or incomplete evidence is not silently skipped.
"""
import argparse
import json
import math
from pathlib import Path

from dettato_corpus import write_json
from dettato_recording_summary import require
from dettato_historical_expanded import PREVIOUS, NEW, REVIEW_SCHEMA
from dettato_historical_conflict import SCHEMA as CONFLICT_SCHEMA
from dettato_tuning_recordings import ORIGINAL, CORPUS, FIXED
from dettato_tuning_calibration import SCHEMA as CALIBRATION_SCHEMA

SCHEMA = "pianino-dettato-T18-research-ledger-v1"
EXPANDED_COMMIT = "b154055d4909c3dc97d0b49868328d282d45abe3"


def validate(expanded, tuning, calibration, conflict):
    """No quality threshold is softened; a diagnostic success is not T18."""
    require(expanded["schema"] == REVIEW_SCHEMA
            and expanded["commit"] == EXPANDED_COMMIT
            and expanded["prior"]["reference_commit"] == PREVIOUS
            and expanded["prior"]["original_weight_historical_midi_exact_both"] is True
            and expanded["prior"]["original_weight_quality_nonregression_both"] is False
            and expanded["prior"]["same_commit_as_new"] is False
            and expanded["recordings_measured_this_commit"] == 2
            and expanded["previous_recordings_reused"] == 1
            and expanded["same_commit_full_three_recording_gate"] is False
            and expanded["full_three_recording_quality_accepted"] is False
            and expanded["historical_root_cause_proven"] is False
            and expanded["heldout_confirmed"] is False
            and expanded["full_T18_accepted"] is False
            and expanded["automatic_dispatch_changed"] is False
            and expanded["promoted"] is False
            and expanded["release_accepted"] is False,
            "Historical expanded report is not the pinned diagnostic scope")
    rows = expanded["additional_recordings"]
    require(isinstance(rows, list) and len(rows) == 2
            and [r["case"] for r in rows] == list(NEW),
            "Incomplete exact additional historical recording cases")
    required = ("historical_both", "native_reproduced_both", "candidate_cross_os_exact",
                "identity_except_offset_both", "quality_nonregression_both")
    strict_new = all(all(r[k] is True for k in required) for r in rows)
    require(expanded["additional_strict_gate"] is strict_new,
            "Contradictory additional-recording acceptance")
    for item in rows:
        require(item["source_sha256"] == FIXED[item["case"]][0]
                and set(item["note_count"]) == {"linux","windows"}
                and all(type(n) is int and n > 0 for n in item["note_count"].values())
                and set(item["wall_ratio"]) == {"linux","windows"}
                and all(type(t) in (float,int) and math.isfinite(t) and t>0
                        for t in item["wall_ratio"].values())
                and type(item["linux_quality_failures"]) is list
                and type(item["windows_quality_failures"]) is list,
                "Invalid original-weight case provenance or measurement")

    require(tuning["schema"] == "pianino-dettato-tuning-real-review-v1"
            and tuning["commit"] == ORIGINAL and tuning["corpus_sha256"] == CORPUS
            and tuning["recordings"] == 3 and tuning["original_windows"] == 9
            and tuning["derived_controls"] == 18
            and tuning["portable_all_exact"] is True
            and tuning["active_derived_controls"] == 15
            and tuning["candidate_for_further_validation"] is True
            and tuning["actual_music_quality_verified"] is False
            and tuning["historical_midi_verified"] is False
            and tuning["heldout_confirmed"] is False
            and tuning["production_dispatch_changed"] is False
            and tuning["promoted"] is False and tuning["release_accepted"] is False,
            "Wrong completed original-recording tuning study")
    trows = tuning["cases"]
    require(isinstance(trows,list) and len(trows) == 27
            and sum(row["derived"] is True for row in trows) == 18
            and all(row["input_exact"] is True
                    and row["portable_bits_exact"] is True
                    and row["portable_pcm_exact"] is True for row in trows),
            "Original tuner cross-OS equality lost")

    require(calibration["schema"] == CALIBRATION_SCHEMA
            and calibration["original_measurement_commit"] == ORIGINAL
            and calibration["original_recordings"] == 3
            and calibration["recorded_windows"] == 9
            and calibration["derived_windows"] == 18
            and calibration["policy_comparisons"] == 36
            and calibration["portable_all_exact"] is True
            and calibration["portable_derived_active"] == 15
            and calibration["portable_derived_inactive"] == 3
            and calibration["source_audio_loaded"] is False
            and calibration["model_weights_loaded"] is False
            and calibration["independent_holdout"] is False
            and calibration["derived_frequency_shifts_are_exact_truth"] is False
            and calibration["relative_cents_diagnostic_only"] is True
            and calibration["quality_verified"] is False
            and calibration["experimental_tuning_activated"] is False
            and calibration["historical_midi_accepted"] is False
            and calibration["policy_promoted"] is False
            and calibration["release_accepted"] is False,
            "Derived tuning calibration cannot claim original acoustic acceptance")
    require(type(calibration["portable_abs_residual_median_cents"]) in (float,int)
            and type(calibration["portable_abs_residual_max_cents"]) in (float,int)
            and all(math.isfinite(x) and 0<=x<=50 for x in
                    (calibration["portable_abs_residual_median_cents"],
                     calibration["portable_abs_residual_max_cents"]))
            and calibration["portable_abs_residual_median_cents"]
                <= calibration["portable_abs_residual_max_cents"],
            "Invalid relative cent measurements")

    require(conflict["schema"] == CONFLICT_SCHEMA
            and conflict["previous_commit"] == PREVIOUS
            and conflict["source_sha256"] == FIXED["musicnet-2628-10718-1249246"][0]
            and conflict["corpus_sha256"] == CORPUS
            and conflict["historical_midi_both_os"] is True
            and conflict["strict_windows_candidate_regression"] is True
            and conflict["exact_midi_implies_same_parsed_quality"] is True
            and conflict["diagnosis_conditional_on_this_source_truth_and_unmodified_quality_gate"] is True
            and conflict["matching_historical_midi_and_strict_same_host_nonregression_simultaneously_satisfied"] is False
            and conflict["offset_tick_difference"]["notes"] == 407
            and conflict["offset_tick_difference"]["changed_offsets"] == 1
            and conflict["offset_tick_difference"]["max_abs_ticks"] == 1
            and conflict["offset_tick_difference"]["ambiguous_identity_groups"] == 0
            and any(x["metric"] == "offset_mae_ms" for x in conflict["windows_quality_failures"])
            and conflict["root_cause_proven"] is False
            and conflict["threshold_relaxed"] is False
            and conflict["label_changed"] is False
            and conflict["promoted"] is False and conflict["release_accepted"] is False
            and conflict["full_T18_accepted"] is False,
            "Wrong pinned Windows historical quality-gate conflict")

    return dict(
        schema=SCHEMA,
        historical_expanded_commit=expanded["commit"],
        historical_original_weight_reference=PREVIOUS,
        original_tuning_measurement_commit=ORIGINAL,
        model_and_source_provenance_pinned=True,
        fixed_musicnet_recordings=3,
        original_midi_pinned_2628_cross_os=True,
        additional_historical_midi_exact=all(r["historical_both"] for r in rows),
        additional_native_reproduced=all(r["native_reproduced_both"] for r in rows),
        additional_quality_nonregression=all(r["quality_nonregression_both"] for r in rows),
        additional_strict_gate=strict_new,
        original_2628_strict_windows_nonregression=False,
        historical_three_recording_quality_gate=False,
        portable_tuning_27_cross_os_exact=True,
        derived_tuning_active=15,
        derived_tuning_inactive=3,
        relative_cents_median=calibration["portable_abs_residual_median_cents"],
        relative_cents_max=calibration["portable_abs_residual_max_cents"],
        heldout_confirmed=False,
        signed_model_supply_accepted=False,
        thirty_minute_original_weight_completed=False,
        root_cause_proven=False,
        experimental_arithmetic_activated=False,
        experimental_tuning_activated=False,
        automatic_dispatch_changed=False,
        full_T18_accepted=False,
        promoted=False,
        release_accepted=False,
        status="research-measured-no-promotion",
        failures=["fixed-2628-strict-windows-offset-mae",
                  "unverified-independent-holdout",
                  "missing-original-weight-long-run",
                  "unsigned-model-supply"],
        additional_recordings=[
            dict(case=r["case"], historical_midi_exact=r["historical_both"],
                 native_reproduced=r["native_reproduced_both"],
                 cross_os_midi_exact=r["candidate_cross_os_exact"],
                 nonregression=r["quality_nonregression_both"],
                 truth_note_count=r["note_count"]) for r in rows],
    )


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("expanded","tuning","calibration","conflict","output"):
        p.add_argument("--"+name,type=Path,required=True)
    a=p.parse_args()
    require(not a.output.exists(), "Never overwrite a T18 evidence ledger")
    files=[a.expanded,a.tuning,a.calibration,a.conflict]
    for path in files:
        require(path.is_file() and not path.is_symlink()
                and 0<path.stat().st_size<=1024*1024,
                "Missing or oversized immutable research evidence")
    data=[json.loads(path.read_text(encoding="utf-8")) for path in files]
    result=validate(*data)
    write_json(a.output,result)
    print("M1_T18_RESEARCH_LEDGER",json.dumps(result,allow_nan=False),flush=True)


if __name__=="__main__":
    main()
