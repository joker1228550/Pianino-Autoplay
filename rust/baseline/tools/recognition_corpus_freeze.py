#!/usr/bin/env python3
"""Freeze/verify a local §13.4 recognition corpus; never claim model acceptance."""
import argparse
from collections import Counter
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import wave

SCHEMA = "pianino-recognition-corpus-plan-v1"
RECEIPT = "pianino-recognition-corpus-freeze-v1"
CLASSES = ("clean-piano", "quiet-tail", "fast-repeat", "pedal-chords", "vocal-accompaniment",
           "mixed-orchestra", "drums", "noise", "compressed-source", "silence", "repeat-seam-16s")
SPLITS = ("development", "final")
TOKEN = re.compile(r"[a-z0-9][a-z0-9-]{0,63}\Z")
HASH = re.compile(r"[0-9a-f]{64}\Z")
MAX_JSON = 32 * 1024**2
MAX_AUDIO = 4 * 1024**3
MAX_SECONDS = 128
FIELDS = {"id", "file", "source_sha256", "source_group", "kind", "permission", "provenance",
          "annotation", "training_exposure", "development_history", "split", "classes",
          "velocity_truth", "truth"}
NOTE_FIELDS = {"on", "off", "pitch", "program", "drum", "velocity"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(data):
    return sha256(data).hexdigest()


def read_json(path):
    require(path.is_file() and not path.is_symlink(), "Expected regular JSON file")
    with path.open("rb") as stream:
        raw = stream.read(MAX_JSON + 1)
    require(len(raw) <= MAX_JSON, "JSON exceeds size limit")

    def unique(pairs):
        obj = {}
        for key, value in pairs:
            require(key not in obj, "Duplicate JSON key: " + key)
            obj[key] = value
        return obj

    def reject(value):
        raise ValueError("Invalid JSON constant: " + value)

    return raw, json.loads(raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=reject)


def describe(value):
    return isinstance(value, str) and 1 <= len(value.strip()) <= 512 and all(c.isprintable() for c in value)


def audio_identity(path, budget):
    require(path.is_file() and not path.is_symlink(), "Expected regular WAV file")
    with path.open("rb") as stream:
        before = path.stat()
        require(44 <= before.st_size <= min(budget, MAX_SECONDS * 192000 * 4 + 1048576),
                "WAV exceeds size/budget limit")
        full = sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            full.update(block)
        stream.seek(0)
        with wave.open(stream, "rb") as wav:
            channels, width, rate, frames, compression, _ = wav.getparams()
            require(channels in (1, 2) and width == 2 and compression == "NONE"
                    and 8000 <= rate <= 192000 and 0 < frames <= rate * MAX_SECONDS,
                    "Expected bounded mono/stereo PCM16 WAV")
            # Include geometry: identical bytes at a different sample rate are different audio.
            pcm = sha256(f"pcm16le:{channels}:{rate}:{frames}:".encode("ascii"))
            remaining = frames
            while remaining:
                count = min(8192, remaining)
                data = wav.readframes(count)
                require(len(data) == count * channels * width, "Truncated PCM")
                pcm.update(data)
                remaining -= count
        stream.seek(0)
        again = sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            again.update(block)
        after = path.stat()
        require(full.digest() == again.digest() and
                (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns) ==
                (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns), "WAV changed during verification")
    return dict(bytes=before.st_size, wav_sha256=full.hexdigest(), pcm_geometry_sha256=pcm.hexdigest(),
                channels=channels, rate=rate, frames=frames)


def check_truth(notes, seconds, classes, velocity_truth):
    require(isinstance(notes, list) and len(notes) <= 20000, "Invalid annotation size")
    for n in notes:
        require(isinstance(n, dict) and set(n) == NOTE_FIELDS, "Invalid note fields")
        require(all(type(n[k]) in (int, float) and math.isfinite(n[k]) for k in ("on", "off"))
                and 0 <= n["on"] < n["off"] <= seconds, "Invalid annotation clock")
        require(all(type(n[k]) is int and lo <= n[k] <= 127 for k, lo in
                    (("pitch", 0), ("program", 0), ("velocity", 1)))
                and type(n["drum"]) is bool and (not n["drum"] or n["program"] == 0), "Invalid MIDI labels")
        require(velocity_truth != "not-annotated" or n["velocity"] == 64, "Invented annotation velocity")
    if "silence" in classes:
        require(not notes and classes == ["silence"], "Silence must have no annotated notes or other class")
    else:
        require(bool(notes), "Non-silence class requires annotation")
    if "clean-piano" in classes:
        require(all(not n["drum"] and 0 <= n["program"] <= 7 for n in notes), "Clean piano labels contradict class")
    if "drums" in classes:
        require(any(n["drum"] for n in notes), "Drum class requires a drum label")
    if "repeat-seam-16s" in classes:
        key = lambda n: (n["drum"], n["program"], n["pitch"])
        left = {key(n) for n in notes if 15 <= n["on"] < 16}
        right = {key(n) for n in notes if 16 <= n["on"] <= 17}
        require(seconds > 16 and bool(left & right), "Missing repeated note across 16-second seam")


def freeze(manifest):
    raw, data = read_json(manifest)
    require(isinstance(data, dict) and set(data) == {"schema", "cases"} and data["schema"] == SCHEMA,
            "Unknown corpus plan schema")
    cases = data["cases"]
    require(isinstance(cases, list) and 30 <= len(cases) <= 64, "Require 30–64 fragments")
    ids, filenames, hashes, pcm_hashes, groups, coverage, rows = set(), set(), set(), set(), {}, Counter(), []
    total = 0
    for case in cases:
        require(isinstance(case, dict) and set(case) == FIELDS, "Invalid case fields")
        name, filename, group = case["id"], case["file"], case["source_group"]
        require(isinstance(name, str) and TOKEN.fullmatch(name) and name not in ids, "Duplicate/invalid case ID")
        require(isinstance(group, str) and TOKEN.fullmatch(group), "Invalid source group")
        require(isinstance(filename, str) and re.fullmatch(r"[A-Za-z0-9_-]{1,64}\.wav", filename)
                and filename.casefold() not in filenames, "Duplicate/invalid WAV basename")
        split = case["split"]
        require(split in SPLITS and groups.get(group, split) == split, "Source group crosses split")
        require(case["kind"] in ("recorded", "sampled-render") and
                all(describe(case[k]) for k in ("permission", "provenance", "annotation")), "Missing source declarations")
        exposure, history = case["training_exposure"], case["development_history"]
        require(exposure in ("known-overlap", "unverified", "declared-unseen") and
                history in ("previously-used", "new-development", "reserved-before-tuning"), "Invalid exposure declaration")
        require(split != "final" or (exposure != "known-overlap" and history == "reserved-before-tuning"),
                "Final case is known training/development material")
        require(split != "development" or history != "reserved-before-tuning", "Reserved case in development split")
        classes = case["classes"]
        require(isinstance(classes, list) and classes and all(isinstance(c, str) and c in CLASSES for c in classes)
                and len(classes) == len(set(classes)), "Invalid class list")
        checksum = case["source_sha256"]
        require(isinstance(checksum, str) and HASH.fullmatch(checksum) and checksum not in hashes,
                "Duplicate/invalid WAV SHA-256")
        audio = audio_identity(manifest.parent / filename, MAX_AUDIO - total)
        require(audio["wav_sha256"] == checksum, "WAV SHA-256 mismatch")
        require(audio["pcm_geometry_sha256"] not in pcm_hashes, "Duplicate decoded PCM")
        require(case["velocity_truth"] in ("annotation", "not-annotated"), "Invalid velocity declaration")
        check_truth(case["truth"], audio["frames"] / audio["rate"], classes, case["velocity_truth"])
        truth_bytes = json.dumps(case["truth"], sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")
        ids.add(name); filenames.add(filename.casefold()); hashes.add(checksum); pcm_hashes.add(audio["pcm_geometry_sha256"])
        groups[group] = split
        total += audio["bytes"]
        coverage.update((split, c) for c in classes)
        rows.append(dict(id=name, source_group=group, split=split, classes=sorted(classes),
                         kind=case["kind"], training_exposure=exposure, development_history=history,
                         notes=len(case["truth"]), truth_sha256=digest(truth_bytes), **audio))
    counts = Counter(r["split"] for r in rows)
    require(all(counts[s] >= 10 for s in SPLITS), "Require at least ten fragments in each split")
    missing = [f"{s}:{c}" for s in SPLITS for c in CLASSES if not coverage[s, c]]
    require(not missing, "Missing class coverage: " + ", ".join(missing))
    require(read_json(manifest)[0] == raw, "Manifest changed during verification")
    return dict(schema=RECEIPT, manifest_sha256=digest(raw), cases=rows, case_count=len(rows), audio_bytes=total,
                split_counts=dict(counts), class_coverage={s: {c: coverage[s, c] for c in CLASSES} for s in SPLITS},
                declared_source_group_split_verified=True, exact_audio_duplicates_rejected=True,
                permission_and_exposure_independently_verified=False, independent_holdout_verified=False,
                class_labels_independently_verified=False, recognition_measured=False, accepted=False,
                remaining_checks=["30-minute task", "nonzero start", "window boundary", "interruption",
                                  "timing/memory/cache", "listening", "both recognition engines", "final heldout review"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("freeze", "verify"))
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--receipt", type=Path, required=True)
    args = parser.parse_args()
    result = freeze(args.manifest)
    if args.action == "freeze":
        with args.receipt.open("x", encoding="utf-8", newline="\n") as out:
            json.dump(result, out, indent=2, ensure_ascii=False, sort_keys=True, allow_nan=False)
            out.write("\n")
    else:
        _, stored = read_json(args.receipt)
        # Canonical serialization prevents bool/int equality from hiding a changed receipt.
        canonical = lambda value: json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)
        require(canonical(stored) == canonical(result), "Frozen receipt differs")
    print("CORPUS_STRUCTURE_VERIFIED", result["case_count"], "recognition/holdout acceptance remains open")


if __name__ == "__main__":
    main()
