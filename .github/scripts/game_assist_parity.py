"""Execute original .NET and Rust keyboard gates on identical technical notes.

The oracle contains the unchanged original fixed gate and original note DTOs.
The harness has no UI, audio output, global keyboard hook or SendInput path.
Linux runs the Rust fixtures and strict reader; only Windows claims parity.
"""
import argparse
from dataclasses import dataclass
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import traceback

ROOT = Path(__file__).resolve().parents[2]
CORE = ROOT / "Release3187/Overlay/files/Tower Unite Instrument Autoplayer/Core"
PINS = {
    "GameAssistKeyboardPlan3187.cs": "f2645434c52408ca1eabe72c999cb4bbafab17cea6f9ed8d5cd32db91f6be5ba",
    "Performance3187.cs": "ade698308c01a6e7331b027f397dbcd7e6aec2310d5d6ceafaf87ab0d3b76005",
}
SCRIPTS = Path(__file__).resolve().parent
MAX_US = 4 * 3600 * 1_000_000


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def note(identity, pitch, scan, shift, start, end, owner):
    return (identity, pitch, scan, shift, scan, start, end, owner)


@dataclass(frozen=True)
class Case:
    name: str
    offset: str
    notes: tuple
    ready: bool | None


def scenarios():
    h = note(1, 60, 30, 0, 1_000_000, 1_100_000, "H")
    a = note(2, 62, 48, 0, 1_000_000, 1_150_000, "P")
    b = note(3, 63, 46, 1, 2_000_000, 2_100_000, "P")
    c = note(4, 65, 32, 1, 2_040_000, 2_200_000, "P")
    legal = (h, a, b, c)
    cases = [Case("legal", "0", legal, True),
             Case("reversed", "0", legal[::-1], True),
             Case("human_key_reserve", "0", (h, note(2, 60, 30, 0, 1_250_000, 1_350_000, "P")), False),
             Case("human_natural_auto_shift", "0", (h, note(2, 63, 46, 1, 1_000_000, 1_080_000, "P")), False),
             Case("same_shift_cross_owner", "0", (note(1, 61, 30, 1, 1_000_000, 1_100_000, "H"),
                  note(2, 63, 46, 1, 1_000_000, 1_080_000, "P")), False),
             Case("mixed_auto_shift", "0", (h, a, note(3, 63, 46, 1, 1_050_000, 1_150_000, "P")), False),
             Case("repeat_inside_guard", "0", (h, a, note(3, 62, 48, 0, 1_155_000, 1_255_000, "P")), False),
             Case("negative_shift_lead", "0", (note(2, 63, 46, 1, 0, 100_000, "P"),
                  note(3, 65, 32, 1, 40_000, 200_000, "P"), h), True),
             Case("simultaneous_vk_tie", "0", (h, note(2, 36, 2, 0, 2_000_000, 2_100_000, "P"),
                  note(3, 52, 11, 0, 2_000_000, 2_100_000, "P")), True),
             Case("only_human", "0", (h,), False),
             Case("only_program", "0", (a,), False),
             Case("four_hour_end", "0", (h, note(2, 62, 48, 0, MAX_US - 15_000, MAX_US, "P")), True)]
    for hold, ready in ((14_999, False), (15_000, True)):
        cases.append(Case(f"hold_{hold}", "0", (h,
            note(2, 62, 48, 0, 2_000_000, 2_000_000 + hold, "P")), ready))
    for offset, start, ready, label in (
        ("250", 1_512_000, True, "positive_touch"),
        ("250", 1_511_999, False, "positive_inside"),
        ("17.75", 1_279_750, True, "fractional_touch"),
        ("17.75", 1_279_749, False, "fractional_inside"),
        ("17.7505", 1_279_751, True, "submicro_outside"),
        ("17.7505", 1_279_750, False, "submicro_inside"),
    ):
        cases.append(Case(label, offset, (h, note(2, 60, 30, 0, start, start + 100_000, "P")), ready))
    for end, ready in ((588_000, True), (588_001, False)):
        cases.append(Case(f"negative_{end}", "-250", (
            note(2, 60, 30, 0, 500_000, end, "P"), h), ready))
    for start, ready in ((1_124_000, True), (1_123_999, False)):
        cases.append(Case(f"repeat_{start}", "0", (
            note(2, 62, 48, 0, 1_000_000, 1_100_000, "P"),
            note(3, 62, 48, 0, start, start + 100_000, "P"),
            note(1, 60, 30, 0, 3_000_000, 3_100_000, "H")), ready))
    for offset in ("250.0001", "-250.0001", "NaN", "Infinity", "-Infinity"):
        cases.append(Case("offset_" + str(len(cases)), offset, legal, None))
    require(len({case.name for case in cases}) == len(cases), "duplicate fixture name")
    return tuple(cases)


