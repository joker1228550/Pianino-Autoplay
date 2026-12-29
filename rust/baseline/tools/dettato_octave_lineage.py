#!/usr/bin/env python3
"""Independent original synthetic octave attribution, not a suppression algorithm.

Native original weights only. Compare rich single-note attacks against genuine
simultaneous/staggered octave and polyphonic attacks. Preserve every predicted
note; report exact source-clock lineage and potential overlap ambiguity.
"""
import argparse
from collections import Counter
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import wave

import dettato_eval as ev
from dettato_build_comparison import environment, measured_host
from dettato_combined_original_weight import acquire_models
from dettato_cpu_numeric_cohort import bit_digest, compiler_fields, COMMIT, digest_file, SHA
from dettato_cross_platform import midi_fingerprints, fingerprint
from dettato_frontend_inference_study import validate_trace

SCHEMA = "pianino-dettato-native-octave-lineage-v1"
CAPABILITY = "PIANINO_OCTAVE_LINEAGE_V1;policy=native-combined;rows=bounded;filter=none;writes=none"
RATE = 16000
SECONDS = 5
FRAMES = RATE * SECONDS
CASES = ("rich-monophonic", "genuine-octaves-polyphonic")
# onset ms, release ms, nominal MIDI pitch, integer milliHz, gain, harmonic weights
CONTROL = {
    "rich-monophonic": (
        (400, 1950, 55, 196000, 10000, (100, 95, 20)),
        (2550, 4300, 59, 246942, 9200, (100, 75, 25)),
    ),
    "genuine-octaves-polyphonic": (
        (400, 1950, 55, 196000, 7500, (100, 22, 12)),
        (400, 1350, 67, 392000, 5600, (100, 20, 10)),
        (2550, 4300, 59, 246942, 7100, (100, 26, 13)),
        (2910, 4180, 71, 493884, 5100, (100, 10, 8)),
        (3150, 4030, 62, 293665, 3800, (100, 18, 6)),
    ),
}
require = ev.require


def triangle(phase, period):
    return 4 * phase - period if 2 * phase < period else 3 * period - 4 * phase


def component(index, frequency_mhz, gain, envelope):
    period = RATE * 1000
    phase = index * frequency_mhz % period
    return triangle(phase, period) * gain * envelope // (period * 128)


