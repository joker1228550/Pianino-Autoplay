#!/usr/bin/env python3
"""Factorial comparison of both exact Dettato research routes.

Identical binary, PCM, weights, CPU cap and dense kernel. Both paths keep the
existing streaming profile policy. Compare all-four-graph MIDI, segment and
stitch receipts and retain actual OS process counters; no musical-quality or
production-admission claim.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

import dettato_eval as ev
from recognition_transkun_study import stage_track
import recognition_input_efficiency as perf

def measure(host, models, source, output, spectral, postprocess, cap, *, grouping=False):
    env = dict(os.environ, PIANINO_DETTATO_DENSE_KERNEL="wide",
               PIANINO_DETTATO_CPU_LIMIT=str(cap),
               PIANINO_DETTATO_SPECTRAL_SERIAL="0" if spectral else "1",
               PIANINO_DETTATO_SPECTRAL_REPORT="1",
               PIANINO_DETTATO_PROFILE_STREAM="1",
               PIANINO_DETTATO_POSTPROCESS="1" if postprocess else "0",
               PIANINO_DETTATO_POSTPROCESS_REPORT="1",
               PIANINO_DETTATO_LAYER_PROFILE="1",
               PIANINO_DETTATO_GROUPING_OPT="1" if grouping else "0",
               PIANINO_DETTATO_GROUPING_REPORT="1")
    # A dedicated process, bounded output files, and OS CPU/RSS counters.
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        start = time.perf_counter_ns()
        p = subprocess.Popen([str(host), "--dettato-native", str(models), str(source),
                              str(output)], stdout=out, stderr=err, env=env)
        deadline = time.monotonic() + 600
        peak = 0
        try:
            if os.name == "nt":
                handle = int(p._handle)
                while p.poll() is None:
                    peak = max(peak, perf.memory(handle))
                    ev.require(time.monotonic() < deadline, "Inference deadline")
                    time.sleep(.01)
                peak = max(peak, perf.memory(handle))
                cpu = perf.cpu_time(handle)
            else:
                while True:
                    pid, status, usage = os.wait4(p.pid, os.WNOHANG)
                    if pid:
                        p.returncode = os.waitstatus_to_exitcode(status)
                        peak = usage.ru_maxrss * 1024
                        cpu = round((usage.ru_utime + usage.ru_stime) * 1e9)
                        break
                    ev.require(time.monotonic() < deadline, "Inference deadline")
                    time.sleep(.01)
        finally:
            if p.returncode is None:
                p.kill()
                p.wait(timeout=10)
        elapsed = time.perf_counter_ns() - start
        ev.require(err.tell() <= 32 * 1024 * 1024 and out.tell() <= 2 * 1024 * 1024,
                   "Unbounded child diagnostics")
        err.seek(0)
        diagnostics = err.read()
        ev.require(p.returncode == 0 and output.is_file(), f"Inference failed: {diagnostics[-2000:]!r}")
        out.seek(0)
        receipt = json.loads(out.read())
        ev.require(receipt["status"] == "completed" and receipt["notes"] > 0, "Missing real MIDI")
        rows = []
        for line in diagnostics.splitlines():
            if line.startswith(b"{"):
                rows.append(json.loads(line))
        post = [row for row in rows if "postprocess_stage" in row]
        caps = [row["worker_cap"] for row in rows if row.get("stage") == "models_ready"]
        ev.require(len(caps) == 1 and 1 <= caps[0] <= cap, "Missing bounded worker receipt")
        expected = {"profile-endpoints", "occupancy-prefix", "repair-beats", "repair-rows"}
        ev.require(post and expected <= {r["postprocess_stage"] for r in post},
                   "Incomplete actual postprocessing coverage")
        ev.require(all(r["candidate"] is postprocess and 1 <= r["workers"] <= caps[0]
                       and r["worker_cap"] == caps[0] for r in post), "Route identity or worker cap violated")
        if not postprocess:
            ev.require(all(r["workers"] == 1 for r in post), "Serial postprocess route not isolated")
        spectral_rows = [r for r in rows if "spectral_stage" in r]
        ev.require({"hcqt", "pcen", "drums"} <= {r["spectral_stage"] for r in spectral_rows}
                   and all(1 <= r["workers"] <= caps[0] and r["worker_cap"] == caps[0] for r in spectral_rows),
                   "Incomplete spectral execution or worker cap violation")
        if not spectral:
            ev.require(all(r["workers"] == 1 for r in spectral_rows), "Serial spectral route not isolated")
        layer_names = {"grouper_profile_cache", "grouper_occupancy_prefix", "repair_continuous_features"}
        layers = [r for r in rows if r.get("layer_profile") in layer_names]
        ev.require(layer_names <= {r["layer_profile"] for r in layers}
                   and all(r["ok"] is True and r["elapsed_us"] >= 0 for r in layers),
                   "Actual stage measurement missing or failed")
        grouping_rows = [row for row in rows if "grouping_stage" in row]
        if grouping_rows or grouping:
            ev.require({"linkage", "overlap"} <= {r["grouping_stage"] for r in grouping_rows}
                       and all(r["candidate"] is grouping and type(r["rows"]) is int
                               and 0 <= r["rows"] <= 4096 for r in grouping_rows),
                       "Incomplete exact grouping route or wrong candidate")
        ev.require(peak > 0 and cpu >= 0, "Missing process measurements")
        return dict(receipt=receipt, midi_sha256=ev.digest(output), grouping=grouping_rows,
                    segments=[r for r in rows if "segment_info" in r],
                    stitch=[r for r in rows if "stitch_info" in r],
                    postprocess=post, spectral=spectral_rows, worker_cap=caps[0], layers=layers,
                    wall_ns=elapsed, cpu_ns=cpu, peak_bytes=peak,
                    stage_times=[r for r in rows if "stage" in r and "elapsed_ms" in r])


def run(args):
    args.work.mkdir(parents=True, exist_ok=False)
    models = args.work / "dettato"
    models.mkdir()
    for name, revision, filename, size, checksum in ev.pinned_files():
        folder = models / name
        folder.mkdir(exist_ok=True)
        ev.fetch_file("https://huggingface.co/kobimusic/"+name+"/resolve/"+revision+"/"+filename,
                      folder/filename, size, checksum)
    pins = ev.verify_models(models)
    results = []
    for i, track in enumerate(("1759", "2628")):
        folder = args.work / track
        folder.mkdir()
        lock, original, cases = stage_track(folder, track)
        # First pre-frozen labelled excerpt, no selection by outcome.
        case = cases[0]
        source = folder / case["file"]
        before = ev.digest(source)
        variants = {}
        arms = [("reference",False,False,4),("spectral",True,False,4),
                ("postprocess",False,True,4),("combined",True,True,4),
                ("one-worker",True,True,1)]
        # Counterbalance the two recording orders, always same fixed inputs.
        for mode, spectral, postprocess, cap in (arms if i == 0 else list(reversed(arms))):
            variants[mode] = measure(args.host, models, source, folder/(mode+".mid"), spectral, postprocess, cap)
        a = variants["reference"]
        for mode, result in variants.items():
            ev.require(a["receipt"] == result["receipt"] and a["segments"] == result["segments"]
                       and a["stitch"] == result["stitch"] and a["midi_sha256"] == result["midi_sha256"]
                       and (folder/"reference.mid").read_bytes() == (folder/(mode+".mid")).read_bytes(),
                       "Integrated route changed a real model result: "+mode)
            ev.require(result["segments"] and result["stitch"], "Missing segment/stitch diagnostics")
        ev.require(variants["one-worker"]["worker_cap"] == 1, "One-worker reference not isolated")
        ev.require(ev.digest(source) == before == case["source_sha256"], "Input was modified")
        results.append(dict(case=case["id"], classification=case["classification"], seconds=case["seconds"],
                            source_sha256=before, cohort_lock=lock, recording=original,
                            exact_midi=True, exact_segments=True, variants=variants))
    ev.require(ev.verify_models(models) == pins, "Model changed during A/B")
    for case in results:
        reference = case["variants"]["reference"]
        case["ratios"] = {name:{metric: value[metric]/reference[metric]
                             for metric in ("wall_ns","cpu_ns","peak_bytes")}
                          for name,value in case["variants"].items()}
    report = dict(schema="pianino.dettato-integrated-factorial.v1", host_sha256=ev.digest(args.host),
                  cases=results, pins=pins, inference_runs=5*len(results),
                  spectral_parallel_executed=any(r["workers"] > 1 for case in results
                      for r in case["variants"]["combined"]["spectral"]),
                  postprocess_parallel_executed=any(r["workers"] > 1 for case in results
                      for r in case["variants"]["combined"]["postprocess"]),
                  scope="five arms, one run each per fixed recording/OS; not independent musical holdout",
                  default_changed=False, production_release=False)
    ev.require(report["spectral_parallel_executed"] and report["postprocess_parallel_executed"],
               "Combined parallel stages were never actually exercised")
    ev.write_json(args.work/"check.json", report)
    print(json.dumps(report, ensure_ascii=False))

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--host", type=Path, required=True)
    p.add_argument("--work", type=Path, required=True)
    a = p.parse_args()
    a.host = a.host.resolve()
    a.work = a.work.resolve()
    run(a)