def fixture_text(cases):
    rows = []
    for case in cases:
        rows.append(f"INPUT {case.name} {case.offset} {len(case.notes)}")
        rows.extend(" ".join(map(str, note)) for note in case.notes)
    return "\n".join(rows) + "\n"


def virtual_key(scan):
    for first, labels in ((2, "1234567890"), (16, "QWERTYUIOP"), (30, "ASDFGHJKL"), (44, "ZXCVBNM")):
        if first <= scan < first + len(labels):
            return ord(labels[scan - first])
    raise ValueError("non-piano scan in fixture")


def read_output(text, cases):
    expected = {case.name: case for case in cases}
    records = {}
    for line in text.splitlines():
        fields = line.split()
        require(len(fields) >= 2 and fields[1] in expected, "unknown output case")
        kind, name = fields[:2]
        if kind in ("CASE", "INVALID"):
            require(name not in records, "duplicate output case")
            if kind == "INVALID":
                require(fields == [kind, name, "invalid-offset"], "invalid rejection shape")
                records[name] = dict(invalid="invalid-offset")
            else:
                require(len(fields) == 11, "wrong report shape")
                values = tuple(int(x) for x in fields[2:])
                require(all(0 <= n <= 4 * len(expected[name].notes) for n in values), "unbounded report")
                records[name] = dict(report=values, edges=[])
        elif kind == "EDGE":
            require(len(fields) == 7 and name in records and "edges" in records[name], "orphan edge")
            edge = tuple(int(x) for x in fields[2:])
            require(-8_000 <= edge[0] <= MAX_US + 8_000 and edge[2] in (0, 1)
                    and edge[3] in (0, 1), "invalid edge domain")
            records[name]["edges"].append(edge)
        else:
            raise ValueError("unknown output record")
    require(records.keys() == expected.keys(), "missing output case")
    for name, record in records.items():
        case = expected[name]
        if case.ready is None:
            require(record == dict(invalid="invalid-offset"), "invalid calibration accepted")
            continue
        require("report" in record, "valid calibration unexpectedly rejected")
        ready, human, program, unsupported, short, keys, shifts, large, count = record["report"]
        require(ready == int(case.ready) and large == 0 and unsupported == 0, "wrong fixture admission")
        require(human == sum(n[7] == "H" for n in case.notes)
                and program == sum(n[7] == "P" for n in case.notes), "ownership changed")
        edges = record["edges"]
        require(len(edges) == count, "edge count mismatch")
        if not ready:
            require(not edges and (short + keys + shifts > 0 or human == 0 or program == 0),
                    "rejection exposed output or lacked a cause")
            continue
        require(human > 0 and program > 0 and short + keys + shifts == 0, "unsafe success report")
        order = lambda e: (e[0], (1 if e[3] else 0) if not e[2] else (2 if e[3] else 3), e[1], e[4])
        require(edges == sorted(edges, key=order), "legacy edge tie order changed")
        automatic = {n[0]: n for n in case.notes if n[7] == "P"}
        # Validate the exact union of the fixture's Shift reservations, not
        # just a modifier being held at each attack. A one-us shorter lead or
        # longer tail must fail even on Linux without the .NET comparison.
        merged = []
        for start, end in sorted((n[5] - 8_000, n[6] + 8_000) for n in automatic.values() if n[3]):
            if merged and start <= merged[-1][1]:
                merged[-1] = (merged[-1][0], max(merged[-1][1], end))
            else:
                merged.append((start, end))
        modifiers = [edge for edge in edges if edge[3]]
        expected_modifiers = [edge for start, end in merged
                              for edge in ((start, 0xa0, 1, 1, 0), (end, 0xa0, 0, 1, 0))]
        require(modifiers == expected_modifiers, "program Shift lead/tail differs from the exact merged intervals")
        seen, held, shifted = set(), set(), False
        for time, key, down, modifier, identity in edges:
            if modifier:
                require(key == 0xa0 and identity == 0 and bool(down) != shifted, "unpaired program Shift")
                require(down or not held, "Shift released before program notes")
                shifted = bool(down)
                continue
            require(identity in automatic and (identity, down) not in seen, "foreign or duplicate note edge")
            n = automatic[identity]
            require(time == n[5 if down else 6] and key == virtual_key(n[2]), "source note time/key changed")
            if down:
                require(key not in held and shifted == bool(n[3]), "program attack has wrong Shift/key ownership")
                held.add(key)
            else:
                require(key in held, "unowned release")
                held.remove(key)
            seen.add((identity, down))
        require(not held and not shifted and seen == {(n, down) for n in automatic for down in (0, 1)},
                "missing automatic release")
    return records


