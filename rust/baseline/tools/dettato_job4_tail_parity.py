#!/usr/bin/env python3
"""Compare the actual previously tested Portable worker with the current
original-weight JOB-4 queue path. Synthetic PCM, not musical admission.
"""
import argparse
import hashlib
import json
from pathlib import Path
import zipfile

from dettato_eval import digest, fixture, inspect_native_smf, require, verify_models, write_json
from dettato_queue_acceptance import TRUTH, RATE, command, prepare, seam_quality, values

REFERENCE = "8a36015f5d410b7e3aa0f3399172427e5314be66"
OPTIONS = "PNRO1:dettato-native:pinned-config:1:2"
SECONDS = 21
JOB = "1234567890abcdef1234567890abcdef"


def prior_worker(folder, out):
    files = list(folder.rglob("Pianino_Studio_3.18.7_Rust_Portable.zip"))
    require(len(files) == 1 and files[0].stat().st_size < 128 * 1024 * 1024,
            "exact old tested Portable absent")
    with zipfile.ZipFile(files[0]) as z:
        require(len(z.namelist()) == len(set(z.namelist())), "duplicate Portable members")
        require(z.getinfo("build.json").file_size <= 4 * 1024 * 1024
                and 0 < z.getinfo("pianino-profile.exe").file_size <= 128 * 1024 * 1024,
                "old Portable metadata or worker exceeds bound")
        build = json.loads(z.read("build.json"))
        require(build["commit"] == REFERENCE and build["version"] == "3.18.7",
                "old tested source differs")
        raw = z.read("pianino-profile.exe")
        require(raw[:2] == b"MZ" and hashlib.sha256(raw).hexdigest() == build["recognition_worker_sha256"],
                "old tested worker differs from package")
        out.write_bytes(raw)
    return dict(commit=REFERENCE, portable_sha256=digest(files[0]), worker_sha256=digest(out))


def run_arm(worker, source, work, models, evidence):
    work.mkdir()
    evidence.mkdir()
    root = work / "queue"
    def call(label, *args, code=0, timeout=120):
        return command(evidence, label, [worker, *args], code=code, timeout=timeout)[0]
    call("init", "--recognition-dettato-init", root)
    plan = values(call("plan", "--recognition-options-plan", root, source, "0", "end", OPTIONS))
    require(plan["options"] == OPTIONS and plan["writes"] == "none"
            and plan["engine"] == "dettato-native" and int(plan["samples"]) == RATE * SECONDS,
            "wrong actual JOB-4 plan")
    # A plan for one option cannot authorize the opposite option.
    call("different-options-refused", "--recognition-options-add", root, JOB, source,
         plan["plan.sha256"], "0", "end", OPTIONS.replace(":1:2", ":0:2"), code=3)
    added = values(call("add", "--recognition-options-add", root, JOB, source,
                        plan["plan.sha256"], "0", "end", OPTIONS))
    require(added["status"] == "queued" and added["attempt"] == "1", "wrong queued options")
    job = root / "jobs" / JOB
    input_sha = digest(job / "input.wav")
    manifest = digest(job / "job.manifest")
    log = call("run", "--recognition-dettato-run-checkpoint", root, JOB, "1", models, timeout=1500)
    require("status=ready" in log.splitlines() and "activation=none" in log.splitlines()
            and [row for row in log.splitlines() if row.startswith("stage=segment;")] ==
                ["stage=segment;done=1;total=2;source=computed",
                 "stage=segment;done=2;total=2;source=computed"],
            "actual two original-model segments not completed")
    removed = int(values(log)["quiet-tail.removed"])
    require(removed >= 0, "quiet tail was not executed")
    attempt = job / "attempts/00000001"
    midi = attempt / "transcription.mid"
    verified = values(call("verify", "--recognition-check-result", root, JOB, "1"))
    require(verified["status"] == "verified" and verified["result.sha256"] == digest(midi)
            and verified["outcome.sha256"] == digest(attempt / "outcome.manifest"),
            "result not bound to the exact attempt")
    export = work / "export"
    published = values(call("export", "--recognition-export-result", root, JOB, "1",
                            verified["result.sha256"], export, verified["outcome.sha256"]))
    readback = values(call("check-export", "--recognition-check-export", export,
                            published["receipt.sha256"]))
    require(readback["status"] == "verified-export"
            and published["activation"] == "none" and published["input-audio"] == "excluded"
            and (export / "transcription.mid").read_bytes() == midi.read_bytes()
            and not list(export.rglob("*.wav")), "actual detached export changed")
    data = midi.read_bytes()
    actual = inspect_native_smf(data, SECONDS)
    require(len(actual["notes"]) == int(verified["notes"]) > 0, "native note count")
    require(digest(job / "input.wav") == input_sha and digest(job / "job.manifest") == manifest,
            "verified input or immutable options changed")
    (evidence / "transcription.mid").write_bytes(data)
    return dict(worker_sha256=digest(worker), input_sha256=input_sha, job_manifest_sha256=manifest,
                plan_sha256=plan["plan.sha256"], midi_sha256=digest(midi), notes=len(actual["notes"]),
                quiet_tail_removed=removed, actual_quality=seam_quality(TRUTH, actual["notes"], SECONDS),
                actual_original_weights=True, actual_job4=True, exported_exact=True,
                changed_options_refused=True, source_preserved=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("prior", type=Path)
    p.add_argument("worker", type=Path)
    p.add_argument("work", type=Path)
    p.add_argument("commit")
    args = p.parse_args()
    work = args.work.resolve()
    work.mkdir()
    evidence = work / "proof"
    evidence.mkdir()
    reference = work / "previous-tested-profile.exe"
    prior = prior_worker(args.prior.resolve(strict=True), reference)
    inputs = work / "inputs"
    prepare(inputs)
    source = work / "tail.wav"
    fixture(source, RATE, SECONDS, TRUTH)
    source_sha = digest(source)
    models = inputs / "models"
    verify_models(models)
    old = run_arm(reference, source, work / "old", models, evidence / "old")
    new = run_arm(args.worker.resolve(strict=True), source, work / "current", models, evidence / "current")
    for key in ("input_sha256", "job_manifest_sha256", "plan_sha256", "midi_sha256",
                "notes", "quiet_tail_removed", "actual_quality"):
        require(old[key] == new[key], "current result differs: " + key)
    require((evidence / "old/transcription.mid").read_bytes() ==
            (evidence / "current/transcription.mid").read_bytes() and digest(source) == source_sha,
            "exact original-model JOB-4 MIDI or source differs")
    verify_models(models)
    report = dict(schema="pianino.dettato.job4-tail-parity.v1", commit=args.commit,
                  prior=prior, source_sha256=source_sha, source_seconds=SECONDS, rate=RATE,
                  options=OPTIONS, old=old, current=new, exact_midi=True,
                  actual_original_weights=True, full_T18_accepted=False, release_accepted=False)
    write_json(evidence / "check.json", report)
    print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
