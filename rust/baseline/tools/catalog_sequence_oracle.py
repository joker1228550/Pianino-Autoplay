"""Compare a tiny raw decoder result with the pinned original C# parser."""
import argparse
import copy
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import re
import struct

from catalog_receipt import _strict_json

SOURCE = "6c975efab5714e6d49da2ef5c8f6b2eff2d6dc5fc9f573631fc4cd471cbb95f9"
RATIONAL_SOURCE = "3a24eaab9fb1337c283605afa3677371f9a70ffa61f397e9688cb439e4812db1"
IMPORTER = "4903b658b548b7de1f1aa01605b189580686e7bf0cbda7ffddcb95d31618aa80"
REGRESSION = "66ae8e323413f1c45d735bbe96308db86615e7ee8a5899361ac02495aa2b9378"
EVENTS = ((144, 48, 100), (128, 48, 0), (144, 60, 100), (128, 60, 0))
# The 110 BPM values follow the pinned direct column-duration formula, not
# accumulated clock increments. Compare original binary64 bits, independently
# of the .NET and Rust JSON writers' decimal spelling.
CASES = {
    120: (SOURCE, ("0000000000000000", "405f400000000000", "407f400000000000", "4087700000000000"),
          "406f400000000000"),
    110: (RATIONAL_SOURCE, ("0000000000000000", "40610ba2e8ba2e8c", "40810ba2e8ba2e8c", "408991745d1745d2"),
          "40710ba2e8ba2e8c"),
}
WARNING = "Online Sequencer: 2 мелодических нот; карта темпа сохранена."
COMMON = {"source_sha256", "original_bytes", "base_bpm", "native_notes", "duration_ms", "duration_ms_bits",
          "raw_events", "canceled_refused", "malformed_refused", "source_unchanged",
          "live_network", "physical_audio", "physical_input"}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def from_bits(value):
    return struct.unpack(">d", bytes.fromhex(value))[0]


def number(value, expected_bits):
    expected = from_bits(expected_bits)
    return (type(value) in (int, float) and math.isfinite(value)
            and abs(value - expected) <= 32 * math.ulp(expected))


def clock(value, bits, expected):
    return type(bits) is str and bits == expected and number(value, expected)


