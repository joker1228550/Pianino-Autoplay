"""Exercise cover choices, ZIP exchange and profile moves on two Linux volumes."""
import argparse
from copy import deepcopy
from hashlib import sha256
import json
import os
from pathlib import Path
import runpy
import shutil
import struct
import subprocess
import tempfile
import zipfile
import zlib

HERE = Path(__file__).resolve().parent
VOLUMES = runpy.run_path(str(HERE.parent / "volumes/verify.py"))
snapshot, unread = VOLUMES["snapshot"], VOLUMES["unread"]


def build(work, full):
    profiles = VOLUMES["build"](work, full)
    shutil.copyfile(HERE / "exchange.rs", work / "exchange.rs")
    args = ["rustc", "--edition=2024", "-Dwarnings", "-O", "-C", "overflow-checks=yes",
            "exchange.rs", "-L", "dependency=target/release/deps", "-o", "exchange"]
    for name in ("pianino_midi", "pianino_preview"):
        args += ["--extern", f"{name}=target/release/lib{name}.rlib"]
    subprocess.run(args, cwd=work, check=True)
    return profiles


def png(number, manual):
    """Distinct, deterministic 1x1 RGB test vectors for checking song identity."""
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    data = bytes((0, number, 255 - number, 255 if manual else 0))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(data, level=0)) + chunk(b"IEND", b""))


def cover_key(row):
    return f"covers/{row['Entry']['Id']}.image"


def attach(row, image, *, manual):
    row["Entry"]["HasCover"] = image is not None
    row["UserCover"] = manual and image is not None
    row["CoverHidden"] = image is None
    if image is None:
        row.pop("CoverHash", None)
    else:
        row["CoverHash"] = sha256(image).hexdigest()


def prepare(full, dest, *, damaged=False):
    # Only the cover fields and members are added. The 128 original scores
    # remain byte-for-byte equal to the independently checked Full export.
    with zipfile.ZipFile(full) as src, zipfile.ZipFile(dest, "x") as dst:
        doc = json.loads(src.read("library.json"))
        for name in src.namelist():
            if name != "library.json":
                dst.writestr(name, src.read(name))
        for n, row in enumerate(doc["Songs"]):
            image = png(n, False)
            attach(row, image, manual=False)
            # Valid PNG and ZIP CRC, wrong attachment digest.
            dst.writestr(cover_key(row), png(0, True) if damaged and n == 0 else image)
        dst.writestr("library.json", json.dumps(doc, ensure_ascii=False).encode())


def expected(archive, manual):
    manual.mkdir()
    with zipfile.ZipFile(archive) as z:
        doc = json.loads(z.read("library.json"))
        members = {k: sha256(z.read(k)).hexdigest() for k in z.namelist() if k != "library.json"}
    changed, edited = deepcopy(doc), members.copy()
    for n, row in enumerate(changed["Songs"]):
        if n % 4 == 3:
            continue
        name = cover_key(row)
        image = None
        if n % 2 == 0:
            image = png(n, True)
            (manual / f"{n}.png").write_bytes(image)
            edited[name] = sha256(image).hexdigest()
        else:
            edited.pop(name, None)
        attach(row, image, manual=True)
    return (doc, members), (changed, edited)


def verify_zip(path, expected_zip):
    doc, members = expected_zip
    with zipfile.ZipFile(path) as z:
        assert len(z.namelist()) == len(members) + 1
        assert set(z.namelist()) == set(members) | {"library.json"}
        assert json.loads(z.read("library.json")) == doc
        for key, digest in members.items():
            assert sha256(z.read(key)).hexdigest() == digest, key
    return path.read_bytes()


def snapshot_inputs(paths):
    return {p: snapshot(p) if p.is_dir() else (sha256(p.read_bytes()).digest(), p.stat().st_mtime_ns)
            for p in paths}


def source_label(n):
    if n % 8 == 0:
        return f"HTTPS · image-{n}.example.org".encode()
    if n % 8 == 2:
        return f"MusicBrainz · Автор · Альбом 🎹 · 11111111-2222-3333-4444-{n:012d}".encode()
    if n % 16 == 4:
        return "Страница · onlinesequencer.net".encode()
    if n % 16 == 6:
        return "Страница · www.virtualpiano.net".encode()
    return None


