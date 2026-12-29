#!/usr/bin/env python3
"""One original, integer-generated detuned exercise; original model weights only.

Compare the consumed native and combined portable research engines. No external
audio/recording, weights modification, queue, production selection or admission.
"""
import argparse
from collections import Counter
import hashlib
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import wave

import dettato_eval as ev
from dettato_build_comparison import environment, measured_host
from dettato_cross_platform import midi_fingerprints, fingerprint
from dettato_frontend_inference_study import validate_trace
from dettato_cpu_numeric_cohort import bit_digest, compiler_fields, COMMIT, digest_file, SHA

SCHEMA = "pianino-dettato-combined-original-weight-study-v1"
POLICIES = ("native-combined", "portable-combined")
RATE = 16000
SECONDS = 8
FRAMES = RATE * SECONDS
CAPABILITY = "PIANINO_COMBINED_MATH_V1;policies=native-combined,portable-combined;dispatch=none;checkpoint=none;writes=none"
# Millisecond times, integer millihertz, nominal pitch, synthesis gain.
# Independently varied durations and one overlap; no sourced song.
NOTES = (
    (350, 1250, 448000, 69, 8700),
    (1550, 2400, 266000, 60, 7400),
    (2700, 3800, 335000, 64, 8100),
    (3100, 3950, 399000, 67, 6300),
    (4350, 5600, 598000, 74, 8500),
    (6050, 7300, 376500, 66, 7300),
)
require = ev.require


def triangle(phase, period):
    return 4 * phase - period if 2 * phase < period else 3 * period - 4 * phase