def verify(legacy, native):
    require(isinstance(legacy, dict) and isinstance(native, dict), "oracle object missing")
    require(set(legacy) == COMMON | {"schema", "assembly_version", "source_url", "keyboard",
                                     "warnings", "profile_opened"}, "legacy oracle shape differs")
    require(set(native) == COMMON | {"schema", "native_probe_sha256"}, "native oracle shape differs")
    require(legacy["schema"] == "pianino.catalog-sequence.legacy.v1"
            and native["schema"] == "pianino.catalog-sequence.native.v1"
            and legacy["assembly_version"] == "3.18.7.0", "oracle identity differs")
    require(legacy["profile_opened"] is False
            and legacy["source_url"] == "https://onlinesequencer.net/318701"
            and re.fullmatch(r"[0-9a-f]{64}", str(native["native_probe_sha256"])) is not None,
            "oracle context differs")
    bpm = legacy["base_bpm"]
    require(type(bpm) is int and bpm in CASES, "oracle tempo is not one of the two pinned cases")
    source, clocks, second_duration = CASES[bpm]
    for proof in (legacy, native):
        require(proof["source_sha256"] == source, "sequence source differs")
        for key, expected in (("original_bytes", 46), ("base_bpm", bpm), ("native_notes", 2)):
            require(type(proof[key]) is int and proof[key] == expected, f"oracle {key} differs")
        require(clock(proof["duration_ms"], proof["duration_ms_bits"], clocks[-1]), "oracle duration bits differ")
        for key in ("canceled_refused", "malformed_refused", "source_unchanged"):
            require(proof[key] is True, f"oracle {key} missing")
        for key in ("live_network", "physical_audio", "physical_input"):
            require(proof[key] is False, "pure decoder oracle overclaims device/network evidence")
        rows = proof["raw_events"]
        require(isinstance(rows, list) and len(rows) == 4, "raw event count differs")
        for row, expected, time in zip(rows, EVENTS, clocks):
            require(isinstance(row, dict) and set(row) == {"time_ms", "time_ms_bits", "status", "data1", "data2"},
                    "raw event shape differs")
            require(clock(row["time_ms"], row["time_ms_bits"], time), "raw event clock bits differ")
            require(all(type(row[key]) is int and row[key] == value
                        for key, value in zip(("status", "data1", "data2"), expected)),
                    "raw MIDI event differs")
    require([r["time_ms_bits"] for r in legacy["raw_events"]]
            == [r["time_ms_bits"] for r in native["raw_events"]], "C# and Rust binary clocks differ")
    keyboard = legacy["keyboard"]
    require(isinstance(keyboard, dict) and set(keyboard) == {"notation", "octave", "notes"}
            and keyboard["notation"] == "8t" and type(keyboard["octave"]) is int
            and keyboard["octave"] == 0, "reference keyboard projection differs")
    rows = keyboard["notes"]
    require(isinstance(rows, list) and len(rows) == 2, "reference keyboard note count differs")
    for row, expected in zip(rows, ((clocks[0], clocks[1], 48, 100), (clocks[2], second_duration, 60, 100))):
        require(isinstance(row, dict) and set(row) == {"start_ms", "duration_ms", "start_ms_bits", "duration_ms_bits", "pitch", "velocity"}
                and clock(row["start_ms"], row["start_ms_bits"], expected[0])
                and clock(row["duration_ms"], row["duration_ms_bits"], expected[1])
                and type(row["pitch"]) is int and row["pitch"] == expected[2]
                and type(row["velocity"]) is int and row["velocity"] == expected[3],
                "reference keyboard note differs")
    require(legacy["warnings"] == [WARNING], "reference conversion disclosure differs")
    return dict(raw_decoder_interop_verified=True, original_bytes=46, native_notes=2,
                raw_events=4, base_bpm=bpm, duration_ms=from_bits(clocks[-1]), duration_ms_bits=clocks[-1],
                exact_binary64_clocks_verified=True, rational_tempo_verified=bpm == 110,
                legacy_keyboard_notes=2, legacy_notation="8t",
                native_keyboard_projection_compared=False, source_unchanged=True,
                live_network_verified=False, physical_audio_verified=False,
                physical_input_verified=False)


def collect(legacy_path, native_path, source_root, source_path, probe, output):
    legacy_bytes, native_bytes = legacy_path.read_bytes(), native_path.read_bytes()
    require(len(legacy_bytes) <= 16384 and len(native_bytes) <= 16384, "oracle receipt too large")
    result = verify(_strict_json(legacy_bytes), _strict_json(native_bytes))
    source = CASES[result["base_bpm"]][0]
    for path, expected in (("Tower Unite Instrument Autoplayer/Core/OnlineSequencerImporter.cs", IMPORTER),
                           ("Tests/OnlineSequencerRegressionTests.cs", REGRESSION)):
        require(sha256((source_root / path).read_bytes()).hexdigest() == expected, "legacy source pin differs")
    require(sha256(source_path.read_bytes()).hexdigest() == source, "source changed after comparison")
    commit = os.environ.get("GITHUB_SHA", "")
    require(re.fullmatch(r"[0-9a-f]{40}", commit) is not None, "missing exact source commit")
    proof = dict(schema="pianino.catalog-sequence.interop.v1", commit=commit,
                 importer_sha256=IMPORTER, regression_sha256=REGRESSION, source_sha256=source,
                 legacy_probe_sha256=sha256(probe.read_bytes()).hexdigest(),
                 legacy_receipt_sha256=sha256(legacy_bytes).hexdigest(),
                 native_receipt_sha256=sha256(native_bytes).hexdigest(), **result)
    with output.open("x", encoding="utf-8") as file:
        file.write(json.dumps(proof, ensure_ascii=False, indent=2) + "\n")
    print(f"CATALOG_SEQUENCE_INTEROP_PASS BPM {result['base_bpm']}, 46 bytes, 4 raw events, exact binary64 clocks; separate legacy keyboard projection")