def ambiguity_control():
    """One voice with an explicit second harmonic equals two phase-locked
    sinusoid/triangle components with identical envelopes, sample-for-sample.
    No classifier can universally distinguish these two labeled explanations.
    """
    count = RATE
    single = []
    lower = []
    upper = []
    for j in range(count):
        env = min(128, j, (count - j) * 128 // 480)
        lo = component(j, 196000, 7000, env)
        hi = component(j, 392000, 4000, env)
        single.append(lo + hi)
        lower.append(lo)
        upper.append(hi)
    dual = [a + b for a, b in zip(lower, upper)]
    require(single == dual, "Ambiguity control must be identical PCM")
    def digest(samples):
        return sha256(struct.pack("<" + "h" * len(samples), *samples)).hexdigest()
    return dict(frames=count, one_voice_pitches=[55], two_voice_pitches=[55, 67],
                one_voice_pcm16_sha256=digest(single), two_voice_pcm16_sha256=digest(dual),
                exact=True, inference=False, filter_applied=False)


def fixture(path, case):
    require(case in CONTROL, "Unknown original synthetic control")
    samples = [0] * FRAMES
    truth = []
    for start_ms, end_ms, pitch, frequency, gain, harmonics in CONTROL[case]:
        start, end = start_ms * RATE // 1000, end_ms * RATE // 1000
        truth.append(ev.note(start / RATE, end / RATE, pitch))
        for j in range(end - start):
            envelope = min(128, j, (end - start - j) * 128 // 640)
            samples[start + j] += sum(
                component(j, frequency * k, gain * weight // sum(harmonics), envelope)
                for k, weight in enumerate(harmonics, 1)
            )
    require(all(-32768 <= v <= 32767 for v in samples), "Original fixture clipped")
    with wave.open(str(path), "wb") as f:
        f.setparams((1, 2, RATE, FRAMES, "NONE", "not compressed"))
        f.writeframes(struct.pack("<" + "h" * FRAMES, *samples))
    floats = [struct.unpack("<I", struct.pack("<f", v / 32768))[0] for v in samples]
    return dict(id=case, source_sha256=digest_file(path), source_pcm_sha256=bit_digest("f32", floats),
                rate=RATE, frames=FRAMES, truth=truth, external_audio=False,
                velocity_truth="not-annotated", program_truth="not-annotated")


def float_bits(value, width):
    require(isinstance(value, str) and len(value) == width * 2
            and re.fullmatch(r"[0-9a-f]+", value), "Invalid exact lineage bits")
    v = struct.unpack(">d" if width == 8 else ">f", bytes.fromhex(value))[0]
    require(math.isfinite(v), "Nonfinite lineage data")
    return v


def verify_lineage(detail, hashes):
    require(detail["segment"] == hashes["segment"] == 1 and detail["phase"] == hashes["phase"],
            "Wrong lineage phase")
    rows = detail["rows"]
    require(len(rows) == hashes["count"] <= 128, "Wrong detail row count")
    identity, onsets, offsets, confidence = bytearray(), bytearray(), bytearray(), bytearray()
    decoded = []
    for i, row in enumerate(rows):
        require(set(row) == {"index", "source", "pitch", "slot", "velocity_proxy",
                             "on_bits", "off_bits", "confidence_bits"} and row["index"] == i
                and type(row["pitch"]) is int and 0 <= row["pitch"] <= 127
                and (row["source"] is None or type(row["source"]) is int and 0 <= row["source"] < 128)
                and (row["slot"] is None or type(row["slot"]) is int and row["slot"] in (1, 2))
                and (row["velocity_proxy"] is None or type(row["velocity_proxy"]) is int
                     and 1 <= row["velocity_proxy"] <= 127), "Invalid raw native lineage row")
        on, off, conf = (float_bits(row[k], w) for k, w in
                         (("on_bits", 8), ("off_bits", 8), ("confidence_bits", 4)))
        require(off > on and 0 <= conf <= 1, "Invalid raw lineage value")
        source = row["source"] if row["source"] is not None else 2**64 - 1
        identity.extend(struct.pack("<QBBB", source, row["pitch"],
                                    row["slot"] or 255, row["velocity_proxy"] or 255))
        onsets.extend(int(row["on_bits"], 16).to_bytes(8, "little"))
        offsets.extend(int(row["off_bits"], 16).to_bytes(8, "little"))
        confidence.extend(int(row["confidence_bits"], 16).to_bytes(4, "little"))
        decoded.append(dict(row, on=on, off=off, confidence=conf))
    require(all(sha256(data).hexdigest() == hashes[key] for key, data in
                (("lineage", identity), ("onsets", onsets), ("offsets", offsets), ("confidence", confidence))),
            "Detailed lineage does not reproduce original native trace hashes")
    return decoded


def provenance(details, hashes, clock, truth):
    require(len(details) == len(hashes) == 3, "Missing one-context lineage stages")
    trans, repaired, grouper = [verify_lineage(x, y) for x, y in zip(details, hashes)]
    require(all(t["source"] is None and t["slot"] is not None and t["velocity_proxy"] is None
                for t in trans), "Wrong transcriber lineage scope")
    original_sources = []
    for row in repaired:
        source = row["source"]
        require(row["slot"] is None and row["velocity_proxy"] is None, "Wrong Evidence trace semantics")
        if source is not None:
            require(source < len(trans) and row["pitch"] == trans[source]["pitch"],
                    "Evidence source association differs")
            original_sources.append(source)
    require(len(set(original_sources)) == len(original_sources), "Repeated Evidence source")
    require(sorted(g["source"] for g in grouper if g["source"] is not None) == list(range(len(repaired))),
            "Grouper input does not cover exact repaired rows")
    for row in grouper:
        require(row["source"] is not None and row["pitch"] == repaired[row["source"]]["pitch"]
                and row["slot"] is not None and row["velocity_proxy"] is not None,
                "Wrong Grouper row origin")
    predicted = clock["notes"]
    truth_hits = {j: i for i, j in ev.match_notes(truth, predicted, False)}
    results = []
    for index, event in enumerate(predicted):
        on, off = round(event["on"] * 9600), round(event["off"] * 9600)
        candidates = [row for row in grouper
                      if row["pitch"] == event["pitch"] and row["velocity_proxy"] == event["velocity"]
                      and round(max(0., row["on"]) * 9600) == on
                      and round(min(SECONDS, row["off"]) * 9600) == off]
        # Only unique exact tick/velocity associations are attributed. A
        # repeated row or stitch/writer difference is explicitly unresolved.
        origin = None
        if len(candidates) == 1:
            g = candidates[0]
            e = repaired[g["source"]]
            t = trans[e["source"]] if e["source"] is not None else None
            origin = dict(kind="transcriber" if t is not None else "evidence_insertion",
                          transcriber=t, evidence=e, grouper=g)
        results.append(dict(index=index, on_tick=on, off_tick=off, pitch=event["pitch"],
                            program=event["program"], velocity=event["velocity"],
                            truth_index=truth_hits.get(index),
                            extra=index not in truth_hits, unique_origin=origin,
                            exact_grouper_matches=len(candidates)))
    # Use only the existing 50 ms onset matching tolerance as a descriptive
    # co-occurrence window. This never modifies a note or claims a cutoff.
    pairs = []
    for lower in results:
        for upper in results:
            if (upper["pitch"] - lower["pitch"] == 12
                    and abs(upper["on_tick"] - lower["on_tick"]) <= round(ev.ONSET * 9600)
                    and upper["on_tick"] < lower["off_tick"] and lower["on_tick"] < upper["off_tick"]):
                pairs.append(dict(lower=lower["index"], upper=upper["index"],
                                  lower_pitch=lower["pitch"], upper_pitch=upper["pitch"],
                                  onset_difference_ticks=upper["on_tick"] - lower["on_tick"],
                                  upper_extra=upper["extra"], both_truth=not lower["extra"] and not upper["extra"]))
    return dict(transcriber_count=len(trans), evidence_count=len(repaired), grouper_count=len(grouper),
                dropped_transcriber_indices=sorted(set(range(len(trans))) - set(original_sources)),
                inserted_evidence_indices=[row["index"] for row in repaired if row["source"] is None],
                final=results, cooccurring_octaves=pairs, filter_applied=False)


def decode(stdout, case):
    require(len(stdout) <= 34 * 1024**2, "Oversized native lineage receipt")
    row = json.loads(stdout)
    require(row["schema"] == "pianino-dettato-octave-lineage-v1" and row["policy"] == "native-combined"
            and row["frames"] == FRAMES and row["rate"] == RATE and row["portable_tuning"] is False
            and row["note_filter"] is False and row["checkpoint"] is False
            and row["writes"] is False and row["activation"] is False, "Wrong native research receipt")
    validate_trace(row, FRAMES, RATE)
    context = row["combined_contexts"][0]
    require(len(row["combined_contexts"]) == 1 and context["context"] == context["core"] == [0, FRAMES]
            and context["source_pcm_sha256"] == case["source_pcm_sha256"]
            and context["source_frames"] == FRAMES, "Wrong actual synthetic source PCM")
    raw = bytes.fromhex(row.pop("midi_hex"))
    require(sha256(raw).hexdigest() == row["midi_sha256"], "MIDI hash differs")
    clock = ev.inspect_native_smf(raw, SECONDS)
    require(len(clock["notes"]) == row["notes"], "Native output count differs")
    row["midi_fingerprints"] = midi_fingerprints(clock)
    row["events"] = clock["notes"]
    row["quality"] = ev.compare(case["truth"], clock["notes"], False)
    row["quality"]["velocity_mae"] = None
    row["provenance"] = provenance(row["lineage_rows"], row["trace"], clock, case["truth"])
    return row


def write(path, value):
    path.write_text(json.dumps(value, sort_keys=True, allow_nan=False, indent=2) + "\n",
                    encoding="utf-8")


def host(exe, output, commit, platform):
    require(COMMIT.fullmatch(commit) and platform in ("linux", "windows"), "Bad build identity")
    require((sys.platform == "win32") == (platform == "windows"), "Wrong runner")
    compiler = subprocess.check_output(["rustc", "-vV"], text=True, encoding="utf-8")
    compiler_fields(compiler, platform)
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == commit,
            "Wrong exact checkout")
    binary_sha = digest_file(exe)
    env = environment()
    probe = subprocess.run([str(exe), "--octave-lineage-capability"], capture_output=True,
                           text=True, encoding="utf-8", env=env, timeout=20)
    require(probe.returncode == 0 and probe.stdout.strip() == CAPABILITY, "Wrong lineage binary")
    output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="t18-octave-lineage-") as directory:
        work = Path(directory)
        models = work / "models"
        inventory = acquire_models(models)
        native_config = json.loads((models / "dettato" / "config.json").read_text(encoding="utf-8"))
        evidence_config = json.loads((models / "dettato-evidence" / "config.json").read_text(encoding="utf-8"))
        thresholds = dict(transcriber=native_config["thresholds"],
                          evidence={k: evidence_config[k] for k in ("keep_th", "insert_th")})
        receipt = dict(schema=SCHEMA, commit=commit, platform=platform, compiler=compiler,
                       binary_sha256=binary_sha, models=inventory, model_lock_sha256=ev.LOCK,
                       pinned_thresholds=thresholds, ambiguity=ambiguity_control(), cases=[],
                       note_filter=False, admitted=False, release_accepted=False)
        write(output / "host.json", receipt)
        for name in CASES:
            source = work / (name + ".wav")
            case = fixture(source, name)
            process, stdout = measured_host([exe, "--octave-lineage", models, source],
                                             work, name, 600, env)
            require(process["exit_code"] == 0 and process["timeout"] is False,
                    "Native lineage process failed: " + name + "\n" +
                    (work / (name + ".stderr.txt")).read_text(encoding="utf-8", errors="replace")[-4000:])
            row = decode(stdout, case)
            require(digest_file(exe) == binary_sha and digest_file(source) == case["source_sha256"]
                    and ev.verify_models(models) == inventory, "Native input changed")
            receipt["cases"].append(dict(source=case, result=row, process=process))
            write(output / "host.json", receipt)
        print("M1_T18_OCTAVE_HOST", json.dumps(receipt, sort_keys=True, allow_nan=False), flush=True)


def load_host(folder, commit, platform):
    path = folder / "host.json"
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 4 * 1024**2,
            "Missing bounded native receipt")
    host = json.loads(path.read_text(encoding="utf-8"))
    require(host["schema"] == SCHEMA and host["commit"] == commit and host["platform"] == platform
            and host["model_lock_sha256"] == ev.LOCK and SHA.fullmatch(host["binary_sha256"])
            and host["note_filter"] is False and host["admitted"] is False
            and host["release_accepted"] is False
            and [c["source"]["id"] for c in host["cases"]] == list(CASES),
            "Wrong complete native control cohort")
    compiler_fields(host["compiler"], platform)
    expected = [dict(model=n, revision=r, file=f, bytes=size, sha256=checksum)
                for n, r, f, size, checksum in ev.pinned_files()]
    require(host["models"] == expected and host["ambiguity"] == ambiguity_control(),
            "Incorrect original weights or independent ambiguity control")
    for case in host["cases"]:
        row, source = case["result"], case["source"]
        clock = {"notes": row["events"]}
        require(provenance(row["lineage_rows"], row["trace"], clock, source["truth"]) == row["provenance"],
                "Independent lineage attribution differs")
        quality = ev.compare(source["truth"], row["events"], False)
        quality["velocity_mae"] = None
        require(quality == row["quality"] and case["process"]["exit_code"] == 0
                and case["process"]["timeout"] is False, "Native quality or process proof differs")
    return host


