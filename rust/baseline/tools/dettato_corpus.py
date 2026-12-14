#!/usr/bin/env python3
"""Stage a local, annotated WAV corpus for the independent Dettato CPU gate.

Use only with recordings you are authorised to analyse. There are no network
requests, no downloads, no published audio or model weights. The caller
supplies the source classification and complete, independently checked truth.
By default only single-context excerpts are accepted; --long explicitly
stages full compositions for evaluate-long, with no network or artifact upload.
"""
import argparse
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import tempfile
import wave

from dettato_eval import (LOCK, digest, pinned_files, require, verify_file,
                          verify_models, write_json, read_json)

SCHEMA = "pianino-dettato-local-corpus-v1"
MAX_CASES = 64
MAX_SECONDS = 16
MAX_LONG_SECONDS = 1800
MAX_TOTAL_BYTES = 4 * 1024**3
MAX_NOTES = 20000
NOTE_FIELDS = {"on", "off", "pitch", "program", "drum", "velocity"}


def copy_exact(source, destination, size, expected):
    require(not source.is_symlink() and source.is_file(), "Source must be a regular file")
    with source.open("rb") as inp, destination.open("xb") as out:
        h = sha256()
        seen = 0
        while True:
            block = inp.read(min(1024 * 1024, size - seen + 1))
            if not block:
                break
            seen += len(block)
            require(seen <= size, "Source exceeds declared size")
            h.update(block)
            out.write(block)
        require(seen == size and h.hexdigest() == expected, "Source changed during staging")
    verify_file(destination, size, expected)


def wav_geometry(path, long=False):
    require(not path.is_symlink() and path.is_file(), "WAV must be a regular file")
    size = path.stat().st_size
    limit = MAX_LONG_SECONDS if long else MAX_SECONDS
    require(44 <= size <= limit * 192000 * 4 + 1024 * 1024, "WAV size outside local corpus bounds")
    with wave.open(str(path), "rb") as w:
        channels, width, rate, frames, compression, _ = w.getparams()
        require(channels in (1, 2) and width == 2 and compression == "NONE"
                and 8000 <= rate <= 192000 and 0 < frames <= rate * limit
                and (not long or frames > rate * MAX_SECONDS),
                "Use mono/stereo PCM16 WAV, 8–192 kHz, within selected duration bounds")
        left = frames
        while left:
            n = min(left, 8192)
            require(len(w.readframes(n)) == n * channels * width, "Truncated PCM")
            left -= n
    return size, rate, frames / rate


def valid_truth(notes, duration):
    require(isinstance(notes, list) and len(notes) <= MAX_NOTES, "Invalid truth note count")
    for row in notes:
        require(isinstance(row, dict) and set(row) == NOTE_FIELDS, "Invalid truth note fields")
        require(type(row["on"]) in (int, float) and type(row["off"]) in (int, float)
                and math.isfinite(row["on"]) and math.isfinite(row["off"])
                and 0 <= row["on"] < row["off"] <= duration, "Truth note outside source clock")
        for field, low, high in (("pitch", 0, 127), ("program", 0, 127), ("velocity", 1, 127)):
            require(type(row[field]) is int and low <= row[field] <= high,
                    "Invalid truth " + field)
        require(type(row["drum"]) is bool and (not row["drum"] or row["program"] == 0),
                "Invalid drum routing")


def description(value, label):
    require(isinstance(value, str) and 1 <= len(value) <= 512
            and all(c.isprintable() for c in value), "Invalid " + label)
    return value


def read_manifest(path, long=False):
    require(not path.is_symlink() and path.is_file() and path.stat().st_size <= 32 * 1024 * 1024,
            "Invalid local manifest")
    data = read_json(path)
    require(isinstance(data, dict) and set(data) == {"schema", "cases"}
            and data["schema"] == SCHEMA, "Unknown corpus schema")
    cases = data["cases"]
    require(isinstance(cases, list) and 1 <= len(cases) <= MAX_CASES, "Invalid corpus size")
    ids = set()
    prepared = []
    total_bytes = 0
    for case in cases:
        require(isinstance(case, dict) and set(case) == {
            "id", "file", "source_sha256", "kind", "provenance", "annotation", "truth",
        }, "Invalid corpus case fields")
        name = case["id"]
        require(isinstance(name, str) and re.fullmatch(r"[a-z0-9][a-z0-9-]{0,63}", name)
                and name not in ids, "Invalid or duplicate case ID")
        ids.add(name)
        filename = case["file"]
        require(isinstance(filename, str) and Path(filename).name == filename
                and "/" not in filename and "\\" not in filename
                and filename.lower().endswith(".wav"), "Use a WAV basename next to the manifest")
        source = path.parent / filename
        checksum = case["source_sha256"]
        require(isinstance(checksum, str) and re.fullmatch(r"[0-9a-f]{64}", checksum),
                "Expected exact WAV SHA-256")
        size, rate, duration = wav_geometry(source, long)
        total_bytes += size
        require(total_bytes <= MAX_TOTAL_BYTES, "Corpus exceeds 4 GiB local WAV budget")
        require(digest(source) == checksum, "WAV SHA-256 mismatch")
        require(case["kind"] in ("recorded", "sampled-render"), "Explicit source kind required")
        provenance = description(case["provenance"], "source provenance")
        annotation = description(case["annotation"], "complete annotation provenance")
        valid_truth(case["truth"], duration)
        row = dict(id=name, file=name + ".wav", source_sha256=checksum, rate=rate,
                   seconds=duration, kind=case["kind"], provenance=provenance,
                   annotation=annotation, truth=case["truth"])
        prepared.append((source, size, row))
    return prepared


