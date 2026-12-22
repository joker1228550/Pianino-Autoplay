"""A/B exact durable input plan and publish, on real native worker processes.

The baseline is built from the immutable parent of the optimization. The
fixtures are synthetic PCM, not a quality-admission corpus. Measure elapsed
wall time, process CPU and peak working set/RSS separately. No models run.
"""
from array import array
import ctypes as C
import hashlib
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time
import wave

from recognition_options_receipt import BASIC_DEFAULT


def require(ok, message):
    if not ok:
        raise AssertionError(message)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def file_digest(path):
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def snapshot(root):
    return {str(p.relative_to(root)).replace("\\", "/"): [p.stat().st_size, file_digest(p)]
            for p in sorted(root.rglob("*")) if p.is_file()}


def command(exe, *args):
    p = subprocess.run([str(exe), *map(str, args)], capture_output=True, timeout=240)
    require(p.returncode == 0, f"Worker failed: {p.stderr[-1500:]!r}")
    return p.stdout.replace(b"\r\n", b"\n")


if os.name == "nt":
    from ctypes import wintypes as W

    class Counters(C.Structure):
        _fields_ = [("cb", W.DWORD), ("PageFaultCount", W.DWORD)] + [
            (name, C.c_size_t) for name in
            ("PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage",
             "QuotaPagedPoolUsage", "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage",
             "PagefileUsage", "PeakPagefileUsage", "PrivateUsage")]

    ps = C.WinDLL("psapi", use_last_error=True)
    get_mem = ps.GetProcessMemoryInfo
    get_mem.argtypes = (W.HANDLE, C.POINTER(Counters), W.DWORD)
    get_mem.restype = W.BOOL
    kernel = C.WinDLL("kernel32", use_last_error=True)
    get_times = kernel.GetProcessTimes
    get_times.argtypes = (W.HANDLE,) + (C.POINTER(W.FILETIME),) * 4
    get_times.restype = W.BOOL

    def memory(handle):
        counters = Counters()
        counters.cb = C.sizeof(counters)
        return int(counters.PeakWorkingSetSize) if get_mem(handle, C.byref(counters), counters.cb) else 0

    def cpu_time(handle):
        stamps = [W.FILETIME() for _ in range(4)]
        require(get_times(handle, *(C.byref(x) for x in stamps)), "Cannot read process CPU")
        return sum((x.dwHighDateTime << 32) | x.dwLowDateTime for x in stamps[2:]) * 100


def measured(exe, *args):
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        t0 = time.perf_counter_ns()
        p = subprocess.Popen([str(exe), *map(str, args)], stdout=out, stderr=err)
        deadline = time.monotonic() + 240
        peak = 0
        try:
            if os.name == "nt":
                handle = int(p._handle)
                while p.poll() is None:
                    peak = max(peak, memory(handle))
                    if time.monotonic() > deadline:
                        raise TimeoutError("Worker")
                    time.sleep(.005)
                peak = max(peak, memory(handle))
                cpu_ns = cpu_time(handle)
            else:
                while True:
                    pid, status, usage = os.wait4(p.pid, os.WNOHANG)
                    if pid:
                        p.returncode = os.waitstatus_to_exitcode(status)
                        peak = usage.ru_maxrss * 1024
                        cpu_ns = round((usage.ru_utime + usage.ru_stime) * 1e9)
                        break
                    if time.monotonic() > deadline:
                        raise TimeoutError("Worker")
                    time.sleep(.005)
        finally:
            if p.returncode is None:
                p.kill()
                p.wait(timeout=10)
        wall_ns = time.perf_counter_ns() - t0
        err.seek(0)
        require(p.returncode == 0, f"Worker failed: {err.read()[-1500:]!r}")
        require(peak > 0 and cpu_ns >= 0, "Missing OS counters")
        out.seek(0)
        return out.read().replace(b"\r\n", b"\n"), dict(
            wall_ns=wall_ns, cpu_ns=cpu_ns, peak_bytes=peak)


