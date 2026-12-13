"""Verify library transfers using the original 3.18.7 unsigned Full ZIP."""
import argparse
import csv
from hashlib import sha256
import io
import json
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
    for name in ("bundle", "collection", "library", "notes", "shortcuts"):
        shutil.copyfile(src / (name + ".rs"), tmp / (name + ".rs"))
        if (src / name).is_dir():
            shutil.copytree(src / name, tmp / name)
    with (tmp / "notes/writing.rs").open("a", encoding="utf8") as f:
        f.write("\n#[cfg(not(windows))]\npub use composition::Input;\n")
    for name in ("transfer.rs", "repair.rs"):
        shutil.copyfile(HERE / name, tmp / name)
    binary = tmp / ("transfer.exe" if os.name == "nt" else "transfer")
    lib = target / "release"
    cmd = ["rustc", "--edition=2024", "-O", "-C", "overflow-checks=yes",
           "transfer.rs", "-L", f"dependency={lib / 'deps'}", "-o", binary]
    for name in ("pianino_midi", "pianino_preview"):
        cmd += ["--extern", f"{name}={lib / ('lib' + name + '.rlib')}"]
    subprocess.run(cmd, cwd=tmp, check=True)
    return binary


def sources(archive, tmp):
    if sha256(archive.read_bytes()).hexdigest() != FULL_SHA256:
        raise ValueError("Expected the original unsigned 3.18.7 Full ZIP")
    with (RUST / "progress/M1-version-corpus/results.csv").open(encoding="utf8") as f:
        rows = [r for r in csv.DictReader(f) if r["kind"] == "score"]
    assert len(rows) == len({r["source_sha256"] for r in rows}) == 128
    raw = tmp / "raw"
    raw.mkdir()
    with zipfile.ZipFile(archive) as full:
        names = sorted(n for n in full.namelist() if "/App/playlist/" in n)
        for i, (name, r) in enumerate(zip(names, rows, strict=True), 1):
            data = full.read(name)
            assert r["id"] == f"{i:03}" and int(r["source_bytes"]) == len(data)
            assert sha256(data).hexdigest() == r["source_sha256"]
            r["title"] = f"Этюд №{i:03} {r['version']}"
            (raw / (r["title"] + ".txt")).write_bytes(data)
    return {r["id"]: r for r in rows}


def inspect(path, rows, sample, stream=False):
    selected = [rows[key] for key in sample["source_ids"]]
    groups = {"Репетиция": [], "Сцена": []}
    if len(selected) == 128:
        groups["Пауза"] = []
    size = notes = 0
    expected = {"library.json"}
    with zipfile.ZipFile(path) as z:
        manifest = json.loads(z.read("library.json").decode("utf-8"))
        assert manifest["Version"] == 1
        for row, track in zip(selected, manifest["Songs"], strict=True):
            e = track["Entry"]
            digest = row["source_sha256"]
            assert e["Id"] == digest[:32] and e["Title"] == row["title"]
            assert e["FileName"] == e["Id"] + ".autoplay"
            assert e["ContentHash"] == track["FileHash"] == digest
            assert e["Notes"] == int(row["attacks"])
            assert e["Tags"] == ["Концерт", "Полночь"]
            assert e["CheckedInStudio"] == (int(row["id"]) % 3 == 1)
            assert not e["VerifiedInGame"]
            assert e["IsFavourite"] == bool(int(digest[:2], 16) % 2)
            key = "songs/" + e["FileName"]
            expected.add(key)
            data = z.read(key)
            assert sha256(data).hexdigest() == digest
            groups["Репетиция"].append(e["Id"])
            if e["IsFavourite"]:
                groups["Сцена"].append(e["Id"])
            size += len(data)
            notes += e["Notes"]
        assert len(manifest["Collections"]) == len(groups)
        assert {g["Name"]: g["EntryIds"] for g in manifest["Collections"]} == groups
        assert len(expected) == len(z.namelist()) and set(z.namelist()) == expected
        assert size == sample["source_bytes"] and notes == sample["notes"]
        method = zipfile.ZIP_DEFLATED if stream else zipfile.ZIP_STORED
        assert all(i.compress_type == method and bool(i.flag_bits & 8) == stream
                   for i in z.infolist())
    return f"{path.name} tracks={len(selected)} source_bytes={size} notes={notes} sets={len(groups)}"


class NoSeek(io.BytesIO):
    def seek(self, *args):
        raise io.UnsupportedOperation("force data descriptors")


def stream_copy(tmp):
    original = tmp / "all.pianino.zip"
    stream = NoSeek()
    with zipfile.ZipFile(original) as src, zipfile.ZipFile(stream, "w") as dst:
        for name in src.namelist():
            dst.writestr(zipfile.ZipInfo(name), src.read(name), compress_type=zipfile.ZIP_DEFLATED)
    (tmp / "stream.zip").write_bytes(stream.getvalue())
    # The last STORE byte directly precedes the central directory.
    data = bytearray(original.read_bytes())
    data[int.from_bytes(data[-6:-2], "little") - 1] ^= 128
    (tmp / "damaged.zip").write_bytes(data)


def verify(archive, tmp):
    rows = sources(archive, tmp)
    samples = json.loads((RUST / "progress/M1-sets/transfer.json").read_bytes())
    assert samples["no_results"] == {"source_ids": [], "source_bytes": 0, "notes": 0}
    exe = build(tmp)
    subprocess.run([exe, "export"], cwd=tmp, check=True)
    out = [f"Full sha256={FULL_SHA256}"]
    for sample in ("selection_while_filtered", "shown", "all"):
        path = tmp / ("all.pianino.zip" if sample == "all" else sample + ".zip")
        out.append(inspect(path, rows, samples[sample]))
    assert not (tmp / "empty.zip").exists()
    out.append("empty_export=rejected")
    stream_copy(tmp)
    out.append(inspect(tmp / "stream.zip", rows, samples["all"], stream=True) +
               " deflate_with_descriptor=129")
    # Neither restore may fall back to the original files.
    shutil.rmtree(tmp / "raw")
    out.extend(subprocess.check_output([exe, "restore"], cwd=tmp, text=True).splitlines())
    out.append(inspect(tmp / "again.zip", rows, samples["all"]))
    first = (tmp / "all.pianino.zip").read_bytes()
    assert first == (tmp / "again.zip").read_bytes()
    out.append(f"identical_reexport=true bytes={len(first)} sha256={sha256(first).hexdigest()}")
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run without -O so assertions are active")
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("archive", type=Path)
    cli.add_argument("--output", type=Path, help="Save a separate report to an unused path")
    args = cli.parse_args()
    with tempfile.TemporaryDirectory() as work:
        report = verify(args.archive, Path(work).resolve())
    print(report, end="")
    if args.output:
        with args.output.open("x", encoding="utf8", newline="\n") as result:
            result.write(report)
    elif report != (HERE / "results.log").read_text(encoding="utf8"):
        raise ValueError("Report differs from results.log")
