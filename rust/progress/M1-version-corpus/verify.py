"""Replay M1.38 on a pinned local Full ZIP. No network, no legacy execution."""
import argparse
import csv
from hashlib import sha256
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parent.parent
REFERENCE = HERE.parent / "M1-sheets/catalog.csv"


def build(work):
    target = work / "target"
    subprocess.run(["cargo", "build", "--frozen", "--release", "--target-dir", target,
                    "-p", "pianino-midi", "-p", "pianino-preview"], cwd=RUST, check=True)
    lib = target / "release"
    src = RUST / "crates/neon/src"
    for name in ("notes.rs", "shortcuts.rs", "recovery.rs"):
        shutil.copyfile(src / name, work / name)
    shutil.copytree(src / "notes", work / "notes")
    # The desktop re-export of Input has cfg(windows). Give this portable
    # probe the same enum name in a temporary module. No method body changes.
    with (work / "notes/writing.rs").open("a", encoding="utf8") as f:
        f.write("\n#[cfg(not(windows))]\npub use composition::Input;\n")
    shutil.copyfile(HERE / "corpus.rs", work / "corpus.rs")
    binary = work / ("corpus.exe" if os.name == "nt" else "corpus")
    cmd = ["rustc", "--edition=2024", "-O", "-C", "overflow-checks=yes",
           "corpus.rs", "-L", f"dependency={lib / 'deps'}", "-o", binary]
    for name in ("pianino_midi", "pianino_preview"):
        cmd += ["--extern", f"{name}={lib / ('lib' + name + '.rlib')}"]
    subprocess.run(cmd, cwd=work, check=True)
    return binary


def run(archive, work):
    # This existing verifier checks the archive and embedded resource hashes.
    subprocess.run([sys.executable, "-B", RUST / "baseline/tools/extract_bank.py",
                    archive, work / "bank.bin"], check=True)
    with REFERENCE.open(encoding="utf8") as f:
        catalog = list(csv.DictReader(f))
    raw = work / "raw"
    raw.mkdir()
    with zipfile.ZipFile(archive) as full:
        names = sorted(n for n in full.namelist() if "/App/playlist/" in n)
        if len(names) != 128 or len(catalog) != 128:
            raise ValueError("Expected the full 128-document corpus")
        for i, (name, ref) in enumerate(zip(names, catalog, strict=True), 1):
            data = full.read(name)
            if ref["id"] != f"{i:03}" or sha256(data).hexdigest() != ref["sha256"]:
                raise ValueError(f"Unexpected document at {i}")
            (raw / f"{i:03}.txt").write_bytes(data)
    probe = build(work)

    def stage(command):
        result = subprocess.check_output([probe, command], cwd=work, text=True, encoding="utf8")
        print(command, len(result.splitlines()) - 1, flush=True)
        return result

    csv_data = stage("save")
    shutil.rmtree(raw)
    moved = work / "Перенесённая история"
    (work / "history").rename(moved)
    if stage("restore") != csv_data:
        raise ValueError("Restored version differs from the live book")
    shutil.rmtree(moved)
    if stage("reopen") != csv_data:
        raise ValueError("Reopened project differs from the live book")
    copies = work / "copies"
    rows = list(csv.DictReader(io.StringIO(csv_data)))
    if len(rows) != 256 or len(list(copies.iterdir())) != 512:
        raise ValueError("Expected 256 recovered projects and 256 exported originals")
    with zipfile.ZipFile(archive) as full:
        for pos, row in enumerate(rows):
            ref = catalog[pos // 2]
            expected = (ref["id"], ["score", "draft"][pos % 2], ref["sha256"],
                        ref["version"], ref["attacks"], ref["events"])
            actual = tuple(row[k] for k in ("id", "kind", "source_sha256", "version",
                                            "attacks", "events"))
            if actual != expected:
                raise ValueError(f"Catalog mismatch at {pos}")
            base = copies / f"{row['id']}-{row['kind']}"
            if base.with_suffix(".original.txt").read_bytes() != full.read(names[pos // 2]):
                raise ValueError(f"Export differs at {pos}")
            b = base.with_suffix(".pianino").read_bytes()
            if len(b) != int(row["project_bytes"]) or sha256(b).hexdigest() != row["project_sha256"]:
                raise ValueError(f"Project differs at {pos}")
    return csv_data


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("archive", type=Path)
    cli.add_argument("--output", type=Path, help="Write a new CSV instead of comparing")
    args = cli.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        result = run(args.archive.resolve(), Path(tmp).resolve())
    if args.output:
        with args.output.open("x", encoding="utf8", newline="") as f:
            f.write(result)
    elif result != (HERE / "results.csv").read_text(encoding="utf8"):
        raise ValueError("Results differ from the committed CSV")
    print("128 source files, 256 snapshots, 256 exact exports")


if __name__ == "__main__":
    main()