def reader_negative_checks(text, cases):
    lines = text.splitlines()
    edge = next(i for i, line in enumerate(lines) if line.startswith("EDGE legal ") and line.split()[5] == "0")
    report = next(i for i, line in enumerate(lines) if line.startswith("CASE legal "))
    bad_case = next(i for i, line in enumerate(lines) if line.startswith("CASE human_key_reserve "))
    variants = []
    changed = lines.copy()
    fields = changed[edge].split(); fields[2] = str(int(fields[2]) + 1); changed[edge] = " ".join(fields)
    variants.append(changed)
    variants.append(lines[:edge] + lines[edge + 1:])
    changed = lines.copy(); fields = changed[report].split(); fields[-1] = "1"; changed[report] = " ".join(fields)
    variants.append(changed)
    variants.append(lines + [lines[report]])
    variants.append(lines + ["SURPRISE legal"])
    changed = lines.copy(); fields = changed[bad_case].split(); fields[2] = "1"; changed[bad_case] = " ".join(fields)
    variants.append(changed)
    variants.append([line for line in lines if not line.split()[1] == "only_human"])
    changed = lines.copy(); fields = changed[edge].split(); fields[-1] = "1"; changed[edge] = " ".join(fields)
    variants.append(changed)
    for down, delta in (("1", 1), ("0", -1)):
        shift = next(i for i, line in enumerate(lines) if line.startswith("EDGE negative_shift_lead ")
                     and line.split()[4:6] == [down, "1"])
        changed = lines.copy(); fields = changed[shift].split(); fields[2] = str(int(fields[2]) + delta)
        changed[shift] = " ".join(fields)
        variants.append(changed)
    for changed in variants:
        try:
            read_output("\n".join(changed), cases)
        except (ValueError, KeyError):
            continue
        raise ValueError("independent reader accepted a corrupt receipt")
    return len(variants)


def section(text, begin, end):
    require(text.count(begin) == 1 and text.count(end) == 1, "legacy source boundary changed")
    return text[text.index(begin):text.index(end)]


def original_sources(output):
    for name, expected in PINS.items():
        require(digest(CORE / name) == expected, "legacy source pin changed: " + name)
    gate = (CORE / "GameAssistKeyboardPlan3187.cs").read_text(encoding="utf-8-sig")
    boundary = "    // Validate all possible assignments before arming an adaptive session."
    require(gate.count(boundary) == 1, "legacy fixed gate boundary changed")
    # Only isolate the unchanged fixed gate; the adaptive wrapper is outside
    # this oracle's claim and is tested by the Rust all-five-variant controls.
    fixed = gate[:gate.index(boundary)]
    (output / "OriginalGate.cs").write_text(fixed + "}\n", encoding="utf-8-sig")
    source = (CORE / "Performance3187.cs").read_text(encoding="utf-8-sig")
    dto = "\n".join((
        "using System; namespace Tower_Unite_Instrument_Autoplayer.Core {",
        section(source, "internal enum NoteOwner3187", "internal enum HitGrade3187"),
        section(source, "internal sealed class PerformanceNote3187", "    // Practice uses"),
        section(source, "internal sealed class PerformanceAssignment3187", "internal static class PerformancePlanner3187"),
        "}",
    ))
    (output / "OriginalNotes.cs").write_text(dto, encoding="utf-8-sig")
    return sha256(fixed.encode()).hexdigest()


