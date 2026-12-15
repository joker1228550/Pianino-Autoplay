"""Re-evaluate the failed synthetic partition/global study from exact saved MIDI.

The original inference is not repeated. Verify saved reference and source
identities, native MIDI hashes and strict parser output before recomputing
both independent annotation and upstream partition gates.
"""
import argparse
import hashlib
import json
from pathlib import Path

from dettato_eval import (INSTRUMENT_REGRESSIONS, LOCK, SOURCE, compare,
    inspect_native_smf, partition_probe_quality, partition_probe_summary,
    program_partition_metrics)
from dettato_recording_summary import read, require
from dettato_corpus import write_json

COMMIT = "8267d21f1be224810ecb91fb5b45e52820181cb9"
CASES = ("three-segments-22k","disjoint-timbres-22k","dual-timbres-22k")


def read_midi(root,name,seconds,checksum):
    p=root/name
    require(p.is_file() and not p.is_symlink() and p.stat().st_size<=16*1024*1024,
            "Invalid saved native MIDI")
    data=p.read_bytes()
    require(hashlib.sha256(data).hexdigest()==checksum,"Saved native MIDI hash differs")
    return inspect_native_smf(data,seconds)["notes"]


def explain(truth,upstream,baseline,candidate):
    q=partition_probe_quality(baseline,candidate,truth,upstream)
    require(q["identity_exact"],"Probe changed musical event identity")
    baseline_quality=compare(truth,baseline,True)
    upstream_quality=compare(truth,upstream,True)
    source_partition=program_partition_metrics(truth,upstream,upstream)
    reasons=[]
    if not q["exact_annotation_partition"]:
        reasons.append("annotation_partition_not_exact")
    if not q["annotation_nonregression"]:
        reasons.append("annotation_regression")
    if not q["upstream_nonregression"]:
        reasons.append("upstream_regression")
    if q["upstream"]["after_program_parity"]["onset_f1"]<.90:
        reasons.append("upstream_program_f1_below_gate")
    require(q["accepted"] is (not reasons),"Contradictory recomputed decision")
    return q,dict(accepted=q["accepted"],reasons=reasons,
        baseline_annotation_program_f1=baseline_quality["onset_f1"],
        upstream_annotation_program_f1=upstream_quality["onset_f1"],
        candidate_annotation_program_f1=q["annotation"]["after_program_parity"]["onset_f1"],
        candidate_upstream_program_f1=q["upstream"]["after_program_parity"]["onset_f1"],
        upstream_annotation_partition=source_partition,
        candidate_annotation_partition=q["annotation_partition"])


def review(root):
    require((root/"commit.txt").read_text(encoding="utf-8-sig").strip()==COMMIT,
            "Wrong completed synthetic diagnostic commit")
    data=read(root/"long-evaluation.json")
    require(data["schema"]=="pianino-dettato-long-evaluation-v1"
            and data["model_lock_sha256"]==LOCK and data["original_source_commit"]==SOURCE
            and data["diagnostic_pass"] is False and data["release_accepted"] is False,
            "Wrong failed diagnostic")
    corpus=read(root/"corpus.json")
    require([r["id"] for r in corpus]==list(CASES),"Unexpected synthetic cohort")
    results=data["results"]
    require([r["case"] for r in results]==list(CASES),"Incomplete synthetic results")
    rows=[]
    for case,r in zip(corpus,results):
        name=case["id"]
        source=case["source_sha256"]
        require(source in INSTRUMENT_REGRESSIONS and r["source_sha256"]==source
                and case["kind"]==r["kind"]=="synthetic" and r["measured"] is True
                and r["midi_sha256"]==INSTRUMENT_REGRESSIONS[source][0]
                and r["source_seconds"]==case["seconds"],"Wrong synthetic source or baseline")
        reference=read(root/(name+".reference.json"))
        require(reference["input_sha256"]==source and reference["source_commit"]==SOURCE
                and reference["seconds"]==case["seconds"],"Reference identity differs")
        truth,upstream=case["truth"],reference["notes"]
        baseline=read_midi(root,name+".long.mid",case["seconds"],r["midi_sha256"])
        require(compare(truth,baseline)==r["native_truth"]
                and compare(truth,upstream)==r["reference_truth"],"Baseline scores differ")
        out=dict(case=name,source_sha256=source,baseline_parity_pass=r["diagnostic_parity_pass"],
                 pitch_onset_f1=r["native_truth"]["onset_f1"],synthetic_seam_pass=r["synthetic_seam_pass"],
                 probes={})
        for key,label in (("partition_probe","partition-probe"),("global_probe","global-probe")):
            p=r[key]
            require(p==read(root/(name+"."+label+".json"))
                    and p["production_default_changed"] is False,"Probe receipt differs")
            notes=read_midi(root,name+"."+label+".mid",case["seconds"],p["midi_sha256"])
            q,summary=explain(truth,upstream,baseline,notes)
            require(q==p["quality"],"Recomputed probe metrics differ")
            out["probes"][key]=summary
        rows.append(out)
    for key in ("partition_probe","global_probe"):
        require(partition_probe_summary(results,key)==data[key+"_summary"],
                "Reported aggregate probe decision differs")
    return dict(schema="pianino-dettato-synthetic-partition-readback-v1",commit=COMMIT,
                cases=rows,original_diagnostic_pass=False,replayed_exact=True,
                annotation_gate_preserved=True,upstream_gate_preserved=True,
                inference_repeated=False,promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--input",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    r=review(a.input)
    write_json(a.output,r)
    print("M1_PARTITION_READBACK",json.dumps(r,allow_nan=False,separators=(",",":")),flush=True)


if __name__=="__main__":
    main()
