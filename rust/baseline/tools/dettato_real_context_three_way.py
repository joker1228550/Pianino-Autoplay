#!/usr/bin/env python3
"""Combine actual same-context localization without conflating three-way labels.

The old matches-neither state only says context and whole-source differ from
native; context may still agree with whole-source. Preserve the original
reports and gates and distinguish the two possibilities in a separate audit.
"""
import argparse
from collections import Counter
import json
import math
from pathlib import Path

import dettato_eval as ev
import dettato_real_context_localization as loc
import dettato_real_context_readback as reader
from dettato_musicnet_verified import bounded_read

require=ev.require
SCHEMA="pianino-real-context-three-way-v1"
TRACKS=("1819","2106","2382","2416")


def classify(row):
    require(set(row)=={"on","pitch","segment","native","whole_source","same_context","state"}
            and type(row["on"]) in (int,float) and math.isfinite(row["on"]) and row["on"]>=0
            and type(row["pitch"]) is int and 0<=row["pitch"]<=127
            and type(row["segment"]) is int and row["segment"]>=1,
            "Invalid original scope row")
    n,f,c=(row[k] for k in ("native","whole_source","same_context"))
    require(type(n) is int and 0<=n<=127
            and all(x is None or type(x) is int and 0<=x<=127 for x in (f,c)),
            "Invalid original program")
    if f is None:
        legacy="unmatched-whole-source"
        state="whole-and-context-unmatched" if c is None else "whole-unmatched"
    elif c is None:
        legacy="unmatched-context"
        state="context-unmatched"
    elif n==f==c:
        legacy=state="matches-both"
    elif n==c:
        legacy="full-disagreement-reproduced-by-context"
        state="native-equals-context-only"
    elif n==f:
        legacy="matches-full-only"
        state="native-equals-whole-only"
    else:
        legacy="matches-neither"
        state="whole-equals-context-only" if f==c else "all-three-different"
    require(row["state"]==legacy,"Legacy state contradicts original row")
    return state


def summarize(scope):
    require(scope["whole_source_mapping_previous"] is True
            and scope["whole_source_inference_repeated"] is False
            and scope["context_release_stitch_verified"] is False
            and scope["automatic_program_relabeling"] is False
            and scope["mapping"]=="existing-greedy-onset-matching","Changed scope definition")
    rows=scope["rows"]
    require(type(rows) is list and 0<len(rows)<=200000,"Invalid scope size")
    counts=Counter(classify(r) for r in rows)
    require(dict(Counter(r["state"] for r in rows))==scope["states"],"Original state counts differ")
    by_segment=[]
    for segment in sorted({r["segment"] for r in rows}):
        values=[r for r in rows if r["segment"]==segment]
        by_segment.append(dict(segment=segment,rows=len(values),
                               states=dict(Counter(classify(r) for r in values))))
    whole_vs_context=counts["whole-equals-context-only"]
    all_different=counts["all-three-different"]
    require(whole_vs_context+all_different==scope["states"].get("matches-neither",0),
            "Residual comparison does not balance")
    return dict(rows=len(rows),states=dict(counts),by_segment=by_segment,
                legacy_matches_neither=whole_vs_context+all_different,
                residual_context_disagreement=whole_vs_context+all_different,
                annotation_truth_used=False,first_numeric_cause_proven=False)


def validate_case(report_row,readback_row):
    require(report_row["id"]==readback_row["id"]
            and report_row["prior_strict_parity"] is readback_row["prior_strict_parity"]
            and report_row["prior_midi_sha256"]==readback_row["native_midi_sha256"]
            and report_row["native_trace_reused"] is readback_row["retained_trace"]
            and report_row["scope"]["states"]==readback_row["states"],
            "Case differs from independent raw reader")
    result=summarize(report_row["scope"])
    context=report_row["context_pre_writer"]
    require(len(context["contexts"])==readback_row["contexts"]
            and context["same_source_pcm_every_context"] is True
            and context["model_quality_accepted"] is False
            and context["full_composition_gate_unchanged"] is True,
            "Invalid observed pre-writer context")
    # This is a separate population of mutually matched named rows before
    # stitching, not the final MIDI attack pairing above.
    result["pre_writer_contexts"]=[dict(segment=x["segment_info"],
        native_rows=x["native_rows"],upstream_rows=x["upstream_rows"],
        paired_subset=x.get("paired_subset")) for x in context["contexts"]]
    return dict(id=report_row["id"],prior_strict_parity=report_row["prior_strict_parity"],
                retained_trace=report_row["native_trace_reused"],**result)


def totals(rows):
    counts=Counter()
    for row in rows:
        counts.update(row["states"])
    return dict(fragments=len(rows),rows=sum(r["rows"] for r in rows),states=dict(counts),
                residual_context_disagreement=sum(r["residual_context_disagreement"] for r in rows))


def audit(first,second,prior,config):
    rows=[]
    receipts=[]
    for track in TRACKS:
        evidence=(first if track in ("1819","2106") else second)/("real-context-"+track)
        readback=reader.readback(evidence,prior/("expanded-"+track),config,track)
        report,checksum=bounded_read(evidence/"real-context-localization.json")
        require(readback["readback_complete"] is True and readback["new_inference"] is False
                and readback["report_sha256"]==checksum,"Localization evidence changed")
        require([r["id"] for r in report["results"]]==list(loc.CASES[track])
                and [r["prior_strict_parity"] for r in report["results"]]==list(loc.EXPECTED[track]),
                "Wrong fixed case inventory or original gate")
        rows.extend(validate_case(r,b) for r,b in zip(report["results"],readback["cases"],strict=True))
        receipts.append(dict(track=track,sha256=checksum))
    require(len(rows)==8 and sum(len(r["pre_writer_contexts"]) for r in rows)==16
            and sum(r["prior_strict_parity"] for r in rows)==4
            and sum(r["retained_trace"] for r in rows)==2,"Incomplete combined evidence")
    return dict(schema=SCHEMA,cases=rows,receipts=receipts,all=totals(rows),
                strict_failures=totals([r for r in rows if not r["prior_strict_parity"]]),
                passing_controls=totals([r for r in rows if r["prior_strict_parity"]]),
                original_full_cohort_gate_unchanged=True,annotation_truth_used=False,
                pre_writer_and_final_attack_populations_separate=True,
                new_inference=False,raw_pcm_reacquired=False,numeric_cause_proven=False,
                model_quality_accepted=False,production_default_changed=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for k in ("first","second","prior","config","report"):
        p.add_argument("--"+k,type=Path,required=True)
    a=p.parse_args()
    result=audit(a.first,a.second,a.prior,a.config)
    with a.report.open("x",encoding="utf-8") as f:
        json.dump(result,f,indent=2,sort_keys=True,allow_nan=False)
        f.write("\n")
    print("REAL_CONTEXT_THREE_WAY",json.dumps({k:result[k] for k in
          ("all","strict_failures","passing_controls","new_inference","model_quality_accepted")},
          sort_keys=True,allow_nan=False),flush=True)


if __name__=="__main__":
    main()