def stage_corpus(work, prepared, long=False):
    folder = work / "corpus"
    folder.mkdir()
    rows = []
    for source, size, row in prepared:
        target = folder / row["file"]
        copy_exact(source, target, size, row["source_sha256"])
        _, rate, duration = wav_geometry(target, long)
        require(rate == row["rate"] and duration == row["seconds"], "Staged WAV geometry changed")
        rows.append(row)
    write_json(work / "evidence" / "corpus.json", rows)


def prepare(work, models, manifest, long=False):
    require(not work.exists(), "Use a new isolated work directory")
    require(not models.is_symlink() and models.is_dir(), "Expected a local model directory")
    # Validate every input before creating the destination.
    prepared = read_manifest(manifest, long)
    verify_models(models)
    work.mkdir()
    (work / "evidence").mkdir()
    stage_corpus(work, prepared, long)
    target_models = work / "models"
    target_models.mkdir()
    for name, _, filename, size, checksum in pinned_files():
        folder = target_models / name
        folder.mkdir(exist_ok=True)
        copy_exact(models / name / filename, folder / filename, size, checksum)
    rows = verify_models(target_models)
    write_json(work / "evidence" / "weights.json", dict(
        verified=True, lock_sha256=LOCK, files=rows, total_bytes=sum(r["bytes"] for r in rows),
        acquired="local-verified-copy"))
    print("M1_DETTATO_LOCAL_CORPUS_STAGED", len(prepared),
          "full compositions" if long else "single-context cases")


def self_test():
    from dettato_eval import fixture, note
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        wav = root / "recording.wav"
        truth = [note(.1, .4, 60)]
        fixture(wav, 16000, 1., truth)
        case = dict(id="test-clip", file=wav.name, source_sha256=digest(wav),
                    kind="sampled-render", provenance="test fixture, not a recording",
                    annotation="generated complete truth", truth=truth)
        manifest = root / "corpus.json"
        def set_case(value):
            manifest.write_text(json.dumps(dict(schema=SCHEMA, cases=[value])), encoding="utf-8")
        set_case(case)
        prepared = read_manifest(manifest)
        work = root / "work"
        work.mkdir()
        (work / "evidence").mkdir()
        stage_corpus(work, prepared)
        row = read_json(work / "evidence" / "corpus.json")[0]
        assert row["kind"] == "sampled-render" and row["rate"] == 16000 and row["seconds"] == 1.
        assert digest(work / "corpus" / row["file"]) == case["source_sha256"]
        for bad in (dict(case, source_sha256="0" * 64), dict(case, file="../recording.wav"),
                    dict(case, truth=[note(.2, 1.1, 60)]), dict(case, kind="unknown"),
                    dict(case, truth=[dict(truth[0], drum="false")])):
            set_case(bad)
            try:
                read_manifest(manifest)
            except ValueError:
                pass
            else:
                raise AssertionError("Invalid corpus accepted")
        set_case(case)
        before = wav.read_bytes()
        try:
            stage_corpus(work, prepared)
        except FileExistsError:
            pass
        else:
            raise AssertionError("Existing corpus overwritten")
        assert wav.read_bytes() == before
        # A long input is rejected by the old path, not silently clipped.
        long_wav = root / "long.wav"
        long_truth = [note(15.7,16.4,60)]
        fixture(long_wav, 8000, 17., long_truth)
        set_case(dict(case,file=long_wav.name,source_sha256=digest(long_wav),truth=long_truth))
        try:
            read_manifest(manifest)
        except ValueError:
            pass
        else:
            raise AssertionError("Long WAV accepted by short-context staging")
        long_prepared = read_manifest(manifest, True)
        long_work = root / "long-work"
        long_work.mkdir()
        (long_work / "evidence").mkdir()
        stage_corpus(long_work,long_prepared,True)
        assert read_json(long_work / "evidence" / "corpus.json")[0]["seconds"] == 17.
        set_case(case)
        try:
            read_manifest(manifest,True)
        except ValueError:
            pass
        else:
            raise AssertionError("Short WAV accepted by full-composition staging")
    print("M1_DETTATO_LOCAL_CORPUS_SELF_TEST_PASS")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=("self-test", "prepare"))
    p.add_argument("--work", type=Path)
    p.add_argument("--models", type=Path)
    p.add_argument("--manifest", type=Path)
    p.add_argument("--long", action="store_true")
    a = p.parse_args()
    if a.action == "self-test":
        self_test()
    else:
        require(all(x is not None for x in (a.work, a.models, a.manifest)), "Specify all three paths")
        prepare(a.work.absolute(), a.models.absolute(), a.manifest.absolute(), a.long)


if __name__ == "__main__":
    main()
