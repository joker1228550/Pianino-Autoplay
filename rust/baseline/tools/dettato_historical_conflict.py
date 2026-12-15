"""Strict historical MIDI versus annotation-quality contradiction readback.

Only replays two *already completed* original-weight research receipts on the
previous exact source and corpus. No hypothesis about model accuracy or future
policies, no inference, no tolerance, and no changes to acceptance.
"""
import argparse
import json
from pathlib import Path

from dettato_cross_platform import REAL_CASE
from dettato_frontend_inference_study import (
    HISTORICAL_POLICY, FIXED, WINDOWS_REAL, checked, quality_nonregression,
)
from dettato_historical_expanded import PREVIOUS, quality_failures
from dettato_recording_summary import read, require
from dettato_corpus import write_json

SCHEMA = "pianino-dettato-historical-strict-conflict-v1"


def strict_conflict(linux, windows):
    l, w = (checked(report, platform, HISTORICAL_POLICY)
            for report, platform in ((linux, "linux"), (windows, "windows")))
    require(REAL_CASE in l and REAL_CASE in w and linux["corpus_sha256"] == windows["corpus_sha256"],
            "Different original corpus")
    source, _, _, historical_midi = FIXED[REAL_CASE]
    a,b = l[REAL_CASE],w[REAL_CASE]
    require(a["source_sha256"] == b["source_sha256"] == source,
            "Exact source changed")
    ln,lc = (a["policies"][policy] for policy in ("native", HISTORICAL_POLICY))
    wn,wc = (b["policies"][policy] for policy in ("native", HISTORICAL_POLICY))
    require(ln["midi_sha256"] == lc["midi_sha256"] == wc["midi_sha256"] == historical_midi,
            "Linux native or cross-platform candidate does not reproduce the pinned historical MIDI")
    require(wn["midi_sha256"] == WINDOWS_REAL != historical_midi,
            "Windows native does not reproduce its independently measured baseline")
    require(lc["midi_fingerprints"] == wc["midi_fingerprints"]
            and lc["quality"] == wc["quality"]
            and ln["midi_fingerprints"] == lc["midi_fingerprints"]
            and ln["quality"] == lc["quality"],
            "Exact MIDI has inconsistent parsed events or scores")
    require(a["native_reproduced"] is True and b["native_reproduced"] is True
            and a["candidate_historical_exact"] is True
            and b["candidate_historical_exact"] is True,
            "Contradictory historical report")
    require(a["quality_nonregression"] is True
            and b["quality_nonregression"] is False
            and quality_nonregression(wn["quality"], wc["quality"]) is False,
            "No strict original-weight Windows quality contradiction")
    failures = quality_failures(wn["quality"], wc["quality"])
    require(failures and any(x["metric"] == "offset_mae_ms" for x in failures),
            "Expected exact metric witness missing")
    require(b["offset_delta"]["notes"] == 407
            and b["offset_delta"]["changed_offsets"] == 1
            and b["offset_delta"]["max_abs_ticks"] == 1
            and b["offset_delta"]["sum_abs_ticks"] == 1
            and b["offset_delta"]["ambiguous_identity_groups"] == 0
            and a["offset_delta"]["changed_offsets"] == 0,
            "Different observed original release-tick discrepancy")
    result = dict(
        schema=SCHEMA, previous_commit=PREVIOUS,
        source_sha256=source, model_lock_sha256=linux["model_lock_sha256"],
        corpus_sha256=linux["corpus_sha256"],
        musicnet_case=REAL_CASE,
        historical_midi_sha256=historical_midi, windows_native_midi_sha256=WINDOWS_REAL,
        historical_midi_both_os=True,
        windows_native_exact_history=True,
        fixed_source_and_annotation=True,
        exact_midi_implies_same_parsed_quality=True,
        strict_windows_candidate_regression=True,
        windows_quality_failures=failures,
        offset_tick_difference=dict(b["offset_delta"]),
        matching_historical_midi_and_strict_same_host_nonregression_simultaneously_satisfied=False,
        diagnosis_conditional_on_this_source_truth_and_unmodified_quality_gate=True,
        root_cause_proven=False,
        new_candidate_measured=False,
        other_corpora_verified=False,
        threshold_relaxed=False, label_changed=False,
        full_T18_accepted=False, automatic_dispatch_changed=False,
        promoted=False, release_accepted=False,
    )
    return result


def inspect_frozen(linux_folder, windows_folder):
    for folder in (linux_folder, windows_folder):
        require(folder.is_dir() and (folder/"commit.txt").is_file()
                and (folder/"commit.txt").read_text(encoding="utf-8-sig").strip() == PREVIOUS,
                "Wrong historical original-weight commit")
    l, w = (read(folder/"inference.json") for folder in (linux_folder, windows_folder))
    return strict_conflict(l,w)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("linux","windows","output"):
        p.add_argument("--"+name,type=Path,required=True)
    args=p.parse_args()
    require(not args.output.exists(), "Cannot overwrite conflict evidence")
    result=inspect_frozen(args.linux,args.windows)
    write_json(args.output,result)
    print("M1_HISTORICAL_STRICT_CONFLICT", json.dumps(result, allow_nan=False),
          flush=True)


if __name__ == "__main__":
    main()
