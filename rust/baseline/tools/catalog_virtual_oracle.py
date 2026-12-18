"""Compare 24 tiny VP notation/timing cases with the pinned original C# importer."""
import argparse
import copy
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import re
import struct

from catalog_receipt import _equal, _strict_json

IMPORTER = "c532d06d5f07f67c7e2acb12cfc981e9b4db9726257a1e2e741f81dc40d451e5"
INPUT = "c628a38b8fbed8fa2b3e7b6831a475c4f24b75d1fddefd3470fa0093ac58b9ab"
COMMON = {"source_sha256", "input_sha256", "probe_sha256", "cases", "source_unchanged",
          "default_normal_ms", "default_fast_ms", "live_network", "physical_audio", "physical_input"}
CASE_FIELDS = {"id", "raw_hex", "difficulty_hex", "duration_ms", "tempo", "notation_hex",
               "chords", "fast_groups", "pauses", "skipped", "normal_events", "fast_events",
               "pause_weight_bits", "speed_suggestion_applied", "normal_ms", "fast_ms", "bpm",
               "short_ms", "long_ms", "extended_ms", "delay_source_hex"}
# Independent anchors connect this oracle to the two native-window HTML fixtures.
ANCHORS = {
    "fixture-duration": dict(notation_hex='[asdf]{abc},d\n{you}{for}\n'.encode().hex(),
                             chords=1, fast_groups=3, pauses=1, skipped=0,
                             normal_events=2, fast_events=9, pause_weight_bits="4008000000000000",
                             speed_suggestion_applied=True, normal_ms=1263, fast_ms=631,
                             bpm=48, short_ms=947, long_ms=2210, extended_ms=3789,
                             delay_source_hex="оценка по времени прохождения этой песни".encode().hex()),
    "fixture-tempo": dict(notation_hex='{asd}{!"#},e\n'.encode().hex(),
                          chords=0, fast_groups=2, pauses=1, skipped=0,
                          normal_events=1, fast_events=6, pause_weight_bits="4008000000000000",
                          speed_suggestion_applied=True, normal_ms=500, fast_ms=250,
                          bpm=120, short_ms=375, long_ms=875, extended_ms=1500,
                          delay_source_hex="оценка по TEMPO страницы; текст нот не содержит точной MIDI-шкалы".encode().hex()),
}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def corpus(data=None):
    if data is None:
        data = (Path(__file__).resolve().parents[2] / "crates/neon/src/catalog_virtual/oracle-cases.tsv").read_bytes()
    require(sha256(data).hexdigest() == INPUT, "VP oracle input pin differs")
    lines = data.decode("utf-8").splitlines()
    require(lines[0] == "id\traw_hex\tdifficulty_hex\tduration_ms\ttempo" and len(lines) == 25,
            "VP oracle corpus shape differs")
    result = []
    for line in lines[1:]:
        identity, raw, difficulty, duration, tempo = line.split("\t")
        result.append(dict(id=identity, raw_hex=raw, difficulty_hex=difficulty,
                           duration_ms=None if duration == "-" else int(duration),
                           tempo=None if tempo == "-" else int(tempo)))
    return result


