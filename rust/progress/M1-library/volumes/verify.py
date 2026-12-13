"""Move two Music profiles across Linux filesystems. Run under Python 3.10+."""
import argparse
from contextlib import contextmanager
import ctypes
from hashlib import sha256
import json
import os
from pathlib import Path
import runpy
import select
import shutil
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]
CORPUS = runpy.run_path(str(RUST / "progress/M1-bundle/corpus/verify.py"))


def build(work, full):
    rows = CORPUS["sources"](full, work)
    sample = json.loads((RUST / "progress/M1-sets/transfer.json").read_bytes())["all"]
    exporter = CORPUS["build"](work)
    subprocess.run([exporter, "export"], cwd=work, check=True)
    archive = work / "all.pianino.zip"
    print(CORPUS["inspect"](archive, rows, sample), flush=True)
    reference = (RUST / "progress/M1-bundle/corpus/results.log").read_text(encoding="utf8")
    assert reference.splitlines()[-1].endswith("sha256=" + sha256(archive.read_bytes()).hexdigest())
    # Recreate just the outgoing Rust fixture used for the .NET exchange.
    subprocess.run(["cargo", "test", "--frozen", "-p", "pianino-neon", "--bin", "pianino-neon",
                    "--", "--exact", "bundle::attachments::interop::legacy_exchange", "--ignored"],
                   cwd=RUST, env=dict(os.environ, PIANINO_INTEROP_DIR=str(work),
                                     PIANINO_INTEROP_PHASE="send"), check=True)
    assets = work / "rust.zip"
    evidence = json.loads((RUST / "progress/M1-bundle/interop/exchange.json").read_bytes())
    assert sha256(assets.read_bytes()).hexdigest() == evidence["rust_sha256"]
    # Reuse the same Rust modules and rlibs as the Full exporter.
    shutil.copyfile(HERE / "volume.rs", work / "volume.rs")
    args = ["rustc", "--edition=2024", "-O", "-C", "overflow-checks=yes",
            "volume.rs", "-L", "dependency=target/release/deps", "-o", "volume"]
    for name in ("pianino_midi", "pianino_preview"):
        args += ["--extern", f"{name}=target/release/lib{name}.rlib"]
    subprocess.run(args, cwd=work, check=True)
    return archive, assets


@contextmanager
def unread(*trees):
    """Fail if the child opens or reads an old directory or file, even on a failed export."""
    libc = ctypes.CDLL(None, use_errno=True)
    watch = libc.inotify_init1(os.O_CLOEXEC | os.O_NONBLOCK)
    if watch < 0:
        raise OSError(ctypes.get_errno(), "inotify_init1")
    try:
        open_or_access = 0x20 | 0x01  # IN_OPEN | IN_ACCESS
        for tree in trees:
            # Watch all existing directories, including their immediate children.
            paths = [tree] + [p for p in tree.rglob("*") if p.is_dir()]
            for path in paths:
                if libc.inotify_add_watch(watch, os.fsencode(path), open_or_access) < 0:
                    raise OSError(ctypes.get_errno(), "inotify_add_watch", path)
        yield
        if select.select([watch], [], [], 0)[0]:
            raise AssertionError("unexpected access to original files")
    finally:
        os.close(watch)


def snapshot(folder):
    return {f.relative_to(folder): (sha256(f.read_bytes()).digest(), f.stat().st_mtime_ns)
            for f in folder.rglob("*") if f.is_file()}


