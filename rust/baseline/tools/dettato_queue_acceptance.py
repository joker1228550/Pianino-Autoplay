#!/usr/bin/env python3
"""Real pinned Dettato model, actual native queue and forced process restart.

This diagnostic is separate from the synthetic worker fixtures. It uses a
two-segment test signal, never user audio. No original weights or input WAV
are included in artifacts. The same release host is used for direct inference;
the queue must restore the first committed segment, not recompute it.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

from dettato_eval import (LOCK, compare, digest, fixture, inspect_native_smf, match_notes,
                          note, offset_ok, pinned_files, fetch_file, require, verify_models, write_json)

RATE = 16000
SECONDS = 17.0
LIMIT = 1500
TRUTH = [
    note(.25, .75, 60),
    note(7.5, 8.1, 64),
    note(15.25, 16.12, 67),
    note(16.35, 16.85, 72),
]
COMPUTED = "stage=segment;done=1;total=2;source=computed"
SECOND_STARTED = "stage=Transcriber;segment=2;total=2"
RESTORED = "stage=segment;done=1;total=2;source=restored"
SECOND_DONE = "stage=segment;done=2;total=2;source=computed"


def line_set(text):
    return set(text.splitlines())


def values(text):
    out = {}
    for line in text.splitlines():
        if "=" in line and ";" not in line:
            k, v = line.split("=", 1)
            require(k not in out, "Duplicate receipt field: " + k)
            out[k] = v
    return out


def check_progress(text, expected):
    found = [line for line in text.splitlines() if line.startswith("stage=segment;")]
    require(found == expected, "Unexpected committed/restored segment sequence: " + repr(found))


def sha_field(value, label):
    require(isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value),
            "Invalid receipt SHA: " + label)
    return value


def immutable_files(directory):
    rows = {}
    for p in sorted(directory.rglob("*")):
        require(not p.is_symlink(), "Unexpected redirected queue entry")
        if p.is_file():
            rows[p.relative_to(directory).as_posix()] = digest(p)
    return rows


def env():
    result = dict(os.environ, PYTHONUTF8="1", HF_HUB_OFFLINE="1")
    for key in ("DENSE_KERNEL", "CPU_LIMIT", "LAYER_PROFILE", "GRU_BATCH",
                "CONV_PANEL", "ATTENTION_PANEL", "LANE_FUSED", "LANE_PLAN", "LANE_PANEL", "NOTE_PANEL", "TAP_FUSED", "STEM_STREAM", "GRID_RELEASE", "PROFILE_STREAM", "CLUSTER_PARALLEL", "REPAIR_PARALLEL", "PARTITION_PROBE", "GLOBAL_PROBE"):
        result.pop("PIANINO_DETTATO_" + key, None)
    return result


def command(evidence, name, argv, code=0, timeout=120):
    started = time.monotonic()
    stdout, stderr = [evidence / (name + suffix) for suffix in (".stdout.txt", ".stderr.txt")]
    with stdout.open("xb") as out, stderr.open("xb") as err:
        run = subprocess.run([str(x) for x in argv], stdout=out, stderr=err,
                             timeout=timeout, env=env())
    elapsed = time.monotonic() - started
    write_json(evidence / (name + ".measurement.json"),
               dict(exit_code=run.returncode, wall_seconds=elapsed))
    require(run.returncode == code,
            f"{name} exit {run.returncode}, expected {code}: {stderr.read_text(encoding='utf-8', errors='replace')[-500:]}")
    return stdout.read_text(encoding="utf-8"), elapsed


def seam_quality(truth, notes, seconds, seam=16.):
    """Check actual musical events, not just equality of two executions.

    This fixture has four distinct attacks, one note crossing the seam,
    and an independently annotated attack after it. No real-audio claim.
    """
    require(0 < seam < seconds, "Invalid seam")
    metrics = compare(truth, notes)
    pairs = dict(match_notes(truth, notes))
    crossing = []
    for i, expected in enumerate(truth):
        if not expected["on"] < seam < expected["off"]:
            continue
        predicted = notes[pairs[i]] if i in pairs else None
        crossing.append(dict(truth_index=i, pitch=expected["pitch"],
                             matched=predicted is not None,
                             continuous=predicted is not None and predicted["on"] < seam < predicted["off"],
                             offset_within_tolerance=predicted is not None and offset_ok(expected, predicted),
                             onset_error_ms=None if predicted is None else 1000*(predicted["on"]-expected["on"]),
                             offset_error_ms=None if predicted is None else 1000*(predicted["off"]-expected["off"])))
    post = [i for i, n in enumerate(truth) if n["on"] >= seam]
    pre = [i for i, n in enumerate(truth) if n["on"] < seam]
    extras = [n for j, n in enumerate(notes) if j not in set(pairs.values())]
    passed = (bool(crossing) and bool(post) and all(r["continuous"] for r in crossing)
              and all(i in pairs for i in pre + post) and not extras)
    return dict(passed=passed, seam_seconds=seam, metrics=metrics, crossing_notes=crossing,
                matched_before=sum(i in pairs for i in pre), expected_before=len(pre),
                matched_after=sum(i in pairs for i in post), expected_after=len(post),
                unmatched_predictions=extras, quality_scope="synthetic-two-segment")


def prepare(work):
    work.mkdir()
    (work / "evidence").mkdir()
    models = work / "models"
    models.mkdir()
    for model, _, _, _ in __import__("dettato_eval").PINS:
        (models / model).mkdir()
    for model, revision, filename, size, checksum in pinned_files():
        fetch_file(f"https://huggingface.co/kobimusic/{model}/resolve/{revision}/{filename}",
                   models / model / filename, size, checksum)
    rows = verify_models(models)
    write_json(work / "evidence" / "weights.json", dict(
        verified=True, model_lock_sha256=LOCK, files=rows))
    wav = work / "two-segments.wav"
    fixture(wav, RATE, SECONDS, TRUTH)
    write_json(work / "evidence" / "source.json", dict(
        rate=RATE, frames=int(RATE*SECONDS), source_sha256=digest(wav),
        kind="synthetic", segments=2, truth=TRUTH))
    print("M1_DETTATO_QUEUE_PINNED_INPUT_PASS", flush=True)


def interrupt(evidence, worker, root, job_id, models, first_block):
    """Wait for a committed prefix and the next actual model stage.

    stdout is a file, not a pipe (no full-pipe deadlock). The queue worker
    owns its OS lease until the process exits. Kill only this owned child.
    """
    out = evidence / "interrupted.stdout.txt"
    err = evidence / "interrupted.stderr.txt"
    start = time.monotonic()
    with out.open("xb") as stdout, err.open("xb") as stderr:
        proc = subprocess.Popen(
            [str(worker), "--recognition-dettato-run-checkpoint", str(root),
             job_id, "1", str(models)],
            stdout=stdout, stderr=stderr, env=env())
        try:
            while True:
                require(proc.poll() is None, "First worker exited before forced interruption")
                require(time.monotonic()-start < LIMIT, "First segment timed out")
                log = out.read_text(encoding="utf-8", errors="replace")
                if COMPUTED in line_set(log) and SECOND_STARTED in line_set(log):
                    require(first_block.is_file(), "Progress preceded durable checkpoint")
                    # Recovery must fail while the actual model worker owns the lease.
                    command(evidence, "live-recover-refused",
                            [worker, "--recognition-recover", root, job_id, 1], code=3)
                    require(proc.poll() is None, "Worker finished before kill")
                    proc.kill()
                    proc.wait(timeout=30)
                    break
                time.sleep(.05)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=30)
    require(proc.returncode != 0, "Worker did not terminate forcibly")
    log = out.read_text(encoding="utf-8", errors="strict")
    check_progress(log, [COMPUTED])
    require(SECOND_STARTED in line_set(log), "No actual second-segment model stage")
    elapsed = time.monotonic()-start
    write_json(evidence / "interrupted.measurement.json", dict(
        exit_code=proc.returncode, wall_seconds=elapsed, forced=True))
    return elapsed


def probe(work, worker, host, models=None, route_check=None):
    evidence = work / "evidence"
    models = work / "models" if models is None else models
    wav = work / "two-segments.wav"
    verify_models(models)
    source_sha = digest(wav)
    root = work / "queue"
    job_id = source_sha[:32]
    job = root / "jobs" / job_id
    cache = job / "dettato-checkpoints"
    block = cache / "segment-000000.pchk"
    first_attempt = job / "attempts/00000001"
    second_attempt = job / "attempts/00000002"

    def call(name, *args, code=0, timeout=120):
        return command(evidence, name, [worker, *args], code, timeout)[0]

    call("init", "--recognition-dettato-init", root)
    plan = values(call("plan", "--recognition-plan", root, wav))
    require(plan["engine"] == "dettato-native" and plan["input.sha256"] == source_sha
            and int(plan["samples"]) == RATE*int(SECONDS) and plan["writes"] == "none",
            "Wrong native WAV plan")
    added = values(call("add", "--recognition-add", root, job_id, wav, source_sha))
    require(added["attempt"] == "1" and added["status"] == "queued", "Wrong initial attempt")
    require(values(call("absent", "--recognition-dettato-checkpoints", root, job_id, 1))
            ["status"] == "checkpoint-absent", "Unexpected existing checkpoint")
    if route_check is not None:
        route_check(root, job_id, 1, "checkpoint")
    interrupted_seconds = interrupt(evidence, worker, root, job_id, models, block)
    require(not (cache / "segment-000001.pchk").exists()
            and not (first_attempt / "transcription.mid").exists()
            and not (first_attempt / "outcome.manifest").exists(),
            "Interrupted attempt published a final result")
    prefix = immutable_files(cache)
    require(block.read_bytes().startswith(b"PNDTCHK1"), "Invalid real checkpoint envelope")
    require("segment-000000.pchk" in prefix, "Missing committed first segment")
    listing = line_set(call("list-interrupted", "--recognition-list", root))
    require(f"job={job_id};attempt=1;status=running-or-interrupted;current=true" in listing,
            "Queue lost interrupted state")
    recovered = values(call("recover", "--recognition-recover", root, job_id, 1))
    require(recovered["status"] == "interrupted" and recovered["activation"] == "none",
            "Explicit recovery failed")
    require(immutable_files(cache) == prefix, "Recovery modified checkpoint bytes")
    history = immutable_files(first_attempt)
    retry = values(call("retry", "--recognition-retry", root, job_id, 1))
    require(retry["attempt"] == "2" and retry["status"] == "queued", "Wrong retry generation")
    verified = values(call("inspect-prefix", "--recognition-dettato-checkpoints", root, job_id, 2))
    require(verified["status"] == "checkpoint-verified"
            and verified["segments.completed"] == "1" and verified["segments.total"] == "2"
            and verified["writes"] == "none" and immutable_files(cache) == prefix,
            "First real checkpoint could not be verified read-only")

    if route_check is not None:
        route_check(root, job_id, 2, "resume")
    resumed, resume_seconds = command(evidence, "resume",
        [worker, "--recognition-dettato-resume", root, job_id, 2, models], timeout=LIMIT)
    check_progress(resumed, [RESTORED, SECOND_DONE])
    require("stage=Transcriber;segment=1;total=2" not in line_set(resumed)
            and SECOND_STARTED in line_set(resumed)
            and "status=ready" in line_set(resumed) and "activation=none" in line_set(resumed),
            "Resume did not actually skip first inference or failed to finish")
    require(immutable_files(first_attempt) == history, "Retry changed historical attempt")
    after = immutable_files(cache)
    require(all(after.get(k) == v for k, v in prefix.items())
            and "segment-000001.pchk" in after, "Previously committed bytes changed")
    checked = values(call("inspect-complete", "--recognition-dettato-checkpoints", root, job_id, 2))
    require(checked["segments.completed"] == "2" and checked["segments.total"] == "2"
            and checked["writes"] == "none" and immutable_files(cache) == after,
            "Completed checkpoint inspection changed data")
    result = values(call("check-result", "--recognition-check-result", root, job_id, 2))
    midi = second_attempt / "transcription.mid"
    result_sha = sha_field(result["result.sha256"], "queue MIDI")
    outcome_sha = sha_field(result["outcome.sha256"], "queue outcome")
    require(digest(second_attempt / "outcome.manifest") == outcome_sha,
            "Ready result is not bound to the current outcome")
    require(result["status"] == "verified" and int(result["notes"]) > 0
            and int(result["samples"]) == RATE*int(SECONDS)
            and digest(midi) == result_sha, "Native result verification failed")

    # Export only through the actual queue API. Check receipt and exact MIDI.
    export = work / "export"
    exported = values(call("export", "--recognition-export-result",
                           root, job_id, 2, result_sha, export, outcome_sha))
    checked_export = values(call("check-export", "--recognition-check-export",
                                 export, sha_field(exported["receipt.sha256"], "export")))
    require(exported["status"] == "exported" and exported["input-audio"] == "excluded"
            and exported["receipt.sha256"] == outcome_sha
            and exported["activation"] == "none" and checked_export["status"] == "verified-export"
            and checked_export["result.sha256"] == result_sha
            and digest(export / "transcription.mid") == result_sha
            and not list(export.rglob("*.wav")), "Export altered MIDI or included source audio")
    # Independent direct host with the exact same native graph, source and
    # weights. Never compare against synthetic checkpoint bytes.
    direct = evidence / "uninterrupted.mid"
    stdout, direct_seconds = command(evidence, "direct",
        [host, "--dettato-native", models, wav, direct], timeout=LIMIT)
    direct_receipt = json.loads(stdout)
    require(direct_receipt["status"] == "completed" and direct_receipt["engine"] == "dettato-native"
            and direct_receipt["segments"] == 2 and direct_receipt["source_rate"] == RATE
            and direct_receipt["notes"] == int(result["notes"])
            and digest(direct) == result_sha, "Interrupted/restored MIDI differs from fresh inference")
    # Read the exact native subset without importing mido on Windows.
    # Equality of a wrong output would otherwise still pass the queue gate.
    clock = inspect_native_smf(direct.read_bytes(), SECONDS)
    require(len(clock["notes"]) == int(result["notes"]), "Exported MIDI count disagrees")
    quality = seam_quality(TRUTH, clock["notes"], SECONDS)
    write_json(evidence / "two-segment-quality.json", dict(
        source_sha256=source_sha, midi_sha256=result_sha, clock=clock, quality=quality))
    require(quality["passed"], "Synthetic seam lost/duplicated an attack or split a held note")
    require(digest(wav) == source_sha and digest(job / "input.wav") == source_sha,
            "Source bytes changed")
    require(immutable_files(first_attempt) == history and immutable_files(cache) == after,
            "Export/direct run modified historical queue")
    verify_models(models)
    receipt = dict(schema="pianino-dettato-original-queue-v2", passed=True,
        original_weights_verified=True, forced_process_exit=True,
        recovery_while_live_refused=True, restored_segments=1, computed_after_resume=1,
        checkpoint_hashes=after, first_attempt_immutable=True, source_sha256=source_sha,
        exact_midi_sha256=result_sha, notes=int(result["notes"]), segments=2,
        source_clock_verified=True, seam_quality=quality,
        previous_exact_midi_match=(source_sha == "50d11a6e43fe6fe0ed24e12fa74fc0e6a0818e3cbfeedd60f094ad2a6c5ddc8f"
            and result_sha == "f6d3dc5845378eb8ef02be0086d2814aa42c6d82d5fe662f4cb7e0e9efe96127"),
        interrupted_wall_seconds=interrupted_seconds, resume_wall_seconds=resume_seconds,
        direct_wall_seconds=direct_seconds, exported_exact=True,
        input_audio_excluded=True, worker_sha256=digest(worker), host_sha256=digest(host),
        real_recordings_accepted=False, release_accepted=False)
    write_json(evidence / "queue-acceptance.json", receipt)
    print("M1_DETTATO_ORIGINAL_QUEUE_PASS", json.dumps(receipt), flush=True)
    return receipt


def self_test():
    import tempfile
    import wave
    with tempfile.TemporaryDirectory() as name:
        p = Path(name) / "test.wav"
        fixture(p, RATE, SECONDS, TRUTH)
        with wave.open(str(p), "rb") as wav:
            assert (wav.getframerate(), wav.getnframes(), wav.getnchannels()) == (RATE, 272000, 1)
        assert any(n["on"] < 16 < n["off"] for n in TRUTH)
        assert any(n["on"] > 16 for n in TRUTH)
    assert seam_quality(TRUTH, TRUTH, SECONDS)["passed"]
    broken = [dict(n) for n in TRUTH]
    broken[2]["off"] = 16.
    assert not seam_quality(TRUTH, broken, SECONDS)["passed"]
    assert not seam_quality(TRUTH, TRUTH + [note(16., 16.12, 67)], SECONDS)["passed"]
    assert not seam_quality(TRUTH, TRUTH[:-1], SECONDS)["passed"]
    check_progress(COMPUTED + "\n" + SECOND_STARTED, [COMPUTED])
    check_progress(RESTORED + "\n" + SECOND_DONE, [RESTORED, SECOND_DONE])
    for text, expected in ((COMPUTED, [RESTORED]), (RESTORED + "\n" + RESTORED, [RESTORED])):
        try:
            check_progress(text, expected)
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted wrong checkpoint history")
    assert values("status=ready\nactivation=none\nstage=Read;segment=2;total=2\n") == {
        "status": "ready", "activation": "none"}
    print("M1_DETTATO_QUEUE_HARNESS_SELF_TEST_PASS")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=("self-test", "prepare", "probe"))
    p.add_argument("--work", type=Path)
    p.add_argument("--worker", type=Path)
    p.add_argument("--host", type=Path)
    args = p.parse_args()
    if args.action == "self-test":
        self_test()
        return
    require(args.work is not None, "Specify a new isolated work directory")
    work = args.work.resolve()
    if args.action == "prepare":
        prepare(work)
    else:
        require(args.worker is not None and args.host is not None, "Specify both exact release executables")
        probe(work, args.worker.resolve(strict=True), args.host.resolve(strict=True))


if __name__ == "__main__":
    main()
