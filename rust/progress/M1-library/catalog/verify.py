"""Use pinned Full tracks with anonymous filenames. Never start a legacy binary."""
import argparse
import csv
from hashlib import sha256
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]
sys.path.insert(0, str(RUST / "baseline/tools"))
from extract_bank import FULL_SHA256


def build(tmp):
    target = tmp / "target"
    subprocess.run(["cargo", "build", "--frozen", "--release", "--target-dir", target,
                    "-p", "pianino-midi", "-p", "pianino-preview"], cwd=RUST, check=True)
    src = RUST / "crates/neon/src"
    for name in ("collection.rs", "library.rs", "notes.rs", "shortcuts.rs", "queue.rs"):
        shutil.copyfile(src / name, tmp / name)
    shutil.copytree(src / "notes", tmp / "notes")
    # Match the desktop re-export on Linux, just as in M1.38.
    with (tmp / "notes/writing.rs").open("a", encoding="utf8") as f:
        f.write("\n#[cfg(not(windows))]\npub use composition::Input;\n")
    for name in ("catalog.rs", "sets.rs"):
        shutil.copyfile(HERE / name, tmp / name)
    binary = tmp / ("catalog.exe" if os.name == "nt" else "catalog")
    lib = target / "release"
    cmd = ["rustc", "--edition=2024", "-O", "-C", "overflow-checks=yes",
           "catalog.rs", "-L", f"dependency={lib / 'deps'}", "-o", binary]
    for name in ("pianino_midi", "pianino_preview"):
        cmd += ["--extern", f"{name}={lib / ('lib' + name + '.rlib')}"]
    subprocess.run(cmd, cwd=tmp, check=True)
    return binary


def verify(archive, tmp):
    if sha256(archive.read_bytes()).hexdigest() != FULL_SHA256:
        raise ValueError("Expected the original unsigned 3.18.7 Full ZIP")
    with (RUST / "progress/M1-version-corpus/results.csv").open(encoding="utf8") as f:
        rows = [r for r in csv.DictReader(f) if r["kind"] == "score"]
    if len(rows) != 128 or len({r["source_sha256"] for r in rows}) != 128:
        raise ValueError("Expected 128 distinct reference digests")
    raw = tmp / "raw"
    raw.mkdir()
    with zipfile.ZipFile(archive) as full:
        names = sorted(n for n in full.namelist() if "/App/playlist/" in n)
        for i, (name, row) in enumerate(zip(names, rows, strict=True), 1):
            data = full.read(name)
            if row["id"] != f"{i:03}" or sha256(data).hexdigest() != row["source_sha256"]:
                raise ValueError(f"Unexpected source at {i}")
            row["label"] = row["title"] = f"Этюд {row['version']} №{i:03}"
            (raw / (row["title"] + ".txt")).write_bytes(data)

    # Calculate the expected set without using Library, View or allocated IDs.
    stars = [r for r in rows if int(r["source_sha256"][:2], 16) % 2]
    selected = [r for r in reversed(stars) if r["version"] == "3.2"]
    for row in selected[:2]:
        row["title"] = "Общее имя 🎹"
    expected = sorted(selected, key=lambda r: r["title"].lower())
    report = subprocess.check_output([build(tmp)], cwd=tmp, text=True).splitlines()
    ordered = sorted(rows, key=lambda r: r["label"], reverse=True)
    if report[:128] != [f"{r['source_sha256']} {int(r in stars)}" for r in ordered]:
        raise ValueError("Wrong source digest, insertion order or favorite flag")
    actual = report[128:]
    if actual != [r["source_sha256"] for r in expected]:
        raise ValueError("Wrong digest, selection or title order")
    moved = tmp / "Перенос"
    if raw.exists() or len(list(moved.iterdir())) != 128:
        raise ValueError("Unexpected source count after move")
    with zipfile.ZipFile(archive) as full:
        for row, name in zip(rows, names, strict=True):
            if (moved / (row["label"] + ".txt")).read_bytes() != full.read(name):
                raise ValueError(f"Changed source at {row['id']}")
    print(f"128 unique, 128 copies skipped, {len(stars)} favorites, {len(actual)} removed "
          "and restored, 128 reconnected")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("archive", type=Path)
    with tempfile.TemporaryDirectory() as work:
        verify(cli.parse_args().archive, Path(work).resolve())
