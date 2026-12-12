"""Reproduce the 3.17.9 comparison, the Full corpus check or both."""

import argparse
import csv
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent / "M1-tracks"))
from verify_core import unpack


def build(work):
    target = work / "target"
    release = target / "release"
    exe = work / ("check.exe" if os.name == "nt" else "check")
    cargo = ["cargo", "build", "--locked", "--frozen", "--release",
             "--manifest-path", HERE.parent.parent / "Cargo.toml", "--target-dir", target]
    rustc = ["rustc", "--edition", "2024", "--test", "-C", "overflow-checks=yes",
             "-D", "warnings", "-O", "-L", f"dependency={release / 'deps'}"]
    for name in ("midi", "assist", "preview"):
        cargo.extend(["-p", f"pianino-{name}"])
        lib = f"pianino_{name}"
        rustc.extend(["--extern", f"{lib}={release / ('lib' + lib + '.rlib')}"])
    subprocess.run(cargo, check=True)
    subprocess.run([*rustc, HERE / "check.rs", "-o", exe], check=True)
    return exe


def records(path):
    with path.open("r", encoding="utf-8-sig", newline="") as stream:
        return list(csv.reader(stream))


def check_csv(path):
    # Normalize only the CSV framing (PowerShell on Windows uses CRLF).
    actual, expected = records(path), records(HERE / path.name)
    if len(actual) != len(expected):
        raise SystemExit(f"{path.name}: {len(actual)} lines, expected {len(expected)}")
    for number, (new, saved) in enumerate(zip(actual, expected), 1):
        if saved != new:
            raise SystemExit(f"{path.name} line {number}: {new} differs from {saved}")


def compare_corpus(path):
    def read(file):
        with file.open("r", encoding="utf-8-sig", newline="") as stream:
            return {(row["sample"], row["arrangement"], row["mapping"]): row
                    for row in csv.DictReader(stream)}

    old = read(HERE.parent / "M1-clock/clock.csv")
    new = read(path)
    if old.keys() != new.keys() or len(new) != 588:
        raise SystemExit("Unexpected combination of documents, arrangements or mappings")
    changes = []
    same_speed = 0
    for key, row in new.items():
        for field in ("attacks", "original_tempo_fits", "tempo_percent"):
            if old[key][field] != row[field]:
                raise SystemExit(f"{key}: {field} changed")
        same_speed += int(row["original_tempo_fits"] == "true")
        changes.append((key[0], int(row["automatic"]) - int(old[key]["automatic"])))
    previous = sum(int(r["automatic"]) for r in old.values())
    print(f"Original tempo {same_speed}, slower {len(new) - same_speed}")
    print(f"Repeats {previous} -> {previous + sum(delta for _, delta in changes)}")
    print(f"Changed documents {len(set(i for i, delta in changes if delta))}, "
          f"increased {sum(delta > 0 for _, delta in changes)}, "
          f"decreased {sum(delta < 0 for _, delta in changes)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", type=Path, help="Pinned 3.18.7 Runtime directory")
    parser.add_argument("--pwsh", default="pwsh", help="PowerShell 7 executable")
    parser.add_argument("--archive", type=Path, help="Pinned unsigned Full ZIP")
    parser.add_argument("--output", type=Path, help="New directory for the verified CSV files")
    args = parser.parse_args()
    if not (args.runtime or args.archive):
        parser.error("Specify --runtime, --archive or both")
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        files = []
        checks = []
        if args.runtime:
            subprocess.run([
                args.pwsh, "-NoProfile", "-NonInteractive", "-File", HERE / "reference.ps1",
                "-Runtime", args.runtime.resolve(), "-Work", work,
            ], check=True)
            check_csv(work / "reference.csv")
            files.extend(["reference.csv", "comparison.csv"])
            checks.append("legacy_reference")
        if args.archive:
            unpack(args.archive, work)
            files.append("clock.csv")
            checks.append("full_midi_layers")
        exe = build(work)
        for test in checks:
            subprocess.run([exe, "--exact", test, "--nocapture"], check=True,
                           env=dict(os.environ, PIANINO_CHECK_DIR=str(work)))
        for name in files:
            check_csv(work / name)
        if args.archive:
            compare_corpus(work / "clock.csv")
        if args.output:
            args.output.mkdir()
            for name in files:
                shutil.copyfile(work / name, args.output / name)


if __name__ == "__main__":
    main()
