"""Run the original 50/1000-cycle strict screen on an exact retained Portable.

No workload, delay, metric, threshold or original strict reader is changed.
Completed failures remain failures; their original raw observations are retained.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import retained_c4 as retained


def original_readers(reader, args, steady):
    diagnosis = reader.verify(*args, steady=steady, diagnose=True)
    refusal, strict = None, None
    try:
        strict = reader.verify(*args, steady=steady)
    except ValueError as error:
        retained.need(diagnosis["passed"] is False
                      and str(error) == "recomputed settled resource limit failed",
                      "Unexpected original strict reader failure: " + str(error))
        refusal = str(error)
    retained.need((strict is not None) is diagnosis["passed"],
                  "Diagnostic and strict resource readers disagree")
    return diagnosis, strict, refusal


def verify(output, pin, closure, mode):
    package = retained.staged_inputs(output, pin, closure)
    sys.path.insert(0, str(retained.ROOT / "rust/baseline/tools"))
    import diagnostic_cycle_receipt as reader
    from diagnostic_export_receipt import sources, row
    raw = retained.parse((output / "window/diagnostic-export/cycles.json").read_bytes())
    expected_sources = [row(name, (retained.ROOT / name).read_bytes()) for name in sources()]
    retained.need(raw.get("source_files") == expected_sources, "Original producer source closure differs")
    retained.need(raw.get("worker_sha256") == retained.digest(package.files["pianino-profile.exe"])
                  and raw.get("bank_sha256") == retained.digest(package.files["bank.bin"]),
                  "Native companion or bank differs from retained package")
    exit_row = retained.parse((output / "exit.json").read_bytes())
    retained.need(set(exit_row) == {"code", "elapsed_ms", "mode"} and exit_row["mode"] == mode
                  and type(exit_row["code"]) is int and exit_row["code"] in (0, 1)
                  and type(exit_row["elapsed_ms"]) is int
                  and 0 <= exit_row["elapsed_ms"] <= (1240000 if mode == "steady" else 220000),
                  "Native wrapper timed out or did not finish normally")
    # The detached reader needs only the exact executable bytes for its hash.
    # This temporary file is never launched and is removed on exit.
    with tempfile.TemporaryDirectory(prefix="pianino-resource-readback-") as temporary:
        exe = Path(temporary) / "Pianino_Studio.exe"
        exe.write_bytes(package.files["Pianino_Studio.exe"])
        args = (output / "window/diagnostic-export", pin["source_commit"], exe)
        diagnosis, strict, refusal = original_readers(reader, args, mode == "steady")
    retained.need(exit_row["code"] == (0 if diagnosis["passed"] else 1),
                  "Native exit contradicts original strict resource result")
    return dict(schema="pianino.retained-c4.resources.v1", passed=diagnosis["passed"],
                source_commit=pin["source_commit"], source_tree=pin["source_tree"],
                proof_commit=closure["proof_commit"], producer=pin["producer"],
                portable=pin["portable"], portable_files=15, mode=mode,
                rebuilt=False, production_changed=False, workload_changed=False,
                thresholds_changed=False, screen=diagnosis, strict_screen=strict, strict_refusal=refusal,
                root_cause_proven=False, full_T34_accepted=False,
                physical_input=False, physical_audio=False, physical_game=False,
                evidence={name: retained.record(output / name) for name in
                          ("source-binding.json", "producer-api.json", "inventory-before.json",
                           "inventory-after.json", "stdout.log", "stderr.log", "exit.json")})


def run(work, output, pin, closure, mode):
    retained.need(sys.platform == "win32", "Resource workload requires actual Windows")
    package, bundle = retained.stage(work, output, pin, closure)
    window = output / "window"
    window.mkdir()
    script = retained.ROOT / "rust/baseline/tools/diagnostic_close_cycles.py"
    command = [sys.executable, "-B", str(script), str(bundle / "Pianino_Studio.exe"),
               str(bundle / "bank.bin"), str(window), pin["source_commit"]]
    if mode == "steady":
        command.append("--steady")
    started, code = time.monotonic(), "not_started"
    try:
        with (output / "stdout.log").open("xb") as stdout, (output / "stderr.log").open("xb") as stderr:
            process = subprocess.Popen(command, cwd=retained.ROOT, stdout=stdout, stderr=stderr,
                                       env=dict(os.environ, PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1"))
            try:
                # Original workload bounds are 180/1200 s. This extra window
                # permits its own cleanup and evidence finalization only.
                code = process.wait(timeout=1220 if mode == "steady" else 200)
            except subprocess.TimeoutExpired:
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                               capture_output=True, timeout=15, check=False)
                process.wait(timeout=15)
                code = "timeout"
    finally:
        retained.write(output / "exit.json", dict(code=code, mode=mode,
                       elapsed_ms=round((time.monotonic() - started) * 1000)))
        retained.finish_stage(bundle, output, package)
    retained.need(code == 0, "Original native resource screen failed; actual evidence retained")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("run", "verify"))
    parser.add_argument("--proof-commit", required=True)
    parser.add_argument("--mode", choices=("short", "steady"), required=True)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    pin, closure = retained.load_binding(args.proof_commit)
    if args.action == "run":
        retained.need(args.work is not None, "Downloaded work directory required")
        run(args.work.absolute(), args.output.absolute(), pin, closure, args.mode)
    else:
        retained.need(args.report is not None, "A new detached report path is required")
        result = verify(args.output.absolute(), pin, closure, args.mode)
        retained.write(args.report, result)
        retained.need(result["passed"], "Original strict resource screen remains failed; refusal report retained")
        print(json.dumps(dict(passed=True, mode=args.mode, source_commit=pin["source_commit"], rebuilt=False)))


if __name__ == "__main__":
    main()