def fixture(path):
    # Exact integer oscillators and envelope; stable WAV and float input
    # on Python/Windows/Linux without native sin/pow or downloaded audio.
    period = RATE * 1000
    samples = [0] * FRAMES
    truth = []
    for start_ms, end_ms, frequency, pitch, gain in NOTES:
        start, end = start_ms * RATE // 1000, end_ms * RATE // 1000
        truth.append(ev.note(start / RATE, end / RATE, pitch))
        for j in range(end - start):
            phase = (j * frequency) % period
            harmonic = sum(weight * triangle((phase * k) % period, period)
                           for k, weight in ((1, 100), (2, 35), (3, 15)))
            envelope = min(128, j, max(0, (end - start - j) * 128 // 720))
            samples[start + j] += harmonic * gain * envelope // (period * 150 * 128)
    require(all(-32768 <= v <= 32767 for v in samples), "Synthetic fixture clipped")
    with wave.open(str(path), "wb") as stream:
        stream.setparams((1, 2, RATE, FRAMES, "NONE", "not compressed"))
        stream.writeframes(struct.pack("<" + "h" * FRAMES, *samples))
    # Actual SourceWav decodes mono signed PCM16 as f32 / 32768.
    floats = [struct.unpack("<I", struct.pack("<f", v / 32768))[0] for v in samples]
    return dict(id="detuned-original-six-note-control", source_sha256=digest_file(path),
                source_pcm_sha256=bit_digest("f32", floats), frames=FRAMES, rate=RATE,
                truth=truth, external_audio=False, velocity_truth="not-annotated",
                program_truth="not-annotated")


def acquire_models(models):
    models.mkdir()
    for name, revision, filename, size, checksum in ev.pinned_files():
        target = models / name / filename
        target.parent.mkdir(exist_ok=True)
        ev.fetch_file(f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}",
                      target, size, checksum)
    return ev.verify_models(models)


def sha(value):
    return isinstance(value, str) and SHA.fullmatch(value) is not None


def tuning(bits):
    require(isinstance(bits, list) and len(bits) == 4 and
            all(isinstance(x, str) and re.fullmatch(r"[0-9a-f]{16}", x) for x in bits),
            "Invalid tuning bits")
    values = [struct.unpack(">d", bytes.fromhex(x))[0] for x in bits]
    require(all(math.isfinite(x) for x in values), "Nonfinite tuning receipt")
    cents, strength, shift, ratio = values
    require(abs(cents) >= 10 and strength >= .12 and shift == -cents
            and .9 <= ratio <= 1.1 and ratio != 1.,
            "Fixture did not exercise active retuning")
    return dict(cents=cents, strength=strength, shift=shift, ratio=ratio)


def validate_context(row, case):
    contexts = row["combined_contexts"]
    require(isinstance(contexts, list) and len(contexts) == 1, "Expected one actual source context")
    context = contexts[0]
    require(context["segment"] == 1 and context["core"] == context["context"] == [0, FRAMES]
            and context["source_frames"] == FRAMES
            and context["source_pcm_sha256"] == case["source_pcm_sha256"]
            and type(context["retuned_frames"]) is int and 0 < context["retuned_frames"] <= FRAMES * 2
            and all(sha(context[key]) for key in ("retuned_pcm_sha256", "payload_sha256",
                                                  "payload_without_cents_sha256"))
            and type(context["payload_bytes"]) is int and 0 < context["payload_bytes"] <= 8 * 1024**2,
            "Wrong source/context payload receipt")
    tuning(context["tuning_bits"])
    for phase in ("lane", "grouper"):
        windows = context[phase]
        require(isinstance(windows, list) and 1 <= len(windows) <= 32,
                "Missing actual padded feature windows")
        for number, window in enumerate(windows, 1):
            require(set(window) == {"window", "frames", "channels", "extended_bins", "pcm_frames",
                                    "pcm_sha256", "linear_sha256", "log_sha256"}
                    and window["window"] == number
                    and all(type(window[k]) is int and window[k] > 0
                            for k in ("frames", "channels", "extended_bins", "pcm_frames"))
                    and all(sha(window[k]) for k in ("pcm_sha256", "linear_sha256", "log_sha256")),
                    "Invalid actual padded feature receipt")
    return context


def events(clock):
    return sorted((round(n["on"] * 9600), round(n["off"] * 9600), n["pitch"],
                   n["program"], int(n["drum"]), n["velocity"]) for n in clock["notes"])


def decode(stdout, case, policy):
    require(len(stdout) <= 34 * 1024**2, "Oversized research host output")
    row = json.loads(stdout)
    require(row["schema"] == "pianino-dettato-combined-inference-v1"
            and row["policy"] == policy and row["rate"] == RATE and row["frames"] == FRAMES
            and row["portable_tuning"] is (policy == "portable-combined")
            and row["dense_kernel"] == "wide" and row["checkpoint"] is False
            and row["writes"] is False and row["activation"] is False, "Wrong research mode")
    validate_trace(row, FRAMES, RATE)
    validate_context(row, case)
    data = row.pop("midi_hex")
    require(isinstance(data, str) and len(data) <= 32 * 1024**2 and len(data) % 2 == 0
            and re.fullmatch(r"[0-9a-f]+", data), "Invalid local MIDI transport")
    raw = bytes.fromhex(data)
    require(hashlib.sha256(raw).hexdigest() == row["midi_sha256"], "MIDI SHA mismatch")
    clock = ev.inspect_native_smf(raw, SECONDS)
    require(len(clock["notes"]) == row["notes"], "MIDI/stitch count mismatch")
    row["midi_fingerprints"] = midi_fingerprints(clock)
    row["events"] = [list(n) for n in events(clock)]
    row["quality"] = ev.compare(case["truth"], clock["notes"], False)
    # The generated oscillator's gain and timbre are not ground truth
    # MIDI velocity / GM instrument identity. Do not invent either.
    row["quality"]["velocity_mae"] = None
    return row


def write(path, value):
    path.write_text(json.dumps(value, sort_keys=True, allow_nan=False, indent=2) + "\n",
                    encoding="utf-8")


def host(exe, output, commit, platform):
    require(COMMIT.fullmatch(commit) and platform in ("windows", "linux"), "Wrong build identity")
    require((sys.platform == "win32") == (platform == "windows"), "Wrong runner OS")
    compiler = subprocess.check_output(["rustc", "-vV"], text=True, encoding="utf-8")
    compiler_fields(compiler, platform)
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == commit,
            "Research checkout commit differs")
    require(exe.is_file() and not exe.is_symlink(), "Missing exact research binary")
    binary_sha = digest_file(exe)
    env = environment()
    output.mkdir(parents=True, exist_ok=False)
    probe = subprocess.run([str(exe), "--combined-capability"], capture_output=True,
                           text=True, encoding="utf-8", env=env, timeout=20)
    require(probe.returncode == 0 and probe.stdout.strip() == CAPABILITY, "Wrong research capability")
    with tempfile.TemporaryDirectory(prefix="t18-combined-weights-") as directory:
        work = Path(directory)
        source = work / "original.wav"
        case = fixture(source)
        models = work / "models"
        inventory = acquire_models(models)
        receipt = dict(schema=SCHEMA, commit=commit, platform=platform, compiler=compiler,
                       binary_sha256=binary_sha, binary_bytes=exe.stat().st_size,
                       source=case, models=inventory, model_lock_sha256=ev.LOCK,
                       policies={}, admitted=False, release_accepted=False)
        write(output / "host.json", receipt)
        for policy in POLICIES:
            require(digest_file(exe) == binary_sha and digest_file(source) == case["source_sha256"],
                    "Source or executable changed before inference")
            process, stdout = measured_host([exe, "--" + policy, models, source],
                                             work, policy, 600, env)
            require(process["exit_code"] == 0 and process["timeout"] is False
                    and math.isfinite(process["wall_seconds"]) and process["wall_seconds"] > 0,
                    "Actual original-weight inference failed: " + policy)
            row = decode(stdout, case, policy)
            row["process"] = process
            require(digest_file(exe) == binary_sha and digest_file(source) == case["source_sha256"]
                    and ev.verify_models(models) == inventory, "Immutable inference inputs changed")
            receipt["policies"][policy] = row
            write(output / "host.json", receipt)
            # Only the bounded aggregate receipt is retained; raw stdout
            # and the original-weight files remain temporary.
        print("M1_T18_COMBINED_HOST", json.dumps(receipt, sort_keys=True, allow_nan=False), flush=True)