def check_case(row, expected):
    require(isinstance(row, dict) and set(row) == CASE_FIELDS, "VP oracle case shape differs")
    require(_equal({key: row[key] for key in expected}, expected), "VP oracle changed its input case")
    for key in ("notation_hex", "delay_source_hex"):
        value = row[key]
        require(type(value) is str and len(value) <= 8192 and len(value) % 2 == 0
                and re.fullmatch(r"[0-9a-f]*", value) is not None, f"VP oracle {key} differs")
        bytes.fromhex(value).decode("utf-8")
    require(row["notation_hex"] != "", "VP oracle lost notation")
    for key in ("chords", "fast_groups", "pauses", "skipped", "normal_events", "fast_events"):
        require(type(row[key]) is int and 0 <= row[key] <= 1000, f"VP oracle {key} differs")
    require(row["normal_events"] + row["fast_events"] > 0, "VP oracle lost playable events")
    require(type(row["pause_weight_bits"]) is str
            and re.fullmatch(r"[0-9a-f]{16}", row["pause_weight_bits"]) is not None,
            "VP pause-weight binary64 shape differs")
    weight = struct.unpack(">d", bytes.fromhex(row["pause_weight_bits"]))[0]
    require(math.isfinite(weight) and 0 <= weight <= 1000, "VP pause-weight is invalid")
    require(type(row["speed_suggestion_applied"]) is bool, "VP suggestion marker differs")
    for key, lo, hi in (("normal_ms", 30, 1500), ("fast_ms", 15, 750), ("bpm", 0, 1999),
                        ("short_ms", 1, 4500), ("long_ms", 1, 4500), ("extended_ms", 1, 4500)):
        require(type(row[key]) is int and lo <= row[key] <= hi, f"VP oracle {key} is out of range")
    if row["id"] in ANCHORS:
        require(_equal({key: row[key] for key in ANCHORS[row["id"]]}, ANCHORS[row["id"]]),
                "VP fixture anchor differs from the pinned notation/timing contract")


def verify(legacy, native, inputs=None):
    inputs = corpus() if inputs is None else inputs
    require(isinstance(legacy, dict) and isinstance(native, dict), "VP oracle object missing")
    for proof, name in ((legacy, "legacy"), (native, "native")):
        require(set(proof) == COMMON | {"schema"}, "VP oracle fields differ")
        require(proof["schema"] == f"pianino.catalog-virtual.{name}.v1", "VP oracle schema differs")
        require(proof["source_sha256"] == IMPORTER and proof["input_sha256"] == INPUT,
                "VP oracle source identity differs")
        require(re.fullmatch(r"[0-9a-f]{64}", str(proof["probe_sha256"])) is not None,
                "VP oracle probe hash missing")
        require(proof["source_unchanged"] is True, "VP oracle source was changed")
        for key in ("live_network", "physical_audio", "physical_input"):
            require(proof[key] is False, "pure VP oracle overclaims network or device evidence")
        for key, expected in (("default_normal_ms", 200), ("default_fast_ms", 100)):
            require(type(proof[key]) is int and proof[key] == expected, "VP explicit portable defaults differ")
        require(isinstance(proof["cases"], list) and len(proof["cases"]) == len(inputs) == 24,
                "VP oracle case count differs")
        for row, expected in zip(proof["cases"], inputs):
            check_case(row, expected)
    require(_equal(legacy["cases"], native["cases"]), "C# and Rust VP notation, counters or timing differ")
    return dict(notation_timing_interop_verified=True, cases=24,
                exact_notation_utf8_verified=True, exact_pause_weight_binary64_verified=True,
                estimated_delay_rules_verified=True, page_tempo_branch_verified=True,
                default_delays_explicit=True, timing_is_estimated=True,
                live_network_verified=False, browser_session_verified=False,
                physical_audio_verified=False, physical_input_verified=False,
                native_keyboard_playback_compared=False)


def collect(legacy_path, native_path, source_root, source_path, probe, output):
    left, right = legacy_path.read_bytes(), native_path.read_bytes()
    require(len(left) <= 128 * 1024 and len(right) <= 128 * 1024, "VP oracle receipt too large")
    legacy, native = _strict_json(left), _strict_json(right)
    result = verify(legacy, native, corpus(source_path.read_bytes()))
    source = source_root / "Tower Unite Instrument Autoplayer/Core/VirtualPianoImporter.cs"
    require(sha256(source.read_bytes()).hexdigest() == IMPORTER, "pinned C# VP importer differs")
    legacy_probe = sha256(probe.read_bytes()).hexdigest()
    require(legacy["probe_sha256"] == legacy_probe, "VP legacy oracle did not identify the compiled probe")
    commit = os.environ.get("GITHUB_SHA", "")
    require(re.fullmatch(r"[0-9a-f]{40}", commit) is not None, "missing exact source commit")
    proof = dict(schema="pianino.catalog-virtual.interop.v1", commit=commit,
                 importer_sha256=IMPORTER, input_sha256=INPUT,
                 legacy_probe_sha256=legacy_probe, native_probe_sha256=native["probe_sha256"],
                 legacy_receipt_sha256=sha256(left).hexdigest(), native_receipt_sha256=sha256(right).hexdigest(),
                 **result)
    with output.open("x", encoding="utf-8") as file:
        file.write(json.dumps(proof, ensure_ascii=False, indent=2) + "\n")
    print("CATALOG_VIRTUAL_INTEROP_PASS 24 cases; exact UTF-8 notation, counters, binary64 pause weights and estimated delays")


