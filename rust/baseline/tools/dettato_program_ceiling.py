#!/usr/bin/env python3
"""Read retained real MIDI against pinned annotations; conditional label ceiling.

No model is run. A label-only oracle fixes the original pitch/onset pairing,
assigns one annotated GM program per rendered output program, and counts the
largest confusion cell in each output group. This is NOT a bound on the
program-aware rematching metric, a deployable classifier, or physical
instrument identity; already merged same-GM sources cannot be separated here.
"""
import argparse
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path

import dettato_corpus as corpus
import dettato_eval as ev
import dettato_musicnet_expanded as expanded
import dettato_musicnet_mirror as mirror
from dettato_musicnet_verified import bounded_read

SCHEMA = "pianino.musicnet-rendered-program-ceiling.v1"
require = ev.require


def label_ceiling(truth, predicted):
    truth = [n for n in truth if not n["drum"]]
    predicted = [n for n in predicted if not n["drum"]]
    pairs = ev.match_notes(truth, predicted)
    groups = defaultdict(Counter)
    for i, j in pairs:
        groups[predicted[j]["program"]][truth[i]["program"]] += 1
    by_program = []
    for program, count in sorted(Counter(n["program"] for n in predicted).items()):
        cells = groups[program]
        total = sum(cells.values())
        best = max(cells.values(), default=0)
        by_program.append(dict(output_program=program, output_notes=count, matched=total,
            correct=cells[program], conditional_maximum=best,
            possible_labels=sorted(k for k,v in cells.items() if v == best),
            truth_counts=[dict(program=k,count=v) for k,v in sorted(cells.items())]))
    correct = sum(r["correct"] for r in by_program)
    ceiling = sum(r["conditional_maximum"] for r in by_program)
    require(0 <= correct <= ceiling <= len(pairs) <= min(len(truth),len(predicted)),
            "Invalid label-bound conservation")
    # Include only pairs for which both onset neighborhoods are unique.
    # This uses the same inclusive subtraction predicate as the evaluator;
    # no ambiguity is assigned a guessed identity.
    from bisect import bisect_left, bisect_right
    def index(rows):
        out = defaultdict(list)
        for row in rows:
            out[row["pitch"]].append(row["on"])
        return {k:sorted(v) for k,v in out.items()}
    a, b = index(truth), index(predicted)
    def near(values, origin):
        return (bisect_right(values, ev.ONSET, key=lambda x:x-origin)
                - bisect_left(values, -ev.ONSET, key=lambda x:x-origin))
    unique = defaultdict(Counter)
    for i,j in pairs:
        t,p = truth[i],predicted[j]
        if near(b[t["pitch"]],t["on"]) == near(a[p["pitch"]],p["on"]) == 1:
            unique[p["program"]][t["program"]] += 1
    unique_count = sum(sum(v.values()) for v in unique.values())
    unique_correct = sum(v[k] for k,v in unique.items())
    unique_maximum = sum(max(v.values()) for v in unique.values())
    require(0 <= unique_correct <= unique_maximum <= unique_count <= len(pairs),
            "Invalid unique-pair conservation")
    return dict(truth_notes=len(truth), predicted_notes=len(predicted), fixed_pairs=len(pairs),
        correct_fixed_labels=correct, conditional_label_maximum=ceiling,
        recoverable_by_one_label_per_output=ceiling-correct,
        residual_mixed_label_pairs=len(pairs)-ceiling,
        unmatched_truth=len(truth)-len(pairs), unmatched_prediction=len(predicted)-len(pairs),
        output_programs=by_program,
        unique=dict(pairs=unique_count,correct=unique_correct,conditional_maximum=unique_maximum,
                    residual_mixed_label_pairs=unique_count-unique_maximum))