def compare_pair(a, b):
    ac, bc = a["combined_contexts"][0], b["combined_contexts"][0]
    require(ac["source_pcm_sha256"] == bc["source_pcm_sha256"], "Different actual source PCM")
    feature = {}
    for phase in ("lane", "grouper"):
        left, right = ac[phase], bc[phase]
        feature[phase] = dict(left_windows=len(left), right_windows=len(right),
                              exact=left == right, per_window=[
                                  dict(window=i + 1, differing=sorted(k for k in x if x[k] != y[k]))
                                  for i, (x, y) in enumerate(zip(left, right))])
    left, right = Counter(map(tuple, a["events"])), Counter(map(tuple, b["events"]))
    return dict(source_pcm_exact=True, retuned_pcm_exact=ac["retuned_pcm_sha256"] == bc["retuned_pcm_sha256"],
                tuning_bits_exact=ac["tuning_bits"] == bc["tuning_bits"],
                tuning_left=tuning(ac["tuning_bits"]), tuning_right=tuning(bc["tuning_bits"]),
                features=feature, context_payload_exact=ac["payload_sha256"] == bc["payload_sha256"],
                context_payload_excluding_cents_exact=ac["payload_without_cents_sha256"] == bc["payload_without_cents_sha256"],
                trace=[dict(phase=x["phase"], differing=sorted(k for k in x if x[k] != y[k]))
                       for x, y in zip(a["trace"], b["trace"])],
                stitched_differing=sorted(k for k in a["stitched"] if a["stitched"][k] != b["stitched"][k]),
                midi_exact=a["midi_sha256"] == b["midi_sha256"],
                event_differences={"removed": [list(x) for x in sorted((left - right).elements())],
                                   "added": [list(x) for x in sorted((right - left).elements())]},
                wall_seconds={"left": a["process"]["wall_seconds"], "right": b["process"]["wall_seconds"]})


