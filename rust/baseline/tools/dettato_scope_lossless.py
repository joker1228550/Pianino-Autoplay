#!/usr/bin/env python3
"""Two historically refused MusicNet cases: explicit lossless source-scope transport.

Previous upstream inference is reused only after exact historical report/file
binding. Baseline and candidate derive from one fresh native process per case.
Quality is the existing recorded gate, never a substitute for full acceptance.
"""
import argparse
import json
from pathlib import Path
import shutil

import dettato_eval as ev
import dettato_fifo_recorded as fifo
import dettato_instrument_scope as scope
import dettato_instrument_scope_recorded as recorded
import dettato_musicnet_mirror as mirror

require = ev.require
ARCHIVES = {
    "musicnet-2382-10206-1244126": "492779edd8fec477932a0a9afd0b96523073a2791d55238d187c0b4ba1f4a488",
    "musicnet-2628-10718-1249246": "232298312a5181f24cf5016b85ae731bae6f871f77ba2091f41cb4f72ff1e4e9",
}


def inspect_case(evidence, name, old, case):
    label = name+".scope-archive"
    log = evidence/(label+".stderr.txt")
    baseline = evidence/(label+".mid")
    process = scope.read_json(evidence/(label+".measurement.json"))
    scope.process_succeeded(process, label)
    status = scope.read_json(evidence/(label+".stdout.txt"))
    frames, rate = old["source_frames"], old["source_rate"]
    seconds = frames/rate
    ordinary, intended = fifo.raw_receipt(fifo.bounded(log,32*1024*1024), seconds)
    require(fifo.sha(ordinary)==old["baseline_midi_sha256"]
            and ev.digest(baseline)==ARCHIVES[name], "Previously verified baseline differs")
    require(status == dict(status="completed", engine="dettato-native-instrument-scope-archive",
                           source_rate=rate,segments=len(ev.source_geometry(frames,rate)),
                           notes=intended.total()), "Wrong native status")
    markers = [scope.parse_json(line) for line in log.read_text(encoding="utf-8").splitlines()
               if line.startswith("{") and '"instrument_scope_archive"' in line]
    require(markers==[dict(instrument_scope_archive="verified-interval-routes-v1")],
            "Missing explicit archive transport")
    actual = ev.inspect_native_smf(baseline.read_bytes(),seconds,allow_repeated_programs=True)
    require(fifo.wire(actual)==intended, "Archive does not preserve fresh raw intervals")
    notes = ev.midi_events(baseline, seconds,allow_repeated_programs=True)
    diagnostic = ev.native_diagnostics(log)
    checked, data, candidate = scope.validate_scope(scope.scope_receipt(log),baseline.read_bytes(),
                       frames,rate,diagnostic,allow_repeated_programs=True)
    reference_path = evidence/(name+".reference.json")
    require(recorded.file_receipt(reference_path)==old["reference_result"],
            "Changed historical reference bytes")
    reference = recorded.reference_result(reference_path,case,old["reference"])["notes"]
    row = dict(case=name,baseline_sha256=ARCHIVES[name],ordinary_sha256=fifo.sha(ordinary),
               raw_intervals_exact=True,notes=len(notes),scope=checked,candidate=None,
               gates=recorded.candidate_gates(None),process=process)
    if data is not None:
        target=evidence/(label+".candidate.mid")
        if not target.exists():
            with target.open("xb") as stream:
                stream.write(data)
        require(target.read_bytes()==data, "Candidate receipt bytes differ")
        require(ev.midi_events(target,seconds,allow_repeated_programs=True)==candidate,
                "Candidate independent MIDI readers disagree")
        metrics=recorded.candidate_metrics(case,notes,candidate,reference)
        row.update(candidate=metrics,candidate_sha256=ev.digest(target),
                   gates=recorded.candidate_gates(metrics))
    return row


def readback(evidence):
    old=fifo.historical(evidence/"historical.json")
    cases=scope.read_json(evidence/"cases.json",32*1024*1024)
    require([c["id"] for c in cases]==list(ARCHIVES), "Wrong cases")
    rows=[]
    for case in cases:
        name=case["id"]
        prior=old[name]
        require(case["source_sha256"]==prior["source_sha256"]
                and case["rate"]==prior["source_rate"]
                and case["seconds"]==prior["source_frames"]/prior["source_rate"]
                and recorded.truth_digest(case["truth"])==prior["annotation_truth_sha256"],
                "Changed input or annotation identity")
        rows.append(inspect_case(evidence,name,prior,case))
    return dict(schema="pianino-scope-lossless-recorded-v1",results=rows,
                measurement_complete=True,quality_pass=all(r["gates"]["quality"] for r in rows),
                candidate_cases=sum(r["candidate"] is not None for r in rows),
                historical_reference_reused=True,planned_native_processes=2,retries=0,
                independent_holdout=False,production_default_changed=False,release_accepted=False)


def measure(work,source_root,host,historical,evidence):
    old=fifo.historical(historical/"instrument-scope-recorded-evaluation.json")
    mirror.checked_proof(source_root,work)
    models=ev.verify_models(work/"models")
    require(scope.read_json(work/"evidence"/"graph-verification.json").get("passed") is True,
            "Model graph check failed")
    corpus=scope.read_json(work/"evidence"/"corpus.json",32*1024*1024)
    lookup={r["id"]:r for r in corpus}
    evidence.mkdir()
    shutil.copyfile(historical/"instrument-scope-recorded-evaluation.json",evidence/"historical.json")
    cases=[lookup[name] for name in ARCHIVES]
    ev.write_json(evidence/"cases.json",cases)
    host_sha=ev.digest(host)
    for name in ARCHIVES:
        prior=old[name]
        case=lookup[name]
        wav=work/"corpus"/case["file"]
        require(recorded.checked_case(case,wav)["source_sha256"]==prior["source_sha256"],
                "Historical source differs")
        reference=historical/(name+".reference.json")
        require(recorded.file_receipt(reference)==prior["reference_result"],
                "Historical reference binding failed")
        shutil.copyfile(reference,evidence/reference.name)
        label=name+".scope-archive"
        ev.measured([host.resolve(),"--dettato-native-instrument-scope-archive",work/"models",wav,
                     evidence/(label+".mid")],evidence,label,1800,
                    scope.clean_environment(__import__("os").environ))
        require(ev.digest(wav)==prior["source_sha256"],"Input changed")
    require(ev.verify_models(work/"models")==models and ev.digest(host)==host_sha,"Model or host changed")
    report=readback(evidence)
    ev.write_json(evidence/"result.json",report)
    print("SCOPE_ARCHIVE_MEASURED",json.dumps(report),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("action",choices=("measure","readback","quality"))
    for name in ("work","source-root","host","historical","evidence"):
        p.add_argument("--"+name,type=Path,required=name=="evidence")
    a=p.parse_args()
    if a.action=="measure":
        measure(a.work,a.source_root,a.host,a.historical,a.evidence)
    else:
        report=readback(a.evidence)
        canonical=lambda value:json.dumps(value,sort_keys=True,separators=(",",":"),allow_nan=False)
        require(canonical(report)==canonical(scope.read_json(a.evidence/"result.json",32*1024*1024)),
                "Independent recomputation differs")
        print("SCOPE_ARCHIVE_READBACK",json.dumps(report),flush=True)
        if a.action=="quality":
            require(report["quality_pass"] and report["candidate_cases"]==2,
                    "Frozen quality gate failed; preserve measurement")
