#!/usr/bin/env python3
"""Fixed two previously refused MusicNet cases. Separate lossless baseline
and candidate; no ordinary inference, model, label or quality default change.
Use the exact previous reference artifacts and same staged annotations.
"""
import argparse
import json
from pathlib import Path
import subprocess

import dettato_eval as ev
import dettato_fifo_recorded as fifo
import dettato_instrument_scope as scope
import dettato_instrument_scope_recorded as recorded
import dettato_musicnet_mirror as mirror

ENGINE = "dettato-native-instrument-scope-archive"
SCHEMA = "pianino-dettato-interval-scope-v1"
require = ev.require


def check_case(folder, old, name):
    source = scope.read_json(folder/"source.json")
    require(source["id"] == name and source["source_sha256"] == old["source_sha256"],
            "Historical source binding differs")
    require(source["seconds"] == old["source_frames"]/old["source_rate"]
            and source["rate"] == old["source_rate"], "Source geometry differs")
    require(recorded.truth_digest(source["truth"]) == old["annotation_truth_sha256"],
            "Annotation truth differs from the frozen receipt")
    ref = folder/"reference.json"
    historical_reference = old["reference_result"]
    require(ref.stat().st_size == historical_reference["bytes"]
            and ev.digest(ref) == historical_reference["sha256"], "Previous reference bytes differ")
    upstream = recorded.reference_result(ref, source, old["reference"])["notes"]
    raw_log = fifo.bounded(folder/"stderr.txt", 32*1024*1024)
    baseline = fifo.bounded(folder/"archive.mid", 16*1024*1024)
    status = scope.read_json(folder/"stdout.txt")
    identity = fifo.validate(name, old, raw_log, baseline, status, engine=ENGINE)
    diagnostic = ev.native_diagnostics(folder/"stderr.txt")
    receipt, candidate, notes = scope.validate_scope(
        scope.scope_receipt(folder/"stderr.txt"), baseline, old["source_frames"], old["source_rate"],
        diagnostic, interval_archive=True)
    original = ev.inspect_native_smf(baseline, source["seconds"], allow_repeated_programs=True)["notes"]
    candidate_file = folder/"candidate.mid"
    if candidate is not None:
        if not candidate_file.exists():
            # Only the producer may retain the complete candidate, never the offline reader.
            return dict(identity=identity, scope=receipt), candidate
        require(fifo.bounded(candidate_file, 16*1024*1024) == candidate, "Candidate file/receipt differs")
        metrics = recorded.candidate_metrics(source, original, notes, upstream)
    else:
        require(not candidate_file.exists(), "Refused scope supplied an archive")
        metrics = None
    gates = recorded.candidate_gates(metrics)
    return dict(identity=identity, scope=receipt, candidate=metrics, gates=gates,
                baseline_strict=scope.strict_scores(upstream, original),
                baseline_annotation=recorded.annotation_scores(source, original),
                candidate_present=candidate is not None), None


def readback(evidence):
    old = fifo.historical(evidence/"historical.json")
    result = []
    for name in fifo.CASES:
        row, missing = check_case(evidence/name, old[name], name)
        require(missing is None, "Candidate bytes missing from retained evidence")
        result.append(dict(case=name, **row))
    return dict(schema=SCHEMA, results=result, cases=len(result),
                all_candidates=all(r["candidate_present"] for r in result),
                strict_quality_passed=all(r["gates"]["quality"] for r in result),
                ordinary_defaults_changed=False, independent_holdout=False, release_accepted=False)


def evaluate(work, source_root, host, historical, evidence):
    old = fifo.historical(historical/"instrument-scope-recorded-evaluation.json")
    mirror.checked_proof(source_root, work)
    models = ev.verify_models(work/"models")
    rows = scope.read_json(work/"evidence"/"corpus.json")
    lookup = {r["id"]:r for r in rows}
    require(len(lookup)==3 and set(fifo.CASES)<=lookup.keys(), "Wrong staged corpus")
    evidence.mkdir()
    (evidence/"historical.json").write_bytes((historical/"instrument-scope-recorded-evaluation.json").read_bytes())
    host_sha = ev.digest(host)
    for name in fifo.CASES:
        case = lookup[name]
        wav = work/"corpus"/(name+".wav")
        require(ev.digest(wav) == case["source_sha256"] == old[name]["source_sha256"],
                "Fixed recording changed")
        require(recorded.truth_digest(case["truth"]) == old[name]["annotation_truth_sha256"],
                "Fixed source annotations changed")
        folder = evidence/name
        folder.mkdir()
        ev.write_json(folder/"source.json", case)
        expected = old[name]["reference_result"]
        ref = historical/expected["file"]
        require(ref.is_file() and not ref.is_symlink() and ref.stat().st_size == expected["bytes"]
                and ev.digest(ref)==expected["sha256"], "Missing exact archived upstream result")
        (folder/"reference.json").write_bytes(ref.read_bytes())
        command = [str(host.resolve()), "--dettato-native-instrument-scope-archive",
                   str((work/"models").resolve()), str(wav.resolve()), str((folder/"archive.mid").resolve())]
        with (folder/"stdout.txt").open("xb") as out, (folder/"stderr.txt").open("xb") as err:
            result = subprocess.run(command, stdout=out, stderr=err, timeout=1800,
                                    env=scope.clean_environment(__import__("os").environ), check=False)
        require(result.returncode==0 and not (folder/"archive.mid.partial").exists(), "Native scope failed: "+name)
        require(ev.digest(wav)==old[name]["source_sha256"] and ev.digest(host)==host_sha,
                "Source or native host changed")
        _, candidate = check_case(folder, old[name], name)
        if candidate is not None:
            with (folder/"candidate.mid").open("xb") as stream:
                stream.write(candidate)
        row, missing = check_case(folder, old[name], name)
        require(missing is None, "Candidate readback missing")
        print("PN_SCOPE_ARCHIVE_CASE", name, row["scope"]["status"], row["gates"], flush=True)
    require(ev.verify_models(work/"models")==models, "Original weights changed")
    report = readback(evidence)
    ev.write_json(evidence/"measurement.json", report)
    return report


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action",choices=("evaluate","readback","strict"))
    parser.add_argument("--evidence",type=Path,required=True)
    for key in ("work","source-root","host","historical"):
        parser.add_argument("--"+key,type=Path)
    args=parser.parse_args()
    if args.action=="evaluate":
        report=evaluate(args.work,args.source_root,args.host,args.historical,args.evidence)
    else:
        report=readback(args.evidence)
        require(report==scope.read_json(args.evidence/"measurement.json"), "Independent measurement differs")
    print(json.dumps(report,ensure_ascii=False,sort_keys=True),flush=True)
    if args.action=="strict":
        require(report["strict_quality_passed"], "Existing strict musical gate remains unfulfilled")
