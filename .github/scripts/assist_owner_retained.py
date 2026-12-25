"""Bind ordinary Assist observations to the unchanged final retained Portable.

The run action requires actual Windows. The detached verify action reads the
package, UIA transcript, captures and real saved-review bytes without PE launch.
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


def verify(output, pin, closure):
    package = retained.staged_inputs(output, pin, closure)
    exit_row = retained.parse((output / "exit.json").read_bytes())
    retained.need(set(exit_row) == {"code", "elapsed_ms"} and type(exit_row["code"]) is int
                  and exit_row["code"] == 0 and type(exit_row["elapsed_ms"]) is int
                  and 0 < exit_row["elapsed_ms"] <= 320000,
                  "Ordinary Assist native workload failed or exceeded its bound")
    sys.path.insert(0, str(retained.ROOT / "rust/baseline/tools"))
    import assist_owner_receipt as reader
    # Only hash the exact retained PE here. Detached Linux readback cannot
    # launch it or synthesize missing native observations.
    with tempfile.TemporaryDirectory(prefix="pianino-assist-readback-") as temporary:
        exe, bank = Path(temporary) / "Pianino_Studio.exe", Path(temporary) / "bank.bin"
        exe.write_bytes(package.files["Pianino_Studio.exe"])
        bank.write_bytes(package.files["bank.bin"])
        native = reader.verify(output / "native", exe, bank, pin["source_commit"])
    retained.need(native["normal_studio_entry"] is True, "Ordinary Home/Library route is absent")
    return dict(schema="pianino.retained-c4.assist-owner.v1", passed=True,
        source_commit=pin["source_commit"], source_tree=pin["source_tree"],
        proof_commit=closure["proof_commit"], producer=pin["producer"], portable=pin["portable"],
        portable_files=15, normal_studio_entry=True, retained_portable=True,
        rebuilt=False, production_changed=False, fixture_clocked_output=True,
        native_readback=native, physical_input=False, physical_sound=False, physical_game=False,
        full_tz_accepted=False, production_acceptance=False, forced_completion=False,
        evidence={name: retained.record(output / name) for name in (
            "source-binding.json", "producer-api.json", "inventory-before.json", "inventory-after.json",
            "stdout.log", "stderr.log", "exit.json", "native/check.json",
            "native/accessibility-client-transcript.jsonl")})


def run(work, output, pin, closure):
    retained.need(sys.platform == "win32", "Ordinary Assist workload requires actual Windows")
    package, bundle = retained.stage(work, output, pin, closure)
    script = retained.ROOT / "rust/baseline/tools/assist_owner_window.py"
    command = [sys.executable, "-B", str(script), str(bundle / "Pianino_Studio.exe"),
               str(bundle / "bank.bin"), str(output / "native"), pin["source_commit"]]
    started, code = time.monotonic(), "not_started"
    try:
        with (output / "stdout.log").open("xb") as stdout, (output / "stderr.log").open("xb") as stderr:
            process = subprocess.Popen(command, cwd=retained.ROOT, stdout=stdout, stderr=stderr,
                env=dict(os.environ, PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1"))
            try:
                code = process.wait(timeout=300)
            except subprocess.TimeoutExpired:
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                               capture_output=True, timeout=15, check=False)
                process.wait(timeout=15)
                code = "timeout"
    finally:
        retained.write(output / "exit.json", dict(code=code,
                       elapsed_ms=round((time.monotonic() - started) * 1000)))
        retained.finish_stage(bundle, output, package)
    retained.need(code == 0, "Ordinary Assist native route failed; original evidence retained")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("run", "verify"))
    parser.add_argument("--proof-commit", required=True)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    pin, closure = retained.load_binding(args.proof_commit)
    if args.action == "run":
        retained.need(args.work is not None, "Downloaded work directory required")
        run(args.work.absolute(), args.output.absolute(), pin, closure)
    else:
        retained.need(args.report is not None, "New detached report path required")
        result = verify(args.output.absolute(), pin, closure)
        retained.write(args.report, result)
        print(json.dumps(dict(passed=True, source_commit=pin["source_commit"],
                              normal_studio_entry=True, retained_portable=True)))


if __name__ == "__main__":
    main()
