#!/usr/bin/env python3
"""Same-binary original-weight CPU-time and wall/RSS comparison; no promotion."""
import argparse
import json
import math
import os
from pathlib import Path
import re
import signal
import statistics
import subprocess
import time
import wave

import dettato_eval as ev
import dettato_instrument_scope as scope
import dettato_lane_profile as lane

SCHEMA = "pianino-lane-cpu-panel-v1"
KERNELS = ("wide", "split", "pair", "pair-panel")
PLAN = tuple((f"r{i}-{k}", k) for i, order in
             enumerate((KERNELS, tuple(reversed(KERNELS))), 1) for k in order)
require = ev.require


def cpu_stats(text):
    fields = text.splitlines()
    require(len(fields) == 3 and all(re.fullmatch(r"[0-9]+\.[0-9]{2}", s)
                                    for s in fields[:2])
            and re.fullmatch(r"[0-9]+", fields[2]), "Invalid GNU time receipt")
    user, system = map(float, fields[:2])
    rss = int(fields[2])
    require(math.isfinite(user + system) and user + system > 0 and rss > 0,
            "Invalid CPU/RSS measurement")
    return dict(user_seconds=user, system_seconds=system, cpu_seconds=user+system, peak_rss_kib=rss)


def measure_process(argv, evidence, label, kernel):
    env = lane.environment("pair" if kernel == "pair-panel" else kernel, True)
    env["PIANINO_DETTATO_DENSE_KERNEL"] = kernel
    env["LC_ALL"] = "C"
    stats = evidence/(label+".time.txt")
    start = time.monotonic()
    code, timed_out = None, False
    with (evidence/(label+".stdout.txt")).open("xb") as out, (evidence/(label+".stderr.txt")).open("xb") as err:
        child = subprocess.Popen(["/usr/bin/time", "-f", "%U\n%S\n%M", "-o", str(stats),
                                  *map(str, argv)], stdout=out, stderr=err, env=env,
                                 start_new_session=True)
        try:
            code = child.wait(timeout=180)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait()
            timed_out = True
    wall = time.monotonic()-start
    require(not timed_out and code == 0, "CPU panel process failed: "+label)
    cpu = cpu_stats(stats.read_text(encoding="ascii"))
    ev.write_json(evidence/(label+".measurement.json"),
                  dict(exit_code=code, timeout=timed_out, wall_seconds=wall,
                       peak_rss_kib=cpu["peak_rss_kib"]))


def arm(evidence, label, kernel):
    row = lane.inspect_arm(evidence, label, kernel, True)
    cpu = cpu_stats((evidence/(label+".time.txt")).read_text(encoding="ascii"))
    require(cpu["peak_rss_kib"] == row["process"]["peak_rss_kib"], "RSS mismatch")
    row["cpu"] = cpu
    return row


def summarize(arms):
    require([(r["label"], r["kernel"]) for r in arms] == list(PLAN), "Wrong CPU study order")
    baseline = arms[0]
    for row in arms:
        require(row["configuration"] == dict(baseline["configuration"], dense_kernel=row["kernel"]),
                "Unexpected CPU configuration change")
        for field in ("native_status", "source_geometry", "segment_receipts", "stitch_receipt",
                      "stage_sequence", "trace_sha256", "trace_records", "midi_sha256"):
            require(row[field] == baseline[field], "Exact model evidence differs: "+field)
        require(row["profile"]["calls"] == baseline["profile"]["calls"], "Different lane work")
        scope.process_succeeded(row["process"], row["label"])
        cpu = row["cpu"]
        require(all(type(cpu[k]) in (float, int) and math.isfinite(cpu[k]) and cpu[k] >= 0
                    for k in ("user_seconds", "system_seconds", "cpu_seconds"))
                and cpu["cpu_seconds"] > 0
                and cpu["cpu_seconds"] == cpu["user_seconds"]+cpu["system_seconds"]
                and cpu["peak_rss_kib"] == row["process"]["peak_rss_kib"], "Invalid CPU identity")
    rounds = [{r["kernel"]:r for r in arms if r["label"].startswith(f"r{i}-")} for i in (1,2)]
    def qualifies(candidate, control):
        return (candidate["cpu"]["cpu_seconds"] <= control["cpu"]["cpu_seconds"]*.97
                and candidate["process"]["wall_seconds"] <= control["process"]["wall_seconds"]*.97
                and candidate["profile"]["inclusive_us"] <= control["profile"]["inclusive_us"]*.97
                and candidate["process"]["peak_rss_kib"] <= control["process"]["peak_rss_kib"]*1.01)
    kernels = {}
    for kernel in KERNELS:
        rows = [r[kernel] for r in rounds]
        wall = [r["process"]["wall_seconds"] for r in rows]
        cpu = [r["cpu"]["cpu_seconds"] for r in rows]
        kernels[kernel] = dict(wall_seconds=wall, cpu_seconds=cpu, median_wall=statistics.median(wall),
                               median_cpu=statistics.median(cpu),
                               peak_rss_kib=[r["cpu"]["peak_rss_kib"] for r in rows],
                               lane_inclusive_us=[r["profile"]["inclusive_us"] for r in rows])
    return dict(measurement_complete=True, exact_midi_trace_and_geometry=True, kernels=kernels,
                panel_qualifies_for_followup=all(qualifies(r["pair-panel"],r[k])
                                                 for r in rounds for k in KERNELS[:-1]),
                minimum_gain=.03, maximum_rss_growth=.01, process_cpu_user_plus_system=True,
                only_one_synthetic_source=True, production_speedup_verified=False,
                production_default_changed=False, accepted=False, promoted=False)