def review(linux, windows, output, commit):
    a = load_host(linux, commit, "linux")
    b = load_host(windows, commit, "windows")
    require(a["pinned_thresholds"] == b["pinned_thresholds"]
            and a["models"] == b["models"] and a["ambiguity"] == b["ambiguity"],
            "Cross-OS inputs differ")
    ca, cb = compiler_fields(a["compiler"], "linux"), compiler_fields(b["compiler"], "windows")
    require(all(ca[k] == cb[k] for k in ("release", "commit-hash", "LLVM version")), "Toolchains differ")
    cases = []
    for left, right in zip(a["cases"], b["cases"]):
        require(left["source"] == right["source"], "Independent synthetic sources differ")
        reports = {}
        for label, case in (("linux", left), ("windows", right)):
            result = case["result"]
            proof = result["provenance"]
            extra = [n for n in proof["final"] if n["extra"]]
            pairs = proof["cooccurring_octaves"]
            q = result["quality"]
            reports[label] = dict(quality=q, quality_gate_pass=q["onset_f1"] >= .95 and q["offset_f1"] >= .90,
                                  extras=extra, octave_pairs=pairs,
                                  true_upper_pairs=sum(p["both_truth"] for p in pairs),
                                  extra_upper_pairs=sum(p["upper_extra"] for p in pairs),
                                  stages=[proof["transcriber_count"], proof["evidence_count"], proof["grouper_count"]],
                                  wall_seconds=case["process"]["wall_seconds"])
        cases.append(dict(case=left["source"]["id"], midi_exact=left["result"]["midi_sha256"] ==
                          right["result"]["midi_sha256"], reports=reports))
    result = dict(schema=SCHEMA, commit=commit, hosts={"linux": a, "windows": b}, cases=cases,
                  diagnostic_complete=True, note_filter=False, real_music_quality_proven=False,
                  release_accepted=False, admitted=False)
    write(output, result)
    print("M1_T18_OCTAVE_REVIEW", json.dumps(result, sort_keys=True, allow_nan=False), flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="action", required=True)
    h = sub.add_parser("host")
    for key in ("exe", "output"):
        h.add_argument("--" + key, type=Path, required=True)
    h.add_argument("--commit", required=True)
    h.add_argument("--platform", choices=("linux", "windows"), required=True)
    r = sub.add_parser("review")
    for key in ("linux", "windows", "output"):
        r.add_argument("--" + key, type=Path, required=True)
    r.add_argument("--commit", required=True)
    args = p.parse_args()
    if args.action == "host":
        host(args.exe.resolve(), args.output.resolve(), args.commit, args.platform)
    else:
        review(args.linux, args.windows, args.output, args.commit)


if __name__ == "__main__":
    main()