def move(work, other, archive, count, full_zip):
    old = work / f"Профиль {count}"
    target = other / old.name
    back = work / f"Возврат {count}"
    exe = work / "volume"
    subprocess.run([exe, "import", old, archive, str(count)], cwd=work, check=True)
    original = snapshot(old)
    index = (old / "music.pnlib").read_bytes()
    assert sha256(index[:-32]).digest() == index[-32:] and os.fsencode(old) not in index
    assert len(original) == 1 + 2 * count + (2 if count == 2 else 0)
    assert sum(p.suffix == ".info" for p in original) == count
    expected = archive.read_bytes()
    with zipfile.ZipFile(archive) as z:
        items = json.loads(z.read("library.json"))["Songs"]
        assert len(items) == count
        songs = {p.stem: p for p in original if p.suffix == ".autoplay"}
        assert len(songs) == count
        for item in items:
            digest = item["FileHash"]
            song = songs[digest]
            assert original[song][0].hex() == digest
            assert song.with_suffix(".info") in original
        if count == 128:
            last = songs[items[-1]["FileHash"]]
            absent, corrupt = last.with_suffix(".info"), last
        else:
            for prefix, suffix in (("covers/", ".image"), ("originals/", ".mid")):
                member, = [k for k in z.namelist() if k.startswith(prefix)]
                path, = [p for p in original if p.suffix == suffix]
                assert z.read(member) == (old / path).read_bytes()
            absent, = [p for p in original if p.suffix == ".mid"]
            corrupt, = [p for p in original if p.suffix == ".image"]

    def check(label, folder, source, *, reject=False):
        out = work / f"{count}-{label}.zip"
        before = snapshot(folder)
        with unread(work / "raw", work / "source", full_zip, archive, source):
            subprocess.run([exe, "reject" if reject else "export", folder, out, str(count)],
                           cwd=work, check=True)
        assert snapshot(folder) == before
        if reject:
            assert not out.exists()
        else:
            assert before == original and out.read_bytes() == expected
            out.unlink()

    # The original profile and archive remain readable while the copy is incomplete.
    shutil.copytree(old, target)
    assert snapshot(target) == original
    missing = target / absent
    missing.unlink()
    check("incomplete", target, old, reject=True)
    shutil.copy2(old / absent, missing)
    damaged = target / corrupt
    changed = bytearray(damaged.read_bytes())
    changed[-1] ^= 1
    damaged.write_bytes(changed)
    check("changed", target, old, reject=True)
    shutil.copy2(old / corrupt, damaged)
    check("second", target, old)
    assert snapshot(old) == original
    shutil.rmtree(old)
    shutil.copytree(target, back)
    check("return", back, target)
    assert snapshot(target) == original
    assert archive.read_bytes() == expected
    print(f"PASS songs={count} files={len(original)} missing={missing.suffix} damaged={damaged.suffix} "
          f"old_opens=0 returned_zip={len(expected)} sha256={sha256(expected).hexdigest()}", flush=True)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("archive", type=Path)
    cli.add_argument("--home", type=Path, default=Path.cwd())
    cli.add_argument("--other", type=Path, default=Path("/dev/shm"))
    args = cli.parse_args()
    if not __debug__ or args.home.stat().st_dev == args.other.stat().st_dev:
        raise RuntimeError("Enable assertions and provide two distinct filesystems")
    print(f"st_dev {args.home.stat().st_dev} -> {args.other.stat().st_dev}", flush=True)
    with (tempfile.TemporaryDirectory(dir=args.home, prefix="pn-a-") as first,
          tempfile.TemporaryDirectory(dir=args.other, prefix="pn-b-") as second):
        work, other = Path(first).resolve(), Path(second).resolve()
        # Keep the monitor private. An unrelated reader of the user's Full ZIP must not affect it.
        full_zip = work / "input.zip"
        shutil.copyfile(args.archive, full_zip)
        full, assets = build(work, full_zip)
        # Positive control for the negative inotify assertions.
        probe = next((work / "raw").iterdir())
        try:
            with unread(work / "raw"):
                probe.read_bytes()
        except AssertionError:
            print("PASS source access detected in positive control", flush=True)
        else:
            raise RuntimeError("source monitor is not active")
        move(work, other, full, 128, full_zip)
        move(work, other, assets, 2, full_zip)


if __name__ == "__main__":
    main()
