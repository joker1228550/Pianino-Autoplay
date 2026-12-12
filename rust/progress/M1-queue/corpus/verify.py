"""Rebuild the queue probe and compare its report using only the pinned Full ZIP."""
import argparse
import csv
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]
sys.path.insert(0, str(RUST / "baseline/tools"))
from extract_bank import FULL_SHA256, read_bank


def build(tmp):
    target = tmp / "target"
    subprocess.run(["cargo", "build", "--release", "--frozen", "--lib", "--target-dir",
                    target, "-p", "pianino-midi", "-p", "pianino-preview"], cwd=RUST, check=True)
    lib = target / "release"
    probe = tmp / ("queue-all.exe" if os.name == "nt" else "queue-all")
    cmd = ["rustc", "--edition=2024", "-O", "-C", "overflow-checks=yes", HERE / "queue-all.rs",
           "-L", f"dependency={lib / 'deps'}", "-o", probe]
    for name in ("pianino_midi", "pianino_preview"):
        cmd += ["--extern", f"{name}={lib / ('lib' + name + '.rlib')}"]
    subprocess.run(cmd, cwd=tmp, check=True)
    return probe


def run(archive, tmp):
    # read_bank checks Full, EXE, provenance, embedded gzip and decoded bank SHA-256.
    bank = read_bank(archive)
    (tmp / "bank.bin").write_bytes(bank)
    with (RUST / "progress/M1-version-corpus/results.csv").open(encoding="utf8") as f:
        rows = [r for r in csv.DictReader(f) if r["kind"] == "score"]
    if len(rows) != 128 or len({r["source_sha256"] for r in rows}) != 128:
        raise ValueError("Expected 128 distinct source digests from M1.38")
    hashes = sha256()
    with zipfile.ZipFile(archive) as full:
        names = sorted(n for n in full.namelist() if "/App/playlist/" in n)
        for i, (name, row) in enumerate(zip(names, rows, strict=True), 1):
            data = full.read(name)
            digest = sha256(data)
            if (row["id"] != f"{i:03}" or row["source_sha256"] != digest.hexdigest()
                    or len(data) != int(row["source_bytes"])):
                raise ValueError(f"Source mismatch at {i}")
            hashes.update(digest.digest())
            (tmp / f"{i:03}").write_bytes(data)
    attacks = "".join(r["attacks"] + "\n" for r in rows)
    (tmp / "counts").write_text(attacks, encoding="ascii")
    result = subprocess.check_output([build(tmp)], cwd=tmp, text=True, encoding="utf8")
    return (f"full_sha256={FULL_SHA256}\nbank_sha256={sha256(bank).hexdigest()}\n"
            f"source_digests_sha256={hashes.hexdigest()}\n{result}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("archive", type=Path)
    cli.add_argument("--output", type=Path, help="Write a new report instead of comparing")
    args = cli.parse_args()
    with tempfile.TemporaryDirectory() as work:
        report = run(args.archive, Path(work).resolve())
    if args.output:
        with args.output.open("x", encoding="utf8", newline="") as f:
            f.write(report)
    elif report != (HERE / "results.log").read_text(encoding="utf8"):
        raise ValueError("Report differs from results.log")
    print(report, end="")