def scenario(work, other, archive, sources):
    with zipfile.ZipFile(archive) as z:
        count = len(json.loads(z.read("library.json"))["Songs"])
    folder = work / f"Обмен {count}"
    folder.mkdir()
    choices = folder / "Выбор 🎹"
    auto, mixed = expected(archive, choices)
    protected = [*sources, archive, choices]
    untouched = snapshot_inputs(protected)
    old, target, back = folder / "Старый", other / folder.name, folder / "Возврат"
    fresh = folder / "Получатель"
    origin, outgoing = folder / "auto.zip", folder / "mixed.zip"

    def operation(command, profile, *inputs):
        return subprocess.check_output([work / "exchange", command, profile, *inputs],
                                       cwd=work, text=True).splitlines()

    def transfer(command, profile, path):
        subprocess.run([work / "volume", command, profile, path, str(count)], cwd=work, check=True)

    def check(profile, destination, *, changed=False, received=False, labels=False):
        # Read the application choices, then independently verify every member
        # and the complete JSON. Reimported overrides become archived defaults.
        before = snapshot(profile)
        rows = operation("read", profile)
        doc, members = mixed if changed else auto
        assert len(rows) == count
        for n, line in enumerate(rows):
            song, mode, default, visible, label_hash = line.split()
            label = source_label(n) if labels else None
            assert label_hash == (sha256(label).hexdigest() if label else "-")
            item = doc["Songs"][n]
            assert song == item["FileHash"]
            original = item if received else auto[0]["Songs"][n]
            assert default == original.get("CoverHash", "-")
            assert visible == item.get("CoverHash", "-")
            local = ("Manual", "Hidden", "Manual", "Auto")[n % 4]
            assert mode == (local if changed and not received else "Auto")
        transfer("export", profile, destination)
        assert snapshot(profile) == before
        return verify_zip(destination, (doc, members))

    transfer("import", old, archive)
    initial = snapshot(old)
    assert not (old / "pn-covers").exists()
    assert len(initial) == (385 if count == 128 else 7)
    index = (old / "music.pnlib").read_bytes()
    assert sha256(index[:-32]).digest() == index[-32:] and os.fsencode(old) not in index
    for row in auto[0]["Songs"]:
        digest = row["FileHash"]
        path, = [p for p in initial if p.name == digest + ".autoplay"]
        assert initial[path][0].hex() == digest
        assert path.with_suffix(".info") in initial
        if "CoverHash" in row:
            assert initial[path.with_suffix(".image")][0].hex() == row["CoverHash"]
    baseline = check(old, origin)
    operation("mix", old, choices)
    saved = snapshot(old)
    assert {k: saved[k] for k in initial} == initial
    local = saved.keys() - initial.keys()
    assert len(local) == (96 if count == 128 else 2)
    assert all(p.parent == Path("pn-covers") and p.suffix == ".pncover" for p in local)
    operation("mix", old, choices)
    assert snapshot(old) == saved
    operation("repeat", old, archive)
    assert snapshot(old) == saved
    # M1.59 updates only the display label of selected manual covers.
    local_zip = folder / "local.zip"
    without_labels = check(old, local_zip, changed=True)
    operation("attribute", old)
    updated = snapshot(old)
    stamped = {p for p in saved if saved[p] != updated[p]}
    assert updated.keys() == saved.keys()
    assert len(stamped) == (32 if count == 128 else 1) and stamped <= local
    # M1.60 signs another 16 manual selections. The original 33 labels
    # across both libraries and all unrelated records must remain untouched.
    operation("pages", old)
    combined = snapshot(old)
    assert combined.keys() == updated.keys()
    pages = {p for p in updated if updated[p] != combined[p]}
    assert len(pages) == (16 if count == 128 else 0) and pages <= local - stamped
    for n, row in enumerate(auto[0]["Songs"]):
        expected_label = source_label(n)
        if not expected_label:
            continue
        records = pages if n % 16 in (4, 6) else stamped
        name, = [p for p in records if row["FileHash"] in p.name]
        raw = (old / name).read_bytes()
        assert raw.startswith(b"PNCOVER2") and raw[48] == 1
        assert sha256(raw[:-32]).digest() == raw[-32:]
        length, = struct.unpack("<H", raw[49:51])
        assert raw[51:51 + length] == expected_label
        assert raw[51 + length:-32] == png(n, True)
    saved = combined
    operation("attribute", old)
    operation("pages", old)
    operation("repeat", old, archive)
    assert snapshot(old) == saved
    protected.extend((origin, local_zip))
    with unread(*protected):
        exported = check(old, outgoing, changed=True, labels=True)
    assert exported == without_labels
    assert all(source_label(n) not in exported for n in range(count) if source_label(n))
    with unread(*protected, old):
        transfer("import", fresh, outgoing)
        received = snapshot(fresh)
        assert not (fresh / "pn-covers").exists()
        operation("repeat", fresh, outgoing)
        assert snapshot(fresh) == received
    protected.append(outgoing)
    with unread(*protected, old):
        assert check(fresh, folder / "received.zip", changed=True, received=True) == exported

    shutil.copytree(old, target)
    assert snapshot(target) == saved
    protected.append(fresh)
    first = auto[0]["Songs"][0]["FileHash"]
    image, = [p for p in saved if p.name == first + ".image"]
    override, = [p for p in local if first in p.name]
    other_choice = min(p for p in local if p != override)
    if count == 128:
        hidden = auto[0]["Songs"][1]["FileHash"]
        missing, = [p for p in saved if p.name == hidden + ".image"]
    else:
        missing, = [p for p in saved if p.suffix == ".mid"]

    def reject(name, path, replacement=None):
        item = target / path
        if replacement is None:
            item.unlink()
        else:
            item.write_bytes(replacement)
        damaged = snapshot(target)
        output = folder / f"rejected-{name}.zip"
        with unread(*protected, old):
            if path == image:
                operation("reject-reset", target)
            transfer("reject", target, output)
        assert not output.exists() and snapshot(target) == damaged
        shutil.copy2(old / path, item)
        assert snapshot(target) == saved

    wrong = bytearray((target / override).read_bytes())
    wrong[-1] ^= 1
    reject("checksum", override, wrong)
    reject("swapped", override, (target / other_choice).read_bytes())
    reject("default", image)
    reject("missing", missing)
    with unread(*protected, old):
        assert check(target, folder / "second.zip", changed=True, labels=True) == exported
    assert snapshot(old) == saved
    shutil.rmtree(old)
    shutil.copytree(target, back)
    assert snapshot(back) == saved
    with unread(*protected, target):
        assert check(back, folder / "back.zip", changed=True, labels=True) == exported
        operation("reset", back)
        assert snapshot(back) == initial
        assert check(back, folder / "reset.zip") == baseline
    assert snapshot(target) == saved
    assert snapshot_inputs(untouched.keys()) == untouched
    assert origin.read_bytes() == baseline and outgoing.read_bytes() == exported
    print(f"PASS songs={count} files={len(initial)}+{len(local)} auto={len(baseline)} "
          f"sha256={sha256(baseline).hexdigest()} mixed={len(exported)} "
          f"sha256={sha256(exported).hexdigest()} rejections=5 old_opens=0 reset=identical "
          f"labels={len(stamped)} pages={len(pages)} private_zip_unchanged=true", flush=True)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("archive", type=Path)
    cli.add_argument("--home", type=Path, default=Path.cwd())
    cli.add_argument("--other", type=Path, default=Path("/dev/shm"))
    args = cli.parse_args()
    if not __debug__ or args.home.stat().st_dev == args.other.stat().st_dev:
        raise RuntimeError("Enable assertions and provide two distinct filesystems")
    print(f"st_dev {args.home.stat().st_dev} -> {args.other.stat().st_dev}", flush=True)
    with (tempfile.TemporaryDirectory(dir=args.home, prefix="pn-cover-") as first,
          tempfile.TemporaryDirectory(dir=args.other, prefix="pn-cover-") as second):
        work, other = Path(first).resolve(), Path(second).resolve()
        full = work / "input.zip"
        shutil.copyfile(args.archive, full)
        plain, assets = build(work, full)
        sources = [work / "raw", work / "source", full, plain]
        probe = next((work / "raw").iterdir())
        try:
            with unread(*sources):
                probe.read_bytes()
        except AssertionError:
            print("PASS monitor positive control", flush=True)
        else:
            raise RuntimeError("source monitor is not active")
        incoming, damaged = work / "covers.zip", work / "wrong.zip"
        prepare(plain, incoming)
        prepare(plain, damaged, damaged=True)
        empty = work / "Пустая"
        original = snapshot_inputs([damaged])
        subprocess.run([work / "exchange", "reject-import", empty, damaged], cwd=work, check=True)
        assert not snapshot(empty) and snapshot_inputs([damaged]) == original
        print("PASS valid ZIP with wrong cover digest rejected", flush=True)
        for archive in (incoming, assets):
            scenario(work, other, archive, sources)


if __name__ == "__main__":
    main()