def fixture_pair():
    # Structural validator fixtures only; these rows are never emitted as
    # executed C# or Rust evidence. Real workflow output comes from both probes.
    rows = []
    for source in corpus():
        row = dict(source, notation_hex="61", chords=0, fast_groups=0, pauses=0, skipped=0,
                   normal_events=1, fast_events=0, pause_weight_bits="0000000000000000",
                   speed_suggestion_applied=False, normal_ms=200, fast_ms=100, bpm=0,
                   short_ms=150, long_ms=350, extended_ms=600, delay_source_hex="")
        row.update(ANCHORS.get(row["id"], {}))
        rows.append(row)
    common = dict(source_sha256=IMPORTER, input_sha256=INPUT, probe_sha256="a" * 64,
                  cases=rows, source_unchanged=True, default_normal_ms=200, default_fast_ms=100,
                  live_network=False, physical_audio=False, physical_input=False)
    return (dict(copy.deepcopy(common), schema="pianino.catalog-virtual.legacy.v1"),
            dict(copy.deepcopy(common), schema="pianino.catalog-virtual.native.v1"))


def self_test():
    legacy, native = fixture_pair()
    assert verify(legacy, native)["native_keyboard_playback_compared"] is False
    failures = 0
    for change in (
        lambda p: p.update(source_sha256="0" * 64),
        lambda p: p.update(input_sha256="0" * 64),
        lambda p: p.update(probe_sha256="bad"),
        lambda p: p.update(default_normal_ms=True),
        lambda p: p.update(source_unchanged=False),
        lambda p: p.update(live_network=True),
        lambda p: p.update(physical_audio=True),
        lambda p: p.update(physical_input=True),
        lambda p: p.update(extra=1),
        lambda p: p["cases"].pop(),
        lambda p: p["cases"].reverse(),
        lambda p: p["cases"][0].update(normal_ms=1264),
        lambda p: p["cases"][0].update(chords=True),
        lambda p: p["cases"][1].update(notation_hex="61"),
        lambda p: p["cases"][2].update(normal_ms=201),
        lambda p: p["cases"][2].update(pause_weight_bits="0000000000000001"),
        lambda p: p["cases"][2].update(raw_hex="62"),
        lambda p: p["cases"][2].update(duration_ms=False),
        lambda p: p["cases"][2].update(speed_suggestion_applied=0),
    ):
        for target in (0, 1):
            pair = copy.deepcopy([legacy, native]); change(pair[target])
            try:
                verify(*pair)
            except ValueError:
                failures += 1
            else:
                raise AssertionError("changed VP oracle was accepted")
    print(f"CATALOG_VIRTUAL_ORACLE_SELF_TEST_PASS 24 cases; {failures} altered receipts refused; validator fixtures only")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    for name in ("legacy", "native", "source-root", "source", "probe", "output"):
        parser.add_argument("--" + name, type=Path)
    args = parser.parse_args()
    if args.self_test:
        self_test()
    else:
        if any(value is None for value in (args.legacy, args.native, args.source_root,
                                           args.source, args.probe, args.output)):
            parser.error("all source, receipt, probe and output paths are required")
        collect(args.legacy, args.native, args.source_root, args.source, args.probe, args.output)