def run_logged(command, path, *, cwd=ROOT, timeout=120):
    with path.open("wb") as stream:
        subprocess.run([str(x) for x in command], cwd=cwd, stdout=stream, stderr=subprocess.STDOUT,
                       timeout=timeout, check=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--rust-only", action="store_true")
    parser.add_argument("--allow-dirty", action="store_true")
    parser.add_argument("--cargo", default=os.environ.get("CARGO", "cargo"))
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    evidence = dict(schema="pianino.game-assist.executable-parity.v1", passed=False,
        parity_compared=False, legacy_executed=False, adaptive_legacy_executed=False,
        physical_input=False, physical_sound=False, physical_game=False, user_acceptance=False,
        production_acceptance=False, sends_input=False, source_commit=args.commit)
    try:
        require(re.fullmatch(r"[0-9a-f]{40}", args.commit), "exact source commit required")
        actual = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT).decode().strip()
        require(actual == args.commit, "checked-out source differs from requested commit")
        sources = [Path(__file__).resolve(), SCRIPTS / "GameAssistOracle.cs",
                   ROOT / "rust/crates/assist/examples/game_assist_probe.rs",
                   ROOT / "rust/crates/assist/Cargo.toml", ROOT / "rust/Cargo.lock",
                   *(ROOT / "rust/crates/assist/src").rglob("*.rs"),
                   *(CORE / name for name in PINS)]
        before = {str(path.relative_to(ROOT)): digest(path) for path in sorted(sources)}
        dirty = subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT).decode().strip()
        evidence.update(source_sha256=before, working_tree_modified=bool(dirty), legacy_source_sha256=PINS)
        require(args.allow_dirty or not dirty, "parity requires the exact committed source")
        evidence["unchanged_legacy_fixed_prefix_sha256"] = original_sources(output)
        cases = scenarios()
        fixture = output / "fixtures.txt"
        fixture.write_text(fixture_text(cases), encoding="ascii")
        fixture_hash = digest(fixture)
        evidence.update(fixture_sha256=fixture_hash, cases=len(cases),
                        fixture_scope="original technical attacks and explicit immutable human/program ownership")
        run_logged([args.cargo, "build", "--frozen", "-p", "pianino-assist", "--example", "game_assist_probe"],
                   output / "rust-build.txt", cwd=ROOT / "rust", timeout=300)
        target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
        if not target.is_absolute():
            target = ROOT / "rust" / target
        rust = target / "debug/examples" / ("game_assist_probe.exe" if os.name == "nt" else "game_assist_probe")
        evidence["rust_executable_sha256"] = digest(rust)
        run_logged([rust, fixture], output / "rust.txt", timeout=30)
        rust_text = (output / "rust.txt").read_text(encoding="ascii")
        result = read_output(rust_text, cases)
        evidence["negative_reader_checks"] = reader_negative_checks(rust_text, cases)
        if not args.rust_only:
            require(os.name == "nt", "legacy .NET execution requires Windows; use --rust-only on Linux")
            compiler = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
            require(compiler.is_file(), "original .NET Framework compiler unavailable")
            legacy = output / "GameAssistOracle.exe"
            run_logged([compiler, "/nologo", "/checked+", "/out:" + str(legacy),
                        output / "OriginalGate.cs", output / "OriginalNotes.cs", SCRIPTS / "GameAssistOracle.cs"],
                       output / "legacy-build.txt", timeout=45)
            evidence["legacy_executable_sha256"] = digest(legacy)
            run_logged([legacy, fixture], output / "legacy.txt", timeout=30)
            original = read_output((output / "legacy.txt").read_text(encoding="ascii"), cases)
            evidence["legacy_executed"] = True
            for case in cases:
                require(original[case.name] == result[case.name],
                        "legacy/Rust report or ordered edges differ: " + case.name)
            evidence["parity_compared"] = True
        require(digest(fixture) == fixture_hash, "fixture changed during verification")
        require(before == {str(path.relative_to(ROOT)): digest(path) for path in sorted(sources)},
                "source changed during verification")
        evidence.update(passed=True, records=result, rust_receipt_sha256=digest(output / "rust.txt"))
        if evidence["parity_compared"]:
            evidence["legacy_receipt_sha256"] = digest(output / "legacy.txt")
        print("GAME_ASSIST_" + ("LEGACY_PARITY_PASS" if evidence["parity_compared"] else "RUST_FIXTURES_PASS"),
              f"cases={len(cases)} reader_negatives={evidence['negative_reader_checks']} commit={args.commit}")
    except BaseException:
        evidence["failure"] = traceback.format_exc()
        raise
    finally:
        (output / "evidence.json").write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
