#!/usr/bin/env python3
"""Bounded original-weight LaneNet profiling; no model/default promotion.

Use the pinned 1.5 s smoke WAV and a single fresh host. The uninstrumented
wide worker-breakdown control retains ordinary layer profiling and trace;
six instrumented processes use two reversed orders. Readback requires
actual MIDI, raw trace and individual lane-call receipts, not just totals.
"""
import argparse
from collections import Counter
import hashlib
import math
import os
from pathlib import Path
import statistics
import sys
import wave

import dettato_eval as ev
import dettato_instrument_scope as scope

SCHEMA = "pianino-lane-worker-profile-v1"
SMOKE = "280fd949a6827539ef0861b54586f5a5b35315c3c583e50e0488d62f1f3b4a30"
MIDI = "21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a"
PLAN = (
    ("wide-control", "wide", False),
    ("r1-wide", "wide", True), ("r1-split", "split", True), ("r1-pair", "pair", True),
    ("r2-pair", "pair", True), ("r2-split", "split", True), ("r2-wide", "wide", True),
)
NAMES = tuple(ev.LANE_BREAKDOWN_NAMES)
MAX_LOG = 32 * 1024 * 1024
RATE, FRAMES = 16000, 24000


def require(value, message):
    ev.require(value, message)


def file_binding(path, limit=MAX_LOG):
    require(path.is_file() and not path.is_symlink()
            and 0 <= path.stat().st_size <= limit, "Invalid evidence file: " + path.name)
    return dict(file=path.name, bytes=path.stat().st_size, sha256=ev.digest(path))


def environment(kernel, breakdown):
    require(kernel in ("wide", "split", "pair") and type(breakdown) is bool, "Unknown lane study arm")
    env = scope.clean_environment(os.environ)
    env.update(PIANINO_DETTATO_CPU_LIMIT="2", PIANINO_DETTATO_DENSE_KERNEL=kernel,
               PIANINO_DETTATO_LANE_BREAKDOWN="1" if breakdown else "0")
    return env


def per_call_profile(lines, enabled):
    """Require exactly five successful worker rows for EACH outer invocation.

    Totals alone cannot distinguish duplicate and missing rows across blocks.
    Worker elapsed times sum across threads; never add them to wall time.
    """
    pending, calls = [], []
    for line in lines:
        if not line.startswith("{"):
            continue
        row = scope.parse_json(line)
        if not isinstance(row, dict) or "layer_profile" not in row:
            continue
        name = row["layer_profile"]
        require(isinstance(name, str) and type(row.get("elapsed_us")) is int
                and row["elapsed_us"] >= 0 and row.get("ok") is True, "Invalid/failed layer row")
        if name.startswith("lane_worker_"):
            require(enabled and len(pending) < len(NAMES)
                    and name == NAMES[len(pending)], "Unexpected/duplicate worker row")
            pending.append(row["elapsed_us"])
        elif name == "lane_post_depthwise":
            require(len(pending) == (len(NAMES) if enabled else 0) and row["elapsed_us"] > 0,
                    "Missing worker row for lane invocation")
            calls.append(dict(index=len(calls), inclusive_us=row["elapsed_us"],
                              worker_us=dict(zip(NAMES, pending)) if enabled else None))
            pending = []
        else:
            require(not pending, "Worker rows not adjacent to parent lane")
    require(not pending and calls, "Unclosed or missing lane invocation")
    total = sum(c["inclusive_us"] for c in calls)
    workers = {name: sum(c["worker_us"][name] for c in calls) for name in NAMES} if enabled else None
    require(not enabled or sum(workers.values()) > 0, "Empty worker elapsed time")
    return dict(calls=len(calls), inclusive_us=total, worker_us=workers,
                worker_sum_us=sum(workers.values()) if enabled else None,
                worker_fractions={k: v / sum(workers.values()) for k, v in workers.items()} if enabled else None,
                worker_elapsed_is_not_wall_or_exclusive_cpu=True, per_call=calls)


