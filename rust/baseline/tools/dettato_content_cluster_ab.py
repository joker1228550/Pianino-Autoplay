#!/usr/bin/env python3
"""Exact original-weight comparison of content row and overlap candidates.

One binary, frozen inputs, original four graphs and bounded CPU workers.
Keep all other graph/kernel options identical. Measure wall/CPU/peak memory,
compare ordered segment, stitch, half-tap, probability and final MIDI bytes.
This is not an independent musical quality or release acceptance claim.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

import dettato_eval as ev
from dettato_queue_acceptance import env as clean_env
import recognition_input_efficiency as perf
from recognition_transkun_study import stage_track

ARMS = ("reference", "candidate")
FIELDS = ("maps", "taps")


def measure(host, models, source, output, arm):
    env = clean_env()
    env.update(PIANINO_DETTATO_CPU_LIMIT="4",
               PIANINO_DETTATO_DENSE_KERNEL="wide",
               PIANINO_DETTATO_PROFILE_STREAM="1",
               PIANINO_DETTATO_POSTPROCESS="0",
               PIANINO_DETTATO_SPECTRAL_SERIAL="1",
               PIANINO_DETTATO_LAYER_PROFILE="1",
               PIANINO_DETTATO_STEM_STREAM="1",
               PIANINO_DETTATO_TAP_FUSED="1",
               PIANINO_DETTATO_TAP_TABLE="0",
               PIANINO_DETTATO_TAP_FINISH_PARALLEL="0",
               PIANINO_DETTATO_HALF_TAP_REPORT="1",
               PIANINO_DETTATO_CONTENT_PARALLEL="1" if arm == "candidate" else "0",
               PIANINO_DETTATO_CLUSTER_FAST="1" if arm == "candidate" else "0",
               PIANINO_DETTATO_CONTENT_REPORT="1",
               PIANINO_DETTATO_CLUSTER_REPORT="1")
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        start = time.perf_counter_ns()
        p = subprocess.Popen([str(host), "--dettato-native", str(models), str(source),
                              str(output)], stdout=out, stderr=err, env=env)
        deadline = time.monotonic() + 900
        peak = 0
        try:
            if os.name == "nt":
                handle = int(p._handle)
                while p.poll() is None:
                    peak = max(peak, perf.memory(handle))
                    ev.require(time.monotonic() < deadline, "Inference deadline")
                    time.sleep(.02)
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
                    time.sleep(.02)
        finally:
            if p.returncode is None:
                p.kill()
                p.wait(timeout=10)
        elapsed = time.perf_counter_ns() - start
        ev.require(err.tell() <= 32*1024*1024 and out.tell() <= 2*1024*1024,
                   "Unbounded child diagnostics")
        out.seek(0)
        err.seek(0)
        diagnostic = err.read()
        ev.require(p.returncode == 0 and output.is_file(), f"Native inference failed: {diagnostic[-2000:]!r}")
        receipt = json.loads(out.read())
        ev.require(receipt["status"] == "completed" and receipt["notes"] > 0,
                   "Missing full native inference result")
        rows = [json.loads(line) for line in diagnostic.splitlines() if line.startswith(b"{")]
    windows = [r for r in rows if r.get("half_tap_proof") is True]
    segments = [r for r in rows if "segment_info" in r]
    stitch = [r for r in rows if "stitch_info" in r]
    ev.require(windows and len(windows) == len(segments) == receipt["segments"] and stitch,
               "Missing exact window/segment receipts")
    for row in windows:
        ev.require(2 <= row["worker_cap"] <= 4
                   and row["table"] is False
                   and row["parallel_finish"] is False,
                   "Wrong actual half conversion/finalization route or cap")
        for key, size in zip(FIELDS, (2, 3)):
            ev.require(len(row[key]) == size and
                       all(re.fullmatch("[0-9a-f]{64}", v) for v in row[key]),
                       "Missing exact tensor digest")
    content = [r for r in rows if r.get("content_attention") is True]
    cluster = [r for r in rows if r.get("cluster_overlap") is True]
    ev.require(content and cluster, "Actual four-graph content/overlap route absent")
    candidate = arm == "candidate"
    ev.require(all(r["candidate"] is candidate
                   and 1 <= r["workers"] <= r["worker_cap"] <= 4
                   and 1 <= r["rows"] <= 1250 for r in content),
               "Incorrect content worker/route identity")
    ev.require(all(r["candidate"] is candidate and type(r["shortcuts"]) is int
                   and 0 <= r["shortcuts"] <= r["local_clusters"] <= 4096
                   and 0 <= r["notes"] <= 4096 for r in cluster),
               "Incorrect overlap route identity")
    if not candidate:
        ev.require(all(r["workers"] == 1 for r in content)
                   and all(r["shortcuts"] == 0 for r in cluster),
                   "Reference not isolated")
    ev.require(peak > 0 and elapsed > 0 and cpu >= 0, "Missing process measurements")
    return dict(receipt=receipt, midi_sha256=ev.digest(output), windows=windows,
                segments=segments, stitch=stitch, wall_ns=elapsed, cpu_ns=cpu,
                peak_bytes=peak, content=content, cluster=cluster)


def run(args):
    args.work.mkdir(parents=True, exist_ok=False)
    models = args.work/"models"
    models.mkdir()
    for name, revision, filename, size, checksum in ev.pinned_files():
        folder = models/name
        folder.mkdir(exist_ok=True)
        ev.fetch_file(f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}",
                      folder/filename, size, checksum)
    pins = ev.verify_models(models)
    evidence = args.work/"evidence"
    evidence.mkdir()
    cases = []
    for i, track in enumerate(("1759", "2628")):
        folder = args.work/track
        folder.mkdir()
        lock, original, inputs = stage_track(folder, track)
        case = inputs[0]
        source = folder/case["file"]
        source_hash = ev.digest(source)
        variants = {}
        order = ARMS if i == 0 else tuple(reversed(ARMS))
        for arm in order:
            result = measure(args.host, models, source, evidence/f"{track}-{arm}.mid", arm)
            variants[arm] = result
            ev.write_json(evidence/f"{track}-{arm}.json", result)
        ref = variants["reference"]
        for arm in ARMS[1:]:
            other = variants[arm]
            for key in ("receipt", "segments", "stitch", "midi_sha256"):
                ev.require(ref[key] == other[key], f"{track}: {arm} changed {key}")
            ev.require([(r["maps"],r["taps"]) for r in ref["windows"]] ==
                       [(r["maps"],r["taps"]) for r in other["windows"]],
                       f"{track}: {arm} changed probability or half-tap bits")
            ev.require([(r["rows"],r["width"],r["inner"],r["heads"]) for r in ref["content"]] ==
                       [(r["rows"],r["width"],r["inner"],r["heads"]) for r in other["content"]],
                       "Changed actual content geometry")
            ev.require([(r["notes"],r["local_clusters"]) for r in ref["cluster"]] ==
                       [(r["notes"],r["local_clusters"]) for r in other["cluster"]],
                       "Changed actual overlap geometry")
            ev.require((evidence/f"{track}-reference.mid").read_bytes() ==
                       (evidence/f"{track}-{arm}.mid").read_bytes(), "MIDI differs")
        ev.require(ev.digest(source) == source_hash == case["source_sha256"], "Input changed")
        cases.append(dict(case=case["id"], source_sha256=source_hash, cohort_lock=lock,
                          recording=original, variants=variants, exact_tensors=True,
                          exact_midi=True, seconds=case["seconds"]))
    ev.require(ev.verify_models(models) == pins, "Pinned weights changed")
    ev.require(any(r["workers"] > 1 for case in cases
                   for r in case["variants"]["candidate"]["content"]),
               "No parallel content attention exercised")
    ev.require(any(r["shortcuts"] > 0 for case in cases
                   for r in case["variants"]["candidate"]["cluster"]),
               "No one-sided overlap exercised")
    result = dict(schema="pianino.dettato.content-cluster-ab.v1", host_sha256=ev.digest(args.host),
                  pins=pins, cases=cases, original_graphs=True, release_accepted=False,
                  musical_quality_admission=False)
    ev.write_json(evidence/"check.json", result)
    print(json.dumps(result, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--host", type=lambda value: Path(value).resolve(), required=True)
    p.add_argument("--work", type=lambda value: Path(value).resolve(), required=True)
    run(p.parse_args())
