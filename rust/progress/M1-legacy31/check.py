"""Compare synthetic SongDocument 3.1 inputs with saved .NET 3.18.7 timelines."""
import codecs
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parent.parent
REQUIRED = {
    "Format", "Notes", "NormalDelayMs", "FastDelayMs", "SingleKeyHoldMs",
    "ChordInternalDelayMs", "MaxNotesPerBurst", "BurstGapMs", "Delays",
    "Mappings", "TimedNotes", "DurationMs", "TimingReferenceNormalMs",
}


def build(work):
    subprocess.run(["cargo", "build", "--manifest-path", RUST / "Cargo.toml",
                    "--target-dir", work, "--release", "--frozen", "-p", "pianino-midi"],
                   check=True)
    out = work / "release"
    driver = work / ("driver.exe" if os.name == "nt" else "driver")
    subprocess.run(["rustc", "--edition=2024", "-Dwarnings", HERE / "driver.rs",
                    "--extern", f"pianino_midi={out}/libpianino_midi.rlib",
                    "-L", f"dependency={out}/deps", "-o", driver], check=True)
    return driver


def variants(raw):
    # Preserve the exact fixture for the first run. The remaining inputs
    # exercise the BOM forms from M1.23 and Windows line endings in Rust.
    yield raw
    text = raw.decode("utf-8").replace("\n", "\r\n")
    for bom, encoding in [(codecs.BOM_UTF8, "utf-8"),
                          (codecs.BOM_UTF16_LE, "utf-16-le"), (codecs.BOM_UTF16_BE, "utf-16-be"),
                          (codecs.BOM_UTF32_LE, "utf-32-le"), (codecs.BOM_UTF32_BE, "utf-32-be")]:
        yield bom + text.encode(encoding)


def compare(case, rows):
    header, *attacks = rows
    version, duration, length_us = header.split("\t")
    assert version == case["source_format"] == "3.1"
    assert case["prepared_format"] == "3.2"
    assert case["midi_events"] == 0 and case["has_original_midi"] is False
    # Each reference time in the two fixtures is exactly representable in f64.
    assert float(duration) == case["duration_ms"], (duration, case["duration_ms"])
    assert len(attacks) == len(case["attacks"]) > 0
    deviations = [abs(int(length_us) - 1000 * case["duration_ms"])]
    for i, (row, ref) in enumerate(zip(attacks, case["attacks"], strict=True)):
        key, pitch, velocity, start, hold, start_us, end_us = row.split("\t")
        observed = (chr(int(key)), int(pitch), int(velocity), float(start), float(hold))
        expected = (ref["key"], ref["midi"], ref["velocity"], ref["start_ms"], ref["duration_ms"])
        assert observed == expected, (case["file"], i, observed, expected)
        deviations.extend((abs(int(start_us) - 1000 * ref["start_ms"]),
                           abs(int(end_us) - 1000 * (ref["start_ms"] + ref["duration_ms"]))))
    assert max(deviations) <= 10, (case["file"], deviations)
    return max(deviations)


def negatives(doc):
    def encode(value, header="3.1"):
        return (f"Version: {header}\n" + json.dumps(value)).encode()

    for field in sorted(REQUIRED):
        reduced = doc.copy()
        del reduced[field]
        yield encode(reduced), f"JSON.{field} ", "Отсутствует обязательное поле"
    conflict = ("JSON.Format ", "Версия в заголовке и в документе не совпадает")
    yield encode(doc, "3.2"), *conflict
    newer = dict(doc, Format="3.2")
    yield encode(newer), *conflict
    # The same payload with a matching 3.2 header must now require MidiEvents.
    yield encode(newer, "3.2"), "3.2", "отсутствует поле MidiEvents"


def check_case(work, driver, case):
    name = case["file"]
    fixture = HERE / "fixtures" / name
    raw = fixture.read_bytes()
    modified = fixture.stat().st_mtime_ns
    assert sha256(raw).hexdigest() == case["source_sha256"].lower()
    header, body = raw.decode("utf-8").split("\n", 1)
    assert header == "Version: 3.1" and "\r" not in body
    doc = json.loads(body)
    assert set(doc) == REQUIRED and doc["Format"] == "3.1"
    assert doc["Notes"] == case["notes"]
    assert bool(doc["TimedNotes"]) == (name == "timed.autoplay")

    def run(data, folder):
        return subprocess.check_output([driver, name], cwd=folder, input=data).decode("utf-8").splitlines()

    errors = []
    for i, data in enumerate(variants(raw)):
        folder = work / f"{name}-{i}"
        folder.mkdir()
        errors.append(compare(case, run(data, folder)))
        for copy in ("original.autoplay", "score.autoplay"):
            assert (folder / copy).read_bytes() == data
    bad = work / f"{name}-invalid"
    bad.mkdir()
    failures = 0
    for data, location, why in negatives(doc):
        result, = run(data, bad)
        assert result.startswith("error\t") and location in result and why in result, (location, result)
        assert not any(bad.iterdir())
        failures += 1
    assert fixture.read_bytes() == raw and fixture.stat().st_mtime_ns == modified
    print(f"PASS {name} attacks={len(case['attacks'])} duration_ms={case['duration_ms']} "
          f"max_project_delta_us={max(errors):g} identical_roundtrips={len(errors)} rejected={failures}")


def main():
    if not __debug__:
        raise RuntimeError("Run with Python assertions enabled")
    reference = json.loads((HERE / "reference.json").read_bytes())
    receipt = json.loads((RUST / "reference/package-receipt3187.json").read_bytes())
    assert reference["synthetic"] is True
    assert reference["assembly_sha256"].lower() == receipt["application_sha256"]
    assert reference["windows_input_sha256"].lower() == receipt["runtime_sha256"]["WindowsInput.dll"]
    assert sorted(c["file"] for c in reference["cases"]) == ["manual.autoplay", "timed.autoplay"]
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        driver = build(work)
        for case in reference["cases"]:
            check_case(work, driver, case)


if __name__ == "__main__":
    main()