def inspect_arm(evidence, label, kernel, breakdown):
    names = (".mid", ".stdout.txt", ".stderr.txt", ".time.txt", ".measurement.json")
    paths = {suffix: evidence / (label + suffix) for suffix in names}
    bindings = [file_binding(paths[suffix]) for suffix in names]
    process = scope.read_json(paths[".measurement.json"])
    scope.process_succeeded(process, label)
    require(paths[".time.txt"].read_text(encoding="ascii").splitlines()[-1].strip()
            == str(process["peak_rss_kib"]), "RSS receipt differs from GNU time")
    midi = paths[".mid"].read_bytes()
    require(hashlib.sha256(midi).hexdigest() == MIDI, "Pinned smoke MIDI changed")
    notes = ev.inspect_native_smf(midi, FRAMES / RATE)["notes"]
    status = scope.parse_json(paths[".stdout.txt"].read_text(encoding="utf-8"))
    require(status == dict(status="completed", engine="dettato-native", source_rate=RATE,
                           segments=1, notes=len(notes)), "Native status differs from actual MIDI")
    diagnostic = ev.native_diagnostics(paths[".stderr.txt"])
    geometry = ev.validate_source_geometry(diagnostic, FRAMES, RATE, len(notes))
    require(diagnostic["dense_kernel"] == kernel and diagnostic["kernel_mode"] == "forced"
            and diagnostic["worker_cap"] == 2 and diagnostic["lane_fused"] is True,
            "Actual CPU configuration differs from the study arm")
    lines = paths[".stderr.txt"].read_text(encoding="utf-8").splitlines()
    trace = ev.trace_identity(lines, diagnostic["segment_receipts"][0])
    require(trace, "Empty native note trace")
    per_call = per_call_profile(lines, breakdown)
    require(diagnostic["layer_profiles"]["lane_post_depthwise"]
            == dict(calls=per_call["calls"], elapsed_us=per_call["inclusive_us"], failed=0),
            "Aggregate lane receipt differs from individual calls")
    if breakdown:
        legacy = ev.lane_breakdown_summary(diagnostic)
        require(legacy["worker_elapsed_us"] == per_call["worker_us"], "Worker totals disagree")
    config = {field: diagnostic.get(field) for field, _ in ev.EXACT_SWITCHES.values()}
    require(all(v is not None for v in config.values()), "Incomplete CPU configuration")
    return dict(label=label, kernel=kernel, breakdown=breakdown, process=process,
                native_status=status, configuration=config, source_geometry=geometry,
                segment_receipts=diagnostic["segment_receipts"], stitch_receipt=diagnostic["stitch_receipt"],
                stage_sequence=[(s["stage"], s.get("segment"), s.get("total"))
                                for s in diagnostic["stages"]],
                trace_sha256=hashlib.sha256(("\n".join(trace) + "\n").encode("utf-8")).hexdigest(),
                trace_records=len(trace), midi_sha256=MIDI, profile=per_call, files=bindings)


def summarize(arms):
    require([(r["label"], r["kernel"], r["breakdown"]) for r in arms] == list(PLAN),
            "Missing/reordered planned arms")
    baseline = arms[0]
    for r in arms:
        expected = dict(baseline["configuration"], dense_kernel=r["kernel"])
        require(r["configuration"] == expected
                and all(type(r["configuration"][k]) is type(v) for k, v in expected.items()),
                "CPU configuration changed beyond forced kernel")
        for field in ("native_status", "source_geometry", "segment_receipts", "stitch_receipt",
                      "stage_sequence", "trace_sha256", "trace_records", "midi_sha256"):
            require(r[field] == baseline[field], "Exact model/control identity differs: " + field)
        require(r["profile"]["calls"] == baseline["profile"]["calls"], "Different lane workload")
        scope.process_succeeded(r["process"], r["label"])
    rounds = [{r["kernel"]: r for r in arms if r["label"].startswith(f"r{i}-")} for i in (1, 2)]
    kernels = {}
    for k in ("wide", "split", "pair"):
        reps = [r[k] for r in rounds]
        kernels[k] = dict(wall_seconds=[r["process"]["wall_seconds"] for r in reps],
                          peak_rss_kib=[r["process"]["peak_rss_kib"] for r in reps],
                          lane_inclusive_us=[r["profile"]["inclusive_us"] for r in reps],
                          worker_elapsed_us=[r["profile"]["worker_us"] for r in reps],
                          median_wall_seconds=statistics.median(r["process"]["wall_seconds"] for r in reps))
    # Compare pair against BOTH existing adaptive choices in EACH order.
    # This only nominates a follow-up candidate on one synthetic fixture.
    qualifying = all(
        rows["pair"]["process"]["wall_seconds"] <= rows[k]["process"]["wall_seconds"] * .97
        and rows["pair"]["profile"]["inclusive_us"] * 100 <= rows[k]["profile"]["inclusive_us"] * 97
        and rows["pair"]["process"]["peak_rss_kib"] * 100 <= rows[k]["process"]["peak_rss_kib"] * 101
        for rows in rounds for k in ("wide", "split"))
    return dict(measurement_complete=True, exact_midi_trace_and_geometry=True, kernels=kernels,
                breakdown_control_wall_seconds=baseline["process"]["wall_seconds"],
                profiled_wide_wall_seconds=kernels["wide"]["wall_seconds"],
                pair_qualifies_for_followup=qualifying,
                minimum_gain=.03, maximum_rss_growth=.01, only_one_synthetic_source=True,
                production_speedup_verified=False, production_default_changed=False,
                accepted=False, promoted=False, real_recordings_accepted=False)


