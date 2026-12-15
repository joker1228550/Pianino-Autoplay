"""Offline source-clock calibration diagnostics from measured original WAV tuning.

Read only immutable aggregate receipts from the completed 3-recording
Linux/Windows study. The 15/18 active detune decisions and relative-cents
bias are *diagnostics*, not absolute tuning truth or a production threshold.
No source media, inference, or new Windows runner.
"""
import argparse
import json
import math
from pathlib import Path
import statistics

from dettato_tuning_recordings import (read, review as original_review,
                                        checked_platform, f64, FIXED, KINDS)
from dettato_recording_summary import require
from dettato_corpus import write_json

ORIGINAL = "6e7e56af332891c5b5764a9230c27f5508c2ef61"
SCHEMA = "pianino-dettato-tuning-relative-calibration-v1"


def wrap(cents):
    require(type(cents) in (float, int) and math.isfinite(cents), "Invalid cents")
    return (cents + 50.) % 100. - 50.


def estimated_cents(receipt):
    return f64(receipt["tuning_bits"][0])


def analysis(linux, windows, frozen):
    a, b = (checked_platform(data, name) for data, name in
            ((linux, "linux"), (windows, "windows")))
    require(linux["commit"] == windows["commit"] == ORIGINAL,
            "This audit needs the exact already-measured original study")
    current = original_review(linux, windows)
    require(frozen == current and current["portable_all_exact"] is True,
            "Measured original Windows/Linux comparison differs")
    require(current["recordings"] == 3 and current["original_windows"] == 9
            and current["derived_controls"] == 18 and
            current["active_derived_controls"] == 15,
            "Original source/control classification differs")
    records = []
    for left, right in zip(a, b):
        name = left["case"]
        require(name == right["case"] and name in FIXED,
                "Different original recordings")
        for position, (origin_a, origin_b) in enumerate(zip(
                left["receipt"]["windows"], right["receipt"]["windows"])):
            original = (origin_a["cases"][0], origin_b["cases"][0])
            require(original[0]["kind"] == original[1]["kind"] == "original",
                    "Missing unmodified source control")
            for idx, (_, target, _) in enumerate(KINDS[1:], 1):
                expected = 1200. * math.log2(16000. / target)
                first, second = (origin["cases"][idx]
                                 for origin in (origin_a, origin_b))
                require(first["kind"] == second["kind"] == f"derived-{target}",
                        "Derived retuning control altered")
                for policy in ("native", "portable"):
                    cent_a, cent_b = (estimated_cents(original[k][policy])
                                      for k in (0, 1))
                    detune_a, detune_b = (estimated_cents(row[policy])
                                          for row in (first, second))
                    ratio_a, ratio_b = (f64(row[policy]["tuning_bits"][3])
                                        for row in (first, second))
                    delta_a = wrap(detune_a - cent_a)
                    delta_b = wrap(detune_b - cent_b)
                    residual_a = wrap(delta_a - expected)
                    residual_b = wrap(delta_b - expected)
                    require(all(math.isfinite(x) for x in
                                (delta_a, delta_b, residual_a, residual_b)),
                            "Nonfinite inferred detune")
                    row = dict(recording=name, window=position, policy=policy,
                               derived_target_rate=target,
                               expected_relative_cents=expected,
                               observed_relative_cents_linux=delta_a,
                               observed_relative_cents_windows=delta_b,
                               residual_cents_linux=residual_a,
                               residual_cents_windows=residual_b,
                               derived_active_linux=ratio_a != 1.,
                               derived_active_windows=ratio_b != 1.,
                               baseline_cents_linux=cent_a,
                               baseline_cents_windows=cent_b,
                               derived_cents_linux=detune_a,
                               derived_cents_windows=detune_b,
                               portable_cross_os_exact=(
                                   policy != "portable" or
                                   (delta_a == delta_b and ratio_a == ratio_b)))
                    records.append(row)
    require(len(records) == 36, "Incomplete source-derived calibration audit")
    portable = [r for r in records if r["policy"] == "portable"]
    require(len(portable) == 18 and all(r["portable_cross_os_exact"] for r in portable)
            and sum(r["derived_active_linux"] and r["derived_active_windows"]
                    for r in portable) == 15,
            "Contradictory completed portable tuning controls")
    all_abs = [abs(r["residual_cents_linux"]) for r in portable]
    return dict(schema=SCHEMA, original_measurement_commit=ORIGINAL,
                recorded_windows=9, original_recordings=3,
                derived_windows=18, policy_comparisons=36,
                source_audio_loaded=False, model_weights_loaded=False,
                independent_holdout=False, derived_frequency_shifts_are_exact_truth=False,
                relative_cents_diagnostic_only=True,
                expected_shift_positive_15750=1200*math.log2(16000/15750),
                expected_shift_negative_16250=1200*math.log2(16000/16250),
                portable_all_exact=True, portable_derived_active=15,
                portable_derived_inactive=3,
                portable_abs_residual_median_cents=statistics.median(all_abs),
                portable_abs_residual_max_cents=max(all_abs),
                samples=records,
                quality_verified=False, experimental_tuning_activated=False,
                historical_midi_accepted=False, policy_promoted=False,
                release_accepted=False)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("linux", "windows", "original-review", "output"):
        p.add_argument("--"+name, required=True, type=Path)
    args = p.parse_args()
    require(not args.output.exists(), "Do not overwrite calibration evidence")
    result = analysis(read(args.linux), read(args.windows), read(args.original_review))
    write_json(args.output, result)
    print("M1_TUNING_RELATIVE_CALIBRATION", json.dumps({
        k:v for k,v in result.items() if k != "samples"}, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
