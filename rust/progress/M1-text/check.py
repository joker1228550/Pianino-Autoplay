"""Verify the stored table against Full 3.18.7, nine MIDI files and a large draft."""

import argparse
import csv
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parent.parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent / "M1-tracks"))
from verify_core import unpack


def build(work):
    target = work / "target"
    profile = target / "release"
    probe = work / ("check.exe" if os.name == "nt" else "check")
    subprocess.run([
        "cargo", "build", "--frozen", "--release", "-p", "pianino-midi",
        "--manifest-path", RUST / "Cargo.toml", "--target-dir", target,
    ], check=True)
    subprocess.run([
        "rustc", "--edition", "2024", "-O", "-C", "overflow-checks=yes", "-D", "warnings",
        "--extern", f"pianino_midi={profile / 'libpianino_midi.rlib'}",
        "-L", f"dependency={profile / 'deps'}", HERE / "check.rs", "-o", probe,
    ], check=True)
    return probe


def table(path):
    with path.open(encoding="utf-8", newline="") as file:
        return list(csv.DictReader(file))


def verify(work, full):
    rows = table(work / "results.csv")
    sheets = [r for r in rows if r["kind"] == "sheet"]
    midis = [r for r in rows if r["kind"] == "midi"]
    if len(sheets) != (128 if full else 0) or len(midis) != 9 or len(rows) != len(sheets) + 10:
        raise SystemExit("Unexpected sample count")
    if full:
        catalog = table(HERE.parent / "M1-sheets" / "catalog.csv")
        for row, old in zip(sheets, catalog, strict=True):
            for new, key in (("id", "id"), ("source_sha256", "sha256"),
                             ("melodic", "attacks"), ("midi_events", "events")):
                if row[new] != old[key]:
                    raise SystemExit(f"Sheet {row['id']} differs from catalog.csv in {new}")
    for row in midis:
        original = RUST / "fixtures" / (row["id"] + ".mid")
        if hashlib.sha256(original.read_bytes()).hexdigest() != row["source_sha256"]:
            raise SystemExit(f"Input hash mismatch for {original.name}")
    for label, group in [("sheets", sheets), ("MIDI", midis)]:
        if group:
            print(f"{len(group)} {label}", {
                field: sum(int(row[field]) for row in group)
                for field in ["melodic", "drums", "rounded", "extended", "midi_events"]
            })
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", nargs="?", type=Path, help="Pinned 3.18.7 unsigned Full ZIP")
    parser.add_argument("--fixtures-only", action="store_true", help="Skip the external archive")
    parser.add_argument("--output", type=Path, help="Create a separate CSV instead of comparing")
    args = parser.parse_args()
    if bool(args.archive) == args.fixtures_only:
        parser.error("Specify either the Full ZIP or --fixtures-only")
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        if args.archive:
            unpack(args.archive, work)
        command = [build(work), work, RUST / "fixtures"]
        if args.fixtures_only:
            command.append("--fixtures-only")
        subprocess.run(command, check=True)
        actual = verify(work, bool(args.archive))
        if args.output:
            with args.output.open("xb") as output:
                output.write((work / "results.csv").read_bytes())
            print(f"Wrote {len(actual)} verified rows to {args.output}")
            return
        expected = table(HERE / "corpus.csv")
        if args.fixtures_only:
            expected = [row for row in expected if row["kind"] != "sheet"]
        for row, old in zip(actual, expected, strict=True):
            if row != old:
                fields = [key for key in row.keys() | old.keys() if row.get(key) != old.get(key)]
                raise SystemExit(f"Unexpected result for {row['id']} in {sorted(fields)}")
        print(f"All {len(actual)} rows match corpus.csv")


if __name__ == "__main__":
    main()