def run(args):
    plan, checksum = expanded.load_plan()
    frozen, frozen_sha = bounded_read(args.artifacts/"expanded-frozen-cohort"/"expanded-stage.json")
    original, summary_sha = bounded_read(args.artifacts/"expanded-summary"/"expanded-summary.json")
    expanded.aggregate(args.artifacts, args.artifacts/"expanded-frozen-cohort"/"expanded-stage.json")
    recreated,_ = bounded_read(args.artifacts/"expanded-summary.json")
    require(expanded.canonical(recreated)==expanded.canonical(original)
            and original["strict_parity_pass_count"]==26 and original["case_count"]==30
            and original["plan_sha256"]==checksum and original["annotation_notes"]==6214,
            "Retained original aggregate or strict failure differs")
    args.labels.mkdir()
    (args.labels/"test_labels").mkdir()
    specs=[s for s in expanded.specs(plan["recordings"]) if s[1]=="test_labels"]
    with ThreadPoolExecutor(max_workers=3) as pool:
        members=list(pool.map(lambda s:mirror.download_member(args.labels,s),specs))
    require(members==[m for m in frozen["members"] if m["file"].startswith("test_labels/")],
            "Retained annotation member digest differs")
    rows=[]
    for record,proof in zip(plan["recordings"],frozen["records"]):
        track=record["track"]
        require(track==proof["track"],"Changed recording order")
        labels=args.labels/"test_labels"/(track+".csv")
        events=list(corpus.musicnet_notes(labels,proof["source_frames"]))
        require(len(events)==proof["annotation_rows"],"Changed annotation inventory")
        shard=args.artifacts/("expanded-"+track)
        measurement,_=bounded_read(shard/"expanded-measurement.json")
        evaluation,evaluation_sha=bounded_read(shard/"long-evaluation.json")
        require(evaluation_sha==measurement["evaluation_sha256"]
                and evaluation["native_sha256"]==measurement["native_sha256"]
                and evaluation["model_lock_sha256"]==ev.LOCK
                and evaluation["original_source_commit"]==ev.SOURCE,
                "Changed original evaluation receipt")
        for w,p,row,prior in zip(record["windows"],proof["windows"],measurement["rows"],evaluation["results"]):
            name=expanded.window_id(track,w)
            truth=expanded.clean_notes(events,w,proof["source_frames"])
            require(name==row["id"]==p["id"]==prior["case"]
                    and expanded.truth_hash(truth)==p["truth_sha256"]==row["truth_sha256"]
                    and prior["source_sha256"]==row["source_sha256"]==p["wav_sha256"],
                    "Changed source/annotation binding")
            midi=shard/(name+".long.mid")
            require(row["native_midi_sha256"]==prior["midi_sha256"],"Changed MIDI identity")
            if row["native_midi_sha256"] is None:
                require(not midi.exists(),"Unexpected no-note MIDI")
                predicted=[]
            else:
                require(midi.is_file() and not midi.is_symlink() and midi.stat().st_size<=16*1024*1024
                        and ev.digest(midi)==row["native_midi_sha256"],"Changed retained native MIDI")
                predicted=ev.inspect_native_smf(midi.read_bytes(),row["seconds"])["notes"]
            case=dict(truth=truth,velocity_truth="not-annotated")
            require(expanded.canonical(ev.annotation_comparison(case,predicted))
                    ==expanded.canonical(row["scores"]["native_truth"])
                    and expanded.canonical(ev.annotation_comparison(case,predicted,True))
                    ==expanded.canonical(row["gm_annotation"]["native"]),
                    "Independent exact note/GM metrics differ")
            scores=row["scores"]
            strict=scores["parity_pitch"]["onset_f1"]>=.95 and scores["parity_pitch"]["offset_f1"]>=.90 and scores["parity_program"]["onset_f1"]>=.90
            require(row["diagnostic_parity_pass"] is strict is prior["diagnostic_parity_pass"],
                    "Original strict gate changed")
            rows.append(dict(track=track,case=name,source_sha256=p["wav_sha256"],
                midi_sha256=row["native_midi_sha256"],truth_sha256=p["truth_sha256"],
                strict_parity_passed=strict,original_strict_gm_f1=scores["parity_program"]["onset_f1"],
                annotated_onset_f1=row["gm_annotation"]["native"]["onset_f1"],
                **label_ceiling(truth,predicted)))
    require(len(rows)==30 and sum(r["strict_parity_passed"] for r in rows)==26,
            "Incomplete original cohort")
    fields=("truth_notes","predicted_notes","fixed_pairs","correct_fixed_labels",
            "conditional_label_maximum","recoverable_by_one_label_per_output",
            "residual_mixed_label_pairs","unmatched_truth","unmatched_prediction")
    aggregate={key:sum(r[key] for r in rows) for key in fields}
    report=dict(schema=SCHEMA,producer_run=51315339111,producer_commit="afdceb2e41dd92ba9d1f5c2c1d886c8db050545e",
        summary_sha256=summary_sha,frozen_sha256=frozen_sha,annotation_members=members,rows=rows,
        aggregate=aggregate,original_strict_pass_count=26,original_strict_fail_count=4,
        diagnostic_only=True,full_T18_accepted=False,heldout_confirmed=False,
        model_inference_runs=0,changed_midi=False,production_release=False)
    ev.write_json(args.output,report)
    print(json.dumps(dict(schema=SCHEMA,aggregate=aggregate,
        failed=[{k:r[k] for k in ("case","fixed_pairs","correct_fixed_labels","conditional_label_maximum",
            "residual_mixed_label_pairs","original_strict_gm_f1","annotated_onset_f1","unique")}
            for r in rows if not r["strict_parity_passed"]],
        original_strict_pass_count=26,model_inference_runs=0,full_T18_accepted=False),sort_keys=True))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--artifacts",type=Path,required=True)
    p.add_argument("--labels",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    run(p.parse_args())
