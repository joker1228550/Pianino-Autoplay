"""Exercise the native durable queue with the already pinned reference render.
No live devices, downloads or user files. The same MIDI is then played by
the existing Windows window suite. Compare its bytes, not just note counts.
"""
import hashlib
import json
import subprocess
import sys
from pathlib import Path

from profile_plan import require, snapshot

ID = "00000000000000000000000000000088"
OTHER = "00000000000000000000000000000089"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def command(exe, *args, code=0):
    proc = subprocess.run([str(exe), *map(str, args)], capture_output=True,
                          encoding="utf-8", errors="strict", timeout=180)
    require(proc.returncode == code, f"Native queue exit {proc.returncode}, expected {code}: {proc.stderr[-400:]}")
    require("PN_PRIVATE_SOURCE" not in proc.stdout and "PN_PRIVATE_SOURCE" not in proc.stderr,
            "Private source path escaped")
    return proc.stdout


def run(exe, model, wav, expected, queue, output):
    source = wav.read_bytes()
    fixture = expected.read_bytes()
    input_sha = digest(source)
    command(exe, "--recognition-init", queue)
    plan = command(exe, "--recognition-plan", queue, wav)
    require(f"input.sha256={input_sha}\n" in plan and "writes=none\n" in plan, "Wrong source proposal")
    command(exe, "--recognition-add", queue, ID, wav, "0" * 64, code=3)
    require(not list((queue / "jobs").iterdir()), "Wrong SHA wrote a task")
    command(exe, "--recognition-add", queue, ID, wav, input_sha)
    command(exe, "--recognition-add", queue, OTHER, wav, input_sha, code=3)
    job = queue / "jobs" / ID
    require((job / "input.wav").read_bytes() == source, "Input snapshot differs")
    queued = command(exe, "--recognition-list", queue)
    require(f"job={ID};attempt=1;status=queued;current=true\n" in queued, "Missing queued state")
    first = job / "attempts/00000001"
    require(not (first / "started.manifest").exists(), "Automatic inference started")
    command(exe, "--recognition-cancel", queue, ID, 1)
    command(exe, "--recognition-run", queue, ID, 1, model, code=3)
    require(not (first / "transcription.mid").exists(), "Cancelled attempt published MIDI")
    command(exe, "--recognition-retry", queue, ID, 1)
    command(exe, "--recognition-run", queue, ID, 1, model, code=3)
    before = snapshot(first)
    # Detach the source name before inference. The worker reads only the
    # explicitly committed WAV image. Restore the fixture for other tests.
    hidden = wav.with_name("PN_PRIVATE_SOURCE-detached.wav")
    require(not hidden.exists(), "Occupied fixture path")
    wav.rename(hidden)
    try:
        result = command(exe, "--recognition-run", queue, ID, 2, model)
    finally:
        hidden.rename(wav)
    require("status=ready\n" in result, "Reference inference failed")
    second = job / "attempts/00000002"
    midi = second / "transcription.mid"
    actual = midi.read_bytes()
    require(actual == fixture, "Queued model MIDI differs from pinned reference")
    checked = command(exe, "--recognition-check-result", queue, ID, 2)
    require("status=verified\n" in checked and "notes=53\n" in checked and
            f"result.sha256={digest(actual)}\n" in checked, "Wrong verified result")
    marker = (second / "outcome.manifest").read_text(encoding="utf-8")
    require(f"result.sha256={digest(actual)}\n" in marker and
            f"job.sha256={digest((job / 'job.manifest').read_bytes())}\n" in marker and
            "attempt=2\n" in marker and "status=ready\n" in marker,
            "Outcome not bound to immutable job")
    state = snapshot(queue)
    command(exe, "--recognition-run", queue, ID, 2, model, code=3)
    command(exe, "--recognition-retry", queue, ID, 2, code=3)
    command(exe, "--recognition-recover", queue, ID, 2, code=3)
    require(snapshot(queue) == state and snapshot(first) == before,
            "Terminal or earlier attempt was modified")
    midi.write_bytes(actual[:-1] + bytes([actual[-1] ^ 1]))
    command(exe, "--recognition-check-result", queue, ID, 2, code=3)
    midi.write_bytes(actual)
    command(exe, "--recognition-check-result", queue, ID, 2)
    exported = queue.with_name("Native-recognition-export")
    command(exe, "--recognition-export-result", queue, ID, 2, "0" * 64, exported, code=3)
    require(not exported.exists(), "Wrong result hash wrote an export")
    command(exe, "--recognition-export-result", queue, ID, 2, digest(actual), exported)
    receipt = digest((exported / "recognition-result.manifest").read_bytes())
    require(set(p.name for p in exported.iterdir()) ==
            {"job.manifest", "transcription.mid", "recognition-result.manifest"}, "Unexpected private attachment")
    command(exe, "--recognition-export-result", queue, ID, 2, digest(actual), exported, code=3)
    offline = queue.with_name("Native-recognition-offline")
    queue.rename(offline)
    try:
        checked = command(exe, "--recognition-check-export", exported, receipt)
        require("status=verified-export\n" in checked, "Detached export verification failed")
        with output.open("xb") as file:
            file.write((exported / "transcription.mid").read_bytes())
    finally:
        offline.rename(queue)
    require(output.read_bytes() == fixture and wav.read_bytes() == source, "Export or original source changed")
    print("M1_NATIVE_RECOGNITION_PASS exact pinned Basic Pitch MIDI, 53 notes, cancel/retry, detached input, tamper and no overwrite")
    return {"passed": True, "notes": 53, "source_sha256": input_sha,
            "result_sha256": digest(actual), "attempts": 2,
            "explicit_only": True, "detached_input": True,
            "stale_and_tamper_refused": True}


if __name__ == "__main__":
    exe, model, wav, expected, queue, output, proof = (Path(p).resolve() for p in sys.argv[1:])
    result = run(exe, model, wav, expected, queue, output)
    with proof.open("x", encoding="utf-8") as file:
        json.dump(result, file, indent=2)
        file.write("\n")
