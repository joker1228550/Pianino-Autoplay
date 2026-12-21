"""Evaluate Rust instrument projection on the exact retained ten-fragment cohort."""
import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess

import dettato_eval as ev
import dettato_whole_context as whole
import dettato_whole_context_readback as reader

require=ev.require


def geometry(notes):
    return Counter((r["drum"],r["pitch"],round(r["on"]*9600),round(r["off"]*9600),r["velocity"]) for r in notes)


def labels(notes):
    return Counter((r["drum"],r["pitch"],round(r["on"]*9600),round(r["off"]*9600),r["velocity"],r["program"]) for r in notes)


def run(root, prior, host, report):
    frozen=prior/"expanded-frozen-cohort/expanded-stage.json"
    independent=reader.audit(root,prior,frozen,root/"whole-context-summary/whole-context-summary.json")
    full=reader.read(frozen)
    results=[]
    report.mkdir()
    for track in whole.CASES:
        folder=root/("whole-context-"+track)
        previous=prior/("expanded-"+track)
        rows,_=reader.recheck(track,folder,previous,full)
        cases={c["id"]:c for c in reader.read(folder/"corpus.json")}
        for original in rows:
            name=original["id"]
            case=cases[name]
            baseline=previous/(name+".long.mid")
            donor=folder/(name+".whole.mid")
            out=report/(name+".labels.mid")
            completed=subprocess.run([str(host),"--dettato-context-labels",str(baseline),str(donor),str(out)],
                                     capture_output=True,text=True,encoding="utf-8",errors="strict",timeout=30)
            require(completed.returncode==0,"Rust projection failed: "+completed.stderr)
            receipt=json.loads(completed.stdout)
            a=ev.inspect_native_smf(baseline.read_bytes(),case["seconds"])["notes"]
            b=ev.inspect_native_smf(out.read_bytes(),case["seconds"])["notes"]
            require(geometry(a)==geometry(b),"Exact serialized timing/velocity/pitch changed")
            count_changed=len(a)-sum((labels(a)&labels(b)).values())
            require(receipt["status"]=="completed" and receipt["engine"]=="dettato-context-labels-v1"
                    and receipt["notes"]==len(b)==len(a) and receipt["geometry_exact"] is True
                    and receipt["changed"]==count_changed,"Rust receipt disagrees with actual MIDI")
            require(sum(receipt[k] for k in ("matched","unmatched","ambiguous","offset_rejected"))
                    ==sum(not n["drum"] for n in a),"Match population differs")
            reference=reader.read(folder/(name+".reference.json"))["notes"]
            score=whole.scores(case,b,reference)
            lost=whole.lost_groups(case,a,b)
            row=dict(id=name,track=track,prior_gate=original["prior_gate"],
                     reference_metrics_reproduced=original["reference_metrics_reproduced"],
                     baseline=original["baseline"],candidate=score,
                     strict_gate=whole.gate(score["parity_pitch"],score["parity_gm"]),
                     lost_groups=lost,receipt=receipt,
                     baseline_midi_sha256=ev.digest(baseline),whole_midi_sha256=ev.digest(donor),
                     candidate_midi_sha256=ev.digest(out))
            results.append(row)
            print("CONTEXT_LABELS_CASE",json.dumps(dict(id=name,strict=row["strict_gate"],matched=receipt["matched"],
                 changed=receipt["changed"],baseline_gm=original["baseline"]["parity_gm"]["onset_f1"],
                 whole_gm=original["candidate"]["parity_gm"]["onset_f1"],
                 projected_gm=score["parity_gm"]["onset_f1"],lost=lost),allow_nan=False),flush=True)
    summary=whole.summarize(results)
    summary.update(schema="pianino-context-labels-retained-v1",
                   retained_whole_strict=independent["strict_pass_count"],
                   exact_serialized_geometry=True,new_inference=False,
                   independent_holdout=False)
    ev.write_json(report/"summary.json",summary)
    print("CONTEXT_LABELS_SUMMARY",json.dumps({k:v for k,v in summary.items() if k!="rows"}),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("whole","prior","host","report"):
        p.add_argument("--"+name,type=Path,required=True)
    a=p.parse_args()
    run(a.whole,a.prior,a.host,a.report)