def fixture_pair(bpm):
    source, clocks, second = CASES[bpm]
    common = dict(source_sha256=source, original_bytes=46, base_bpm=bpm, native_notes=2,
                  duration_ms=from_bits(clocks[-1]), duration_ms_bits=clocks[-1],
                  raw_events=[dict(time_ms=from_bits(t), time_ms_bits=t, status=s, data1=p, data2=v)
                              for t, (s, p, v) in zip(clocks, EVENTS)],
                  canceled_refused=True, malformed_refused=True, source_unchanged=True,
                  live_network=False, physical_audio=False, physical_input=False)
    legacy = dict(common, schema="pianino.catalog-sequence.legacy.v1", assembly_version="3.18.7.0",
                  source_url="https://onlinesequencer.net/318701", profile_opened=False,
                  warnings=[WARNING], keyboard=dict(notation="8t", octave=0, notes=[
                      dict(start_ms=from_bits(clocks[0]), duration_ms=from_bits(clocks[1]),
                           start_ms_bits=clocks[0], duration_ms_bits=clocks[1], pitch=48, velocity=100),
                      dict(start_ms=from_bits(clocks[2]), duration_ms=from_bits(second),
                           start_ms_bits=clocks[2], duration_ms_bits=second, pitch=60, velocity=100)]))
    native = dict(common, schema="pianino.catalog-sequence.native.v1", native_probe_sha256="a" * 64)
    return legacy, native


def self_test():
    rejected = 0
    for bpm in CASES:
        legacy, native = fixture_pair(bpm)
        assert verify(legacy, native)["native_keyboard_projection_compared"] is False
        # Decimal display may differ while exact originating bits agree.
        rounded = copy.deepcopy(legacy)
        for row in rounded["raw_events"]:
            row["time_ms"] = float(format(row["time_ms"], ".15g"))
        assert verify(rounded, native)["exact_binary64_clocks_verified"] is True
        for index, mutate in enumerate((
            lambda p: p.update(source_sha256="0" * 64),
            lambda p: p.update(native_notes=True),
            lambda p: p.update(duration_ms=749),
            lambda p: p.update(duration_ms_bits="4087700000000001"),
            lambda p: p.update(raw_events=[]),
            lambda p: p["raw_events"][1].update(status=144),
            lambda p: p["raw_events"][2].update(time_ms=501),
            lambda p: p["raw_events"][1].update(time_ms_bits="40610ba2e8ba2e8b"),
            lambda p: p.update(physical_audio=True),
            lambda p: p.update(source_unchanged=False),
            lambda p: p.update(extra="unexpected"),
        )):
            for target in (0, 1):
                pair = copy.deepcopy([legacy, native])
                mutate(pair[target])
                try:
                    verify(*pair)
                except ValueError:
                    rejected += 1
                else:
                    raise AssertionError(f"accepted changed oracle {bpm}/{index}/{target}")
    print(f"CATALOG_SEQUENCE_ORACLE_SELF_TEST_PASS 120/110 BPM; {rejected} altered receipts refused")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--legacy", type=Path)
    parser.add_argument("--native", type=Path)
    parser.add_argument("--source-root", type=Path)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--probe", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.self_test:
        self_test()
    else:
        if any(value is None for value in (args.legacy, args.native, args.source_root,
                                           args.source, args.probe, args.output)):
            parser.error("all source, receipt, probe and output paths are required")
        collect(args.legacy, args.native, args.source_root, args.source, args.probe, args.output)