def readback(evidence):
    host = scope.read_json(evidence/"lane-profile-host.json")
    require(host.get("schema") == "pianino-lane-profile-host-v1"
            and type(host.get("bytes")) is int and host["bytes"] > 0
            and isinstance(host.get("source_commit"),str) and re.fullmatch(r"[0-9a-f]{40}",host["source_commit"])
            and isinstance(host.get("sha256"),str) and re.fullmatch(r"[0-9a-f]{64}",host["sha256"]),
            "Invalid host receipt")
    rows = [arm(evidence,label,kernel) for label,kernel in PLAN]
    return dict(schema=SCHEMA, host=host, source_sha256=lane.SMOKE,
                model_lock_sha256=ev.LOCK, planned_processes=8, retries=0, arms=rows,
                **summarize(rows))


def measure(work, host, receipt):
    evidence = work/"evidence"
    wav = work/"corpus"/"pitched-smoke.wav"
    require(ev.digest(wav)==lane.SMOKE, "Wrong smoke audio")
    with wave.open(str(wav),"rb") as stream:
        require(stream.getparams()[:5]==(1,2,lane.RATE,lane.FRAMES,"NONE"), "Wrong source clock")
    models = ev.verify_models(work/"models")
    require(scope.read_json(evidence/"graph-verification.json").get("passed") is True,
            "Graph verification failed")
    binding = scope.read_json(receipt)
    require(binding["sha256"]==ev.digest(host) and binding["bytes"]==host.stat().st_size,
            "Wrong executable")
    ev.write_json(evidence/"lane-profile-host.json",binding)
    for label,kernel in PLAN:
        measure_process([host,"--dettato-native-trace",work/"models",wav,evidence/(label+".mid")],
                        evidence,label,kernel)
        arm(evidence,label,kernel)
    require(ev.digest(wav)==lane.SMOKE and ev.verify_models(work/"models")==models
            and ev.digest(host)==binding["sha256"], "Inputs changed")
    result=readback(evidence)
    ev.write_json(evidence/"lane-cpu-panel-result.json",result)
    print("LANE_CPU_PANEL_MEASURED",json.dumps(result["kernels"]),flush=True)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action",choices=("measure","readback"))
    parser.add_argument("--work",type=Path)
    parser.add_argument("--host",type=Path)
    parser.add_argument("--host-receipt",type=Path)
    parser.add_argument("--evidence",type=Path)
    args=parser.parse_args()
    if args.action=="measure":
        measure(args.work,args.host,args.host_receipt)
    else:
        canonical=lambda value:json.dumps(value,sort_keys=True,separators=(",",":"),allow_nan=False)
        require(canonical(readback(args.evidence))==canonical(scope.read_json(args.evidence/"lane-cpu-panel-result.json")),
                "Independent CPU panel readback differs")
        print("LANE_CPU_PANEL_READBACK_PASS",flush=True)