def load_host(folder, commit, platform):
    path = folder / "host.json"
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 4 * 1024**2,
            "Missing bounded host receipt")
    row = json.loads(path.read_text(encoding="utf-8"))
    require(row.get("schema") == SCHEMA and row.get("commit") == commit and row.get("platform") == platform
            and row.get("model_lock_sha256") == ev.LOCK and sha(row["binary_sha256"])
            and row.get("admitted") is False and row.get("release_accepted") is False
            and set(row["policies"]) == set(POLICIES), "Wrong completed host receipt")
    compiler_fields(row["compiler"], platform)
    expected = [dict(model=n, revision=r, file=f, bytes=size, sha256=checksum)
                for n, r, f, size, checksum in ev.pinned_files()]
    require(row["models"] == expected, "Wrong original model inventory")
    for policy in POLICIES:
        value = row["policies"][policy]
        require(value["policy"] == policy and value["portable_tuning"] is (policy == "portable-combined")
                and value["activation"] is False and value["checkpoint"] is False and value["writes"] is False,
                "Wrong policy evidence")
        validate_trace(value, FRAMES, RATE)
        validate_context(value, row["source"])
        rows = value["events"]
        require(isinstance(rows, list) and len(rows) == value["notes"] and rows == sorted(rows)
                and fingerprint(rows) == value["midi_fingerprints"]["all_events"],
                "Retained integer MIDI event projection differs")
        for event in rows:
            require(len(event) == 6 and all(type(x) is int for x in event)
                    and 0 <= event[0] < event[1] <= SECONDS * 9600
                    and 0 <= event[2] <= 127 and 0 <= event[3] <= 127
                    and event[4] in (0, 1) and 1 <= event[5] <= 127,
                    "Invalid retained integer MIDI event")
        decoded = [ev.note(on / 9600, off / 9600, pitch, program, bool(drum), velocity)
                   for on, off, pitch, program, drum, velocity in rows]
        computed = ev.compare(row["source"]["truth"], decoded, False)
        computed["velocity_mae"] = None
        require(computed == value["quality"], "Independent synthetic quality recomputation differs")
        require(value["process"]["exit_code"] == 0 and value["process"]["timeout"] is False
                and value["process"]["wall_seconds"] > 0, "Bad process receipt")
    return row


def review(linux, windows, output, commit):
    a, b = load_host(linux, commit, "linux"), load_host(windows, commit, "windows")
    require(a["source"] == b["source"] and a["models"] == b["models"],
            "Cross-OS source or original weights differ")
    ca, cb = compiler_fields(a["compiler"], "linux"), compiler_fields(b["compiler"], "windows")
    require(all(ca[k] == cb[k] for k in ("release", "commit-hash", "LLVM version")),
            "Different toolchains")
    ln, lp = (a["policies"][p] for p in POLICIES)
    wn, wp = (b["policies"][p] for p in POLICIES)
    comparisons = dict(linux_native_vs_candidate=compare_pair(ln, lp),
                       windows_native_vs_candidate=compare_pair(wn, wp),
                       native_cross_os=compare_pair(ln, wn),
                       candidate_cross_os=compare_pair(lp, wp))
    # Existing strict .95/.90 pitch onset/offset diagnostic benchmarks.
    # No threshold is weakened, and synthetic truth is not real GM truth.
    quality = {}
    for label, native, portable in (("linux", ln, lp), ("windows", wn, wp)):
        n, p = native["quality"], portable["quality"]
        quality[label] = dict(native=n, candidate=p,
                              absolute_pass=all(x["onset_f1"] >= .95 and x["offset_f1"] >= .90
                                                for x in (n, p)),
                              candidate_nonregression=p["onset_f1"] >= n["onset_f1"]
                              and p["offset_f1"] >= n["offset_f1"]
                              and p["missed"] <= n["missed"] and p["false_positive"] <= n["false_positive"])
    result = dict(schema=SCHEMA, commit=commit, hosts={"linux": a, "windows": b},
                  comparisons=comparisons, quality=quality,
                  diagnostic_complete=True, real_music_quality_proven=False,
                  historical_gate_changed=False, production_dispatch_changed=False,
                  admitted=False, release_accepted=False)
    write(output, result)
    print("M1_T18_COMBINED_REVIEW", json.dumps(result, sort_keys=True, allow_nan=False), flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="action", required=True)
    h = sub.add_parser("host")
    for name in ("exe", "output"):
        h.add_argument("--" + name, type=Path, required=True)
    h.add_argument("--commit", required=True)
    h.add_argument("--platform", choices=("windows", "linux"), required=True)
    r = sub.add_parser("review")
    for name in ("linux", "windows", "output"):
        r.add_argument("--" + name, type=Path, required=True)
    r.add_argument("--commit", required=True)
    options = p.parse_args()
    if options.action == "host":
        host(options.exe.resolve(), options.output.resolve(), options.commit, options.platform)
    else:
        review(options.linux, options.windows, options.output, options.commit)


if __name__ == "__main__":
    main()