def make_wave(dest, rate, channels, seconds):
    # A deterministic, non-silent PCM16 signal, not an input read from a user.
    period = array("h")
    for i in range(rate):
        a = round(12000 * math.sin(2 * math.pi * 440 * i / rate))
        period.append(a)
        if channels == 2:
            period.append(round(7000 * math.sin(2 * math.pi * 659 * i / rate)))
    if sys.byteorder != "little":
        period.byteswap()
    one_second = period.tobytes()
    with wave.open(str(dest), "wb") as wav:
        wav.setparams((channels, 2, rate, rate * seconds, "NONE", "not compressed"))
        for _ in range(seconds):
            wav.writeframesraw(one_second)


def summary(rows):
    return {k: round(statistics.median(x[k] for x in rows)) for k in rows[0]}


def run(old, new, output):
    output.mkdir(parents=True, exist_ok=False)
    cases = []
    with tempfile.TemporaryDirectory(prefix="pianino-efficiency-") as d:
        root = Path(d)
        for rate, channels, seconds in [(44100, 1, 60), (48000, 2, 60), (96000, 2, 60)]:
            source = root / f"source-{rate}.wav"
            make_wave(source, rate, channels, seconds)
            source_hash = file_digest(source)
            queues = [root / f"queue-{rate}-{tag}" for tag in ("old", "new")]
            workers = [old, new]
            args = []
            for exe, queue in zip(workers, queues):
                command(exe, "--recognition-audio-init", queue)
                args.append(("--recognition-options-plan-inspect", queue, source, 100001,
                             "end", BASIC_DEFAULT))
            # Warm up each distinct executable. Preserve queue content while
            # reading and require byte equality, including canonical hashes.
            before = [snapshot(q) for q in queues]
            expected = [command(exe, *a) for exe, a in zip(workers, args)]
            require(expected[0] == expected[1], "Preflight changed plan or diagnostic bytes")
            plans = [[], []]
            for trial in range(3):
                for i in (trial % 2, 1 - trial % 2):
                    raw, stats = measured(workers[i], *args[i])
                    require(raw == expected[0], "Repeated preflight changed")
                    plans[i].append(stats)
            require([snapshot(q) for q in queues] == before, "Read-only preflight mutated queue")
            canonical = expected[0].split(b"PIANINO-SOURCE-PROBE-1\n", 1)[0]
            approval = canonical.split(b"plan.sha256=", 1)[1].strip().decode("ascii")
            require(len(approval) == 64, "Invalid approval")
            job = approval[:32]
            added = []
            for i in range(2):
                raw, stats = measured(workers[i], "--recognition-options-add", queues[i],
                                      job, source, approval, 100001, "end", BASIC_DEFAULT)
                require(b"status=queued" in raw and b"activation=none" in raw, "Wrong state")
                added.append(stats)
            # Full durable inventories must be identical, not just note
            # counts. No cached or separately transformed PCM is substituted.
            a, b = (snapshot(q) for q in queues)
            require(a == b, "Published job, source or selected PCM differs")
            require(file_digest(source) == source_hash, "Original was altered")
            require(file_digest(queues[1] / "jobs" / job / "source.wav") == source_hash,
                    "Retained source differs")
            old_plan, new_plan = map(summary, plans)
            cases.append(dict(rate=rate, channels=channels, seconds=seconds,
                              source_bytes=source.stat().st_size, source_sha256=source_hash,
                              plan_sha256=digest(expected[0]), exact_plan=True, exact_inventory=True,
                              file_count=len(a), plan_old=old_plan, plan_new=new_plan,
                              plan_trials=plans, add_old=added[0], add_new=added[1]))
            source.unlink()
    report = dict(schema="pianino.input-efficiency.native.v1", baseline_sha256=file_digest(old),
                  candidate_sha256=file_digest(new), cases=cases,
                  counters="Windows peak working-set sampled and final if available"
                  if os.name == "nt" else "Linux wait4 exact per-process max RSS",
                  measured_scope="native preparation and durable Add, no inference",
                  actual_inference=False, musical_quality_admission=False)
    (output / "check.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report))


if __name__ == "__main__":
    require(len(sys.argv) == 4, "baseline worker, candidate worker, proof directory")
    run(*(Path(x).resolve() for x in sys.argv[1:]))