def plan_record(host_sha256):
    require(isinstance(host_sha256, str) and len(host_sha256) == 64
            and all(c in "0123456789abcdef" for c in host_sha256), "Invalid host hash")
    return dict(schema=SCHEMA, native_sha256=host_sha256, source_sha256=SMOKE,
                model_lock_sha256=ev.LOCK, source_frames=FRAMES, source_rate=RATE,
                arms=[dict(label=l, kernel=k, breakdown=b) for l,k,b in PLAN],
                timeout_per_process_seconds=180, planned_processes=len(PLAN), retries=0,
                upstream_processes=0, no_promotion=True)


def readback(evidence):
    plan = scope.read_json(evidence / "lane-profile-plan.json")
    require(plan == plan_record(plan["native_sha256"]), "Changed study plan")
    host = scope.read_json(evidence / "lane-profile-host.json")
    require(host.get("schema") == "pianino-lane-profile-host-v1"
            and host.get("sha256") == plan["native_sha256"]
            and type(host.get("bytes")) is int and host["bytes"] > 0
            and isinstance(host.get("source_commit"), str) and len(host["source_commit"]) == 40,
            "Host identity differs from frozen plan")
    arms = [inspect_arm(evidence, label, kernel, breakdown) for label,kernel,breakdown in PLAN]
    return dict(schema=SCHEMA, plan=plan, host=host, arms=arms, **summarize(arms),
                audio_and_weights_rehashed_in_readback=False)


def measure(work, host, host_receipt):
    evidence = work / "evidence"
    rows = scope.read_json(evidence / "corpus.json")
    require(isinstance(rows,list) and len(rows)==1, "Require only pinned smoke source")
    case = rows[0]
    require(case["id"]=="pitched-smoke" and case["file"]=="pitched-smoke.wav"
            and case["source_sha256"]==SMOKE and case["rate"]==RATE and case["seconds"]==FRAMES/RATE,
            "Changed fixed smoke case")
    wav = work / "corpus" / case["file"]
    require(wav.is_file() and not wav.is_symlink() and ev.digest(wav)==SMOKE, "Changed smoke source")
    with wave.open(str(wav),"rb") as w:
        require(w.getparams()[:5]==(1,2,RATE,FRAMES,"NONE"), "Changed WAV clock")
    models = ev.verify_models(work / "models")
    require(scope.read_json(evidence / "graph-verification.json").get("passed") is True,
            "Original graph verification failed")
    require(host.is_file() and not host.is_symlink(), "Missing regular host")
    native_sha = ev.digest(host)
    receipt = scope.read_json(host_receipt)
    require(receipt.get("sha256")==native_sha and receipt.get("bytes")==host.stat().st_size,
            "Fresh host bytes differ")
    ev.write_json(evidence / "lane-profile-plan.json", plan_record(native_sha))
    ev.write_json(evidence / "lane-profile-host.json", receipt)
    for label,kernel,breakdown in PLAN:
        ev.measured([host,"--dettato-native-trace",work / "models",wav,evidence / (label+".mid")],
                    evidence,label,180,environment(kernel,breakdown))
        inspect_arm(evidence,label,kernel,breakdown)
    require(ev.verify_models(work / "models")==models and ev.digest(wav)==SMOKE and ev.digest(host)==native_sha,
            "Host, model or source changed during measurement")
    result=readback(evidence)
    ev.write_json(evidence / "lane-profile-result.json",result)
    print("LANE_WORKER_PROFILE_MEASUREMENT_COMPLETE",len(PLAN),"native processes; no promotion",flush=True)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="action",required=True)
    run=sub.add_parser("measure")
    for key in ("work","host","host-receipt"):
        run.add_argument("--"+key,type=Path,required=True)
    check=sub.add_parser("readback")
    check.add_argument("--evidence",type=Path,required=True)
    args=p.parse_args()
    if args.action=="measure":
        measure(args.work,args.host,args.host_receipt)
    else:
        result=readback(args.evidence)
        # Stage sequence is reconstructed as tuples; JSON serialisation is
        # the wire format for both sides of this comparison.
        import json
        canonical=lambda v: json.dumps(v,sort_keys=True,separators=(",",":"),allow_nan=False)
        require(canonical(result)==canonical(scope.read_json(args.evidence / "lane-profile-result.json")),
                "Independent readback differs")
        print("LANE_WORKER_PROFILE_READBACK_PASS",flush=True)


if __name__=="__main__":
    main()
