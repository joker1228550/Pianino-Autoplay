#!/usr/bin/env python3
"""Measure read-only plan/inspection on actual child processes and fixed PCM.
No inference, source rewrite or simulated memory counters. Publication is
tested separately in fresh fixture directories, never a user queue.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import struct
import subprocess
import tempfile
import time

import recognition_input_efficiency as perf
from dettato_eval import require


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1024*1024), b""):
            h.update(block)
    return h.hexdigest()


def pcm_file(path, rate, seconds):
    frames = rate * seconds
    size = frames * 4
    header = struct.pack("<4sI4s4sIHHIIHH4sI", b"RIFF", size+36,
                         b"WAVE", b"fmt ", 16, 1, 2, rate, rate*4, 4, 16,
                         b"data", size)
    block = b"".join(struct.pack("<hh", i % 2001 - 1000, 1000 - i % 2001)
                     for i in range(8192))
    with path.open("xb") as f:
        f.write(header)
        remaining = size
        while remaining:
            count = min(remaining, len(block))
            f.write(block[:count])
            remaining -= count


def run(host, args):
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        start = time.perf_counter_ns()
        child = subprocess.Popen([str(host), *map(str, args)], stdout=out, stderr=err)
        deadline = time.monotonic() + 180
        peak = 0
        try:
            if os.name == "nt":
                handle = int(child._handle)
                while child.poll() is None:
                    peak = max(peak, perf.memory(handle))
                    require(time.monotonic() < deadline, "Planning timeout")
                    time.sleep(.002)
                peak = max(peak, perf.memory(handle))
                cpu = perf.cpu_time(handle)
            else:
                while True:
                    pid, status, usage = os.wait4(child.pid, os.WNOHANG)
                    if pid:
                        child.returncode = os.waitstatus_to_exitcode(status)
                        peak = usage.ru_maxrss * 1024
                        cpu = round((usage.ru_utime + usage.ru_stime) * 1e9)
                        break
                    require(time.monotonic() < deadline, "Planning timeout")
                    time.sleep(.002)
        finally:
            if child.returncode is None:
                child.kill()
                child.wait(timeout=10)
        wall = time.perf_counter_ns() - start
        require(out.tell() <= 65536 and err.tell() <= 65536, "Unbounded plan output")
        err.seek(0)
        require(child.returncode == 0 and peak > 0, f"Planning failed: {err.read()[-2000:]!r}")
        out.seek(0)
        return out.read(), dict(wall_ns=wall, cpu_ns=cpu, peak_bytes=peak)


def inventory(root):
    return {p.relative_to(root).as_posix(): digest(p) for p in root.rglob("*") if p.is_file()}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("baseline", type=Path)
    p.add_argument("candidate", type=Path)
    p.add_argument("work", type=Path)
    a = p.parse_args()
    hosts = [a.baseline.resolve(strict=True), a.candidate.resolve(strict=True)]
    a.work.mkdir(parents=True, exist_ok=False)
    queue = a.work / "queue"
    run(hosts[0], ["--recognition-init", queue])
    initial = inventory(queue)
    cases = []
    for rate, seconds in ((44100, 300), (96000, 600)):
        source = a.work / f"native-{rate}.wav"
        pcm_file(source, rate, seconds)
        source_hash = digest(source)
        for label, args in (
            ("whole", ["--recognition-plan", queue, source]),
            ("range", ["--recognition-range-plan", queue, source, "1000001",
                       str((seconds-1)*1000000+1)]),
            ("inspect", ["--recognition-source-inspect", source, "1000001",
                         str((seconds-1)*1000000+1)]),
        ):
            samples = [[], []]
            expected = None
            for pair in range(3):
                for arm in (pair%2, 1-pair%2):
                    raw, metrics = run(hosts[arm], args)
                    if expected is None:
                        expected = raw
                    require(raw == expected, "Changed canonical plan or inspection receipt")
                    require(inventory(queue) == initial, "Read-only plan wrote to queue")
                    samples[arm].append(metrics)
            before, after = ({k:statistics.median(x[k] for x in arm)
                              for k in ("wall_ns","cpu_ns","peak_bytes")} for arm in samples)
            cases.append(dict(rate=rate, seconds=seconds, mode=label, source_sha256=source_hash,
                              receipt_sha256=hashlib.sha256(expected).hexdigest(),
                              exact_receipt=True, baseline=before, candidate=after,
                              ratios={k:after[k]/before[k] if before[k] else None for k in before}))
        require(digest(source) == source_hash, "Source changed")
    # Publication uses fresh directories and the exact parent plan digest.
    # Compare all files, not just the displayed success receipt. The largest
    # source is still fixed; no user data or actual inference enters the test.
    publication = []
    for rate, seconds in ((44100, 300), (96000, 600)):
        source = a.work / f"native-{rate}.wav"
        source_hash = digest(source)
        for mode in ("whole", "range"):
            samples = []
            stores = []
            receipts = []
            for arm in (0, 1):
                target = a.work / f"publish-{rate}-{mode}-{arm}"
                run(hosts[arm], ["--recognition-init", target])
                if mode == "whole":
                    raw, _ = run(hosts[arm], ["--recognition-plan", target, source])
                    approval = next(x.split(b"=", 1)[1].decode() for x in raw.splitlines()
                                    if x.startswith(b"input.sha256="))
                    args = ["--recognition-add", target, "1"*32, source, approval]
                else:
                    start, end = "1000001", str((seconds-1)*1000000+1)
                    raw, _ = run(hosts[arm], ["--recognition-range-plan", target, source, start, end])
                    approval = next(x.split(b"=", 1)[1].decode() for x in raw.splitlines()
                                    if x.startswith(b"plan.sha256="))
                    args = ["--recognition-range-add", target, "1"*32, source, approval, start, end]
                receipt, counters = run(hosts[arm], args)
                samples.append(counters)
                receipts.append(receipt)
                stores.append(inventory(target))
            require(receipts[0] == receipts[1] and stores[0] == stores[1],
                    "Published queue or receipt changed")
            require(digest(source) == source_hash, "Publication changed the source")
            publication.append(dict(rate=rate, seconds=seconds, mode=mode,
                exact_published_files=True, files=len(stores[0]), baseline=samples[0],
                candidate=samples[1], source_sha256=source_hash,
                ratios={k:samples[1][k]/samples[0][k] if samples[0][k] else None
                        for k in samples[0]}))
    report = dict(schema="pianino.recognition-streaming-plan-ab.v1",
                  baseline_sha256=digest(hosts[0]), candidate_sha256=digest(hosts[1]),
                  cases=cases, publication=publication, measured_plan_processes=36,
                  measured_add_processes=8, inference_runs=0,
                  source_unchanged=True, queue_unchanged=True, release_accepted=False)
    (a.work/"check.json").write_text(json.dumps(report,indent=2)+"\n", encoding="utf-8")
    print(json.dumps(report), flush=True)


if __name__ == "__main__":
    main()
