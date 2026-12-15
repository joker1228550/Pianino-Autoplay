"""Exercise the actual specialized queue on a separate synthetic source copy.

Use previously verified original weights and the portable queue receipt from
the same runner. No automatic dispatch, release approval or user data.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess

from dettato_cpu_preflight import inventory
from dettato_eval import digest, require, verify_models
from dettato_queue_acceptance import env, immutable_files, probe, values
from dettato_recording_summary import SHA, read
from dettato_corpus import write_json

SOURCE = "50d11a6e43fe6fe0ed24e12fa74fc0e6a0818e3cbfeedd60f094ad2a6c5ddc8f"
MIDI = "f6d3dc5845378eb8ef02be0086d2814aa42c6d82d5fe662f4cb7e0e9efe96127"


def check_receipt(row, worker_sha, host_sha):
    require(row["schema"] == "pianino-dettato-original-queue-v2",
            "Wrong original queue schema")
    for key in ("passed", "original_weights_verified", "forced_process_exit",
                "recovery_while_live_refused", "first_attempt_immutable",
                "source_clock_verified", "previous_exact_midi_match",
                "exported_exact", "input_audio_excluded"):
        require(row[key] is True, "Queue gate failed: " + key)
    for key in ("real_recordings_accepted", "release_accepted"):
        require(row[key] is False, "Unexpected acceptance claim")
    for key, expected in (("restored_segments", 1), ("computed_after_resume", 1),
                          ("notes", 4), ("segments", 2)):
        require(type(row[key]) is int and row[key] == expected,
                "Wrong queue count: " + key)
    require(row["source_sha256"] == SOURCE and row["exact_midi_sha256"] == MIDI,
            "Historical fixture or MIDI changed")
    require(row["worker_sha256"] == worker_sha and row["host_sha256"] == host_sha
            and SHA.fullmatch(worker_sha) and SHA.fullmatch(host_sha),
            "Queue executable receipt differs")
    require(row["seam_quality"]["passed"] is True
            and row["seam_quality"]["quality_scope"] == "synthetic-two-segment",
            "Synthetic seam failed")
    hashes = row["checkpoint_hashes"]
    require(isinstance(hashes, dict) and 3 <= len(hashes) <= 32
            and all(isinstance(k, str) and isinstance(v, str) and SHA.fullmatch(v)
                    for k, v in hashes.items())
            and all(k in hashes for k in ("segment-000000.pchk", "segment-000001.pchk")),
            "Missing committed checkpoint evidence")


def compare_receipts(base, special, base_worker, base_host, special_worker, special_host):
    check_receipt(base, base_worker, base_host)
    check_receipt(special, special_worker, special_host)
    require(base_worker != special_worker and base_host != special_host,
            "Expected distinct CPU targets")
    require(base["seam_quality"] == special["seam_quality"],
            "Synthetic musical receipts differ")
    # CPU target is part of checkpoint identity; never require byte equality
    # of all target-specific envelopes or reuse another target's cache.
    require(base["checkpoint_hashes"] != special["checkpoint_hashes"],
            "CPU-specific checkpoint identities were not isolated")
    return dict(source_sha256=SOURCE, midi_sha256=MIDI, notes=4, segments=2,
                restored_segments_each=1, computed_segments_each=1,
                portable_worker_sha256=base_worker,
                specialized_worker_sha256=special_worker,
                portable_host_sha256=base_host,
                specialized_host_sha256=special_host,
                portable_checkpoint_hashes=base["checkpoint_hashes"],
                specialized_checkpoint_hashes=special["checkpoint_hashes"],
                exact_historical_midi=True, synthetic_seam_exact=True)


def run(base, work, generic, generic_host, special, special_host, output):
    require(not work.exists() and not output.exists(),
            "Use fresh specialized work and receipt paths")
    require(base.resolve() not in work.resolve().parents,
            "Specialized work must be separate from portable evidence")
    identities = [digest(p) for p in (generic, generic_host, special, special_host)]
    base_receipt_path = base / "evidence" / "queue-acceptance.json"
    receipt_sha = digest(base_receipt_path)
    base_receipt = read(base_receipt_path)
    check_receipt(base_receipt, *identities[:2])
    base_queue = immutable_files(base / "queue")
    require(bool(base_queue), "Missing portable durable queue")
    models = base / "models"
    model_identity = verify_models(models)
    require(digest(base / "two-segments.wav") == SOURCE, "Portable fixture differs")

    work.mkdir()
    (work / "evidence").mkdir()
    shutil.copyfile(base / "two-segments.wav", work / "two-segments.wav")
    require(digest(work / "two-segments.wav") == SOURCE, "Fixture copy differs")
    package = work / "package"
    package.mkdir()
    a, b = package / "pianino-profile.exe", package / "pianino-profile-avx2.exe"
    shutil.copyfile(generic, a)
    shutil.copyfile(special, b)
    require([digest(a), digest(b)] == [identities[0], identities[2]],
            "Worker fixture copy differs")
    manifest = inventory(a, b)
    pin = hashlib.sha256(manifest).hexdigest()
    (package / "dettato-cpu-package.manifest").write_bytes(manifest)
    routes = []

    def call(worker, args):
        return subprocess.run([str(worker), *map(str, args)], env=env(),
                              capture_output=True, text=True, encoding="utf-8",
                              errors="replace", timeout=120, check=False)

    def route_check(root, job, attempt, mode):
        before = immutable_files(root)
        result = call(generic, ["--recognition-dettato-cpu-plan", root, job,
                               attempt, mode, package, pin])
        require(result.returncode == 0, "Specialized route rejected: " + result.stderr[-500:])
        row = values(result.stdout)
        require(row["status"] == "verified-plan" and row["cpu.avx2"] == "true"
                and row["cpu.target"] == "avx2-no-fma" and row["worker.file"] == b.name
                and row["worker.sha256"] == identities[2] and row["package.sha256"] == pin
                and row["segments.available"] == ("1" if mode == "resume" else "0")
                and row["trust"] == "caller-pinned-sha256"
                and row["writes"] == "none" and row["activation"] == "none",
                "Actual specialized route receipt differs")
        if mode == "resume":
            bad = call(generic, ["--recognition-dettato-checkpoints", root, job, attempt])
            require(bad.returncode != 0 and "Контрольные точки недоступны" in bad.stderr
                    and "status=checkpoint-verified" not in bad.stdout,
                    "Portable worker accepted specialized checkpoint")
        require(immutable_files(root) == before, "Route inspection changed queue bytes")
        routes.append(dict(mode=mode, attempt=attempt, receipt=row))

    # The existing real interruption harness performs and verifies actual
    # inference, recovery, same-target resume, exact export and direct MIDI.
    specialized = probe(work, special, special_host, models=models, route_check=route_check)
    result = compare_receipts(base_receipt, specialized, *identities)
    require([r["mode"] for r in routes] == ["checkpoint", "resume"],
            "Both actual route checkpoints must be observed")
    require(immutable_files(base / "queue") == base_queue
            and digest(base_receipt_path) == receipt_sha
            and digest(base / "two-segments.wav") == SOURCE
            and verify_models(models) == model_identity
            and [digest(p) for p in (generic, generic_host, special, special_host)] == identities,
            "Portable evidence, source, weights or executables changed")
    report = dict(schema="pianino-dettato-specialized-queue-v1", passed=True,
                  **result, route_receipts=routes,
                  portable_resume_of_specialized_refused=True,
                  portable_queue_unchanged=True, actual_specialized_worker_executed=True,
                  automatic_dispatch_changed=False, promoted=False,
                  real_recordings_accepted=False, release_accepted=False)
    write_json(output, report)
    print("M1_DETTATO_SPECIALIZED_QUEUE_PASS", json.dumps(report), flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for field in ("base", "work", "generic", "generic-host", "avx2", "avx2-host", "output"):
        p.add_argument("--" + field, type=Path, required=True)
    a = p.parse_args()
    run(a.base.resolve(strict=True), a.work.resolve(), a.generic.resolve(strict=True),
        a.generic_host.resolve(strict=True), a.avx2.resolve(strict=True),
        a.avx2_host.resolve(strict=True), a.output.resolve())


if __name__ == "__main__":
    main()
