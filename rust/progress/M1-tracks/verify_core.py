"""Run from rust with python3 progress/M1-tracks/verify_core.py FULL.zip."""

import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
FULL = "3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5"


def unpack(archive, work):
    # Same pinned corpus and numeric sample order as check.py/reference.csv.
    digest = hashlib.sha256()
    with archive.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
        if digest.hexdigest() != FULL:
            raise SystemExit("Expected the pinned 3.18.7 unsigned Full ZIP")
        with zipfile.ZipFile(source) as bundle:
            names = sorted(n for n in bundle.namelist() if "/App/playlist/" in n)
            if len(names) != 128:
                raise SystemExit("Expected 128 playlist documents")
            for index, name in enumerate(names, 1):
                (work / str(index)).write_bytes(bundle.read(name))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--debug", action="store_true", help="Use the debug build")
    parser.add_argument("--bookmarks", action="store_true", help="Verify M1.25 and write a CSV to stdout")
    args = parser.parse_args()
    source = HERE.parent / "M1-bookmarks/verify_bookmarks.rs" if args.bookmarks else HERE / "verify_core.rs"
    with tempfile.TemporaryDirectory() as scratch:
        work = Path(scratch)
        unpack(args.archive, work)
        target = work / "target"
        profile = "debug" if args.debug else "release"
        out = target / profile
        probe = work / ("verify_core.exe" if os.name == "nt" else "verify_core")
        subprocess.run([
            "cargo", "build", "--frozen", "-p", "pianino-midi",
            "--manifest-path", HERE.parent.parent / "Cargo.toml",
            "--target-dir", target, *([] if args.debug else ["--release"]),
        ], check=True)
        subprocess.run([
            "rustc", "--edition", "2024", "-D", "warnings", "-C", "overflow-checks=yes",
            "--extern", f"pianino_midi={out / 'libpianino_midi.rlib'}",
            "-L", f"dependency={out / 'deps'}", *([] if args.debug else ["-O"]),
            source, "-o", probe,
        ], check=True)
        subprocess.run([probe, work], check=True)


if __name__ == "__main__":
    main()
