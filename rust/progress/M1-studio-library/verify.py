"""Offline reference for library command 41. No desktop executable is started."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import struct
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[1]
ROOT = RUST.parent
CORPUS = runpy.run_path(str(HERE.parent / "M1-bundle/corpus/verify.py"))


def build(tmp):
    target = tmp / "target"
    subprocess.run(["cargo", "build", "--frozen", "--release", "--target-dir", target,
                    "-p", "pianino-midi", "-p", "pianino-preview"], cwd=RUST, check=True)
    src = RUST / "crates/neon/src"
    for name in ("collection", "library", "notes", "queue", "shortcuts"):
        shutil.copyfile(src / (name + ".rs"), tmp / (name + ".rs"))
        if (src / name).is_dir():
            shutil.copytree(src / name, tmp / name)
    with (tmp / "notes/writing.rs").open("a", encoding="utf8") as f:
        f.write("\n#[cfg(not(windows))]\npub use composition::Input;\n")
    for name in ("check.rs", "snapshots.rs"):
        shutil.copyfile(HERE / name, tmp / name)
    exe = tmp / ("check.exe" if os.name == "nt" else "check")
    lib = target / "release"
    cmd = ["rustc", "--edition=2024", "-O", "-C", "overflow-checks=yes",
           "check.rs", "-L", f"dependency={lib / 'deps'}", "-o", exe]
    for name in ("pianino_midi", "pianino_preview"):
        cmd += ["--extern", f"{name}={lib / ('lib' + name + '.rlib')}"]
    subprocess.run(cmd, cwd=tmp, check=True)
    return exe


def inventory(folder):
    # Capture the index too. File names and modification times stay local.
    return {p.name: (sha256(p.read_bytes()).digest(), p.stat().st_mtime_ns)
            for p in folder.iterdir()}


def snapshots(tmp, run):
    studio = tmp / "studio"
    clean = inventory(tmp / "same")
    edited = inventory(tmp / "managed")
    assert len(clean) == len(edited) == 128
    run("create")
    first = inventory(studio)
    ids = list(range(1, len(clean) + 1))
    repeated = run("repeat")
    assert repeated == [i for i in ids for _ in range(2)]
    assert inventory(studio) == first
    first.pop("music.pnlib")
    assert sorted(h for h, _ in first.values()) == sorted(h for h, _ in clean.values())
    revised = run("revise")
    assert revised == ids
    versions = inventory(studio)
    versions.pop("music.pnlib")
    assert first.items() <= versions.items()
    current = {k: v for k, v in versions.items() if k not in first}
    assert sorted(h for h, _ in current.values()) == sorted(h for h, _ in edited.values())

    (tmp / "raw").rename(tmp / "offline")
    run("reopen")
    # The source paths in the reference index are now unavailable.
    index = inventory(tmp / "music")
    relocated = run("relocate")
    assert relocated == ids + ids
    after = inventory(studio)
    moved = inventory(tmp / "moved")
    links = inventory(tmp / "links")
    run("readback")
    assert inventory(studio) == after and inventory(tmp / "moved") == moved
    assert inventory(tmp / "links") == links and inventory(tmp / "music") == index
    after.pop("music.pnlib")
    assert after == first
    assert {k: v[0] for k, v in moved.items()} == {k: v[0] for k, v in edited.items()}
    return dict(new_snapshots=len(first), repeat_writes_unchanged=len(repeated),
                updated_ids=len(current), stale_links_rejected=len(revised),
                previous_files_intact=len(after), relinked_projects=len(moved),
                missing_bound_file_rejected=len(moved), older_revision_rejected=len(moved),
                relinked_originals=len(relocated) - len(moved),
                project_hashes_sha256=sha256(b"".join(moved[k][0] for k in sorted(moved))).hexdigest())


def verify(archive, tmp):
    rows = CORPUS["sources"](archive, tmp)
    raw = tmp / "raw"
    for ident, row in rows.items():
        (raw / (row["title"] + ".txt")).rename(raw / (ident + ".txt"))
    exe = build(tmp)

    def run(action):
        output = subprocess.check_output([exe, action], cwd=tmp, text=True)
        return [int(line) for line in output.splitlines()]

    run("make")
    run("update")
    operations = snapshots(tmp, run)
    assert len(list((tmp / "offline").iterdir())) == 128
    totals = {"source": 0, "clean": 0, "edited": 0}
    hashes = []
    with zipfile.ZipFile(archive) as full:
        names = sorted(n for n in full.namelist() if "/App/playlist/" in n)
        for name, (ident, row) in zip(names, rows.items(), strict=True):
            source = full.read(name)
            assert source == (tmp / "offline" / (ident + ".txt")).read_bytes()
            assert source == (tmp / "managed" / (ident + ".original.txt")).read_bytes()
            clean = (tmp / "same" / (ident + ".pianino")).read_bytes()
            edited = (tmp / "managed" / (ident + ".pianino")).read_bytes()
            assert sha256(edited).hexdigest() == row["project_sha256"], ident
            # Independently inspect both binary containers and the embedded input.
            for data, magic, edits in ((clean, b"PNPROJ01", 0), (edited, b"PNPROJ04", 1)):
                assert data[:12] == magic + b"NOTE"
                name_len, size, count = struct.unpack_from("<III", data, 16)
                assert count == edits and size == len(source)
                assert data[28:60] == sha256(source).digest()
                assert data[60:60 + name_len] == (ident + ".txt").encode()
                assert data[60 + name_len:60 + name_len + size] == source
                assert data[-32:] == sha256(data[:-32]).digest()
            for k, data in zip(totals, (source, clean, edited), strict=True):
                totals[k] += len(data)
                hashes.append(sha256(data).digest())
    assert len(set(hashes)) == len(hashes) == 384
    assert sha256(archive.read_bytes()).hexdigest() == CORPUS["FULL_SHA256"]
    return dict(full_sha256=CORPUS["FULL_SHA256"], originals=len(rows),
                notes=sum(int(r["attacks"]) for r in rows.values()),
                bytes=totals, distinct_sha256=len(set(hashes)),
                hashes_sha256=sha256(b"".join(hashes)).hexdigest(),
                sample_001={k: d.hex() for k, d in zip(totals, hashes[:3], strict=True)}), operations


def reference():
    # Apply just the anchored edits needed for these six C# files, in memory.
    registry = (RUST / "reference/sources.sha256").read_text(encoding="utf-8-sig")
    pinned = {key: digest for digest, key in (s.split("  ", 1) for s in registry.splitlines())}
    commands = json.loads((RUST / "baseline/commands.json").read_bytes())["items"]
    cmd, = (c for c in commands if c["id"] == 41)
    assert cmd["original"] == "SaveToPlaylistButton_Click"
    assert cmd["action_ru"] == "Сохранить в мою музыку"
    patches = {}
    for release in range(3184, 3188):
        folder = ROOT / f"Release{release}/Overlay"
        manifest = json.loads((folder / "manifest.json").read_bytes())
        files = manifest.get("files", {})
        for part in manifest.get("parts", []):
            files.update(json.loads((folder / part).read_bytes()))
        patches[release] = files
    report = {}
    for start, name, marker in [
        (3182, "GUI/GraphicalUserInterface.NeonLibrary3180.cs",
         f'NeonCommand3180(41, "{cmd["action_ru"]}", {cmd["original"]})'),
        (3183, "GUI/GraphicalUserInterface.Playlist.cs", "private async void SaveToPlaylistButton_Click("),
        (3178, "Core/PlaylistLibrary.cs", "internal PlaylistEntry AddDocument("),
        (3179, "Core/SongDocumentCodec.cs", "internal static void SaveAtomic("),
        (3180, "GUI/GraphicalUserInterface.Collections.cs", "private async Task AddToActiveCollectionAsync("),
        (3178, "GUI/GraphicalUserInterface.SaveStatus3130.cs", "private async Task MarkStudioLibrarySaved3130Async("),
    ]:
        key = "Tower Unite Instrument Autoplayer/" + name
        data = (ROOT / f"Release{start}/Overlay/files" / key).read_bytes()
        source = data.decode("utf8")
        initial = source.count("\n", 0, source.index(marker)) + 1
        layers = [start]
        for release, files in patches.items():
            if key in files:
                patch = files[key]
                assert sha256(source.encode()).hexdigest() == patch["before_sha256"]
                for old, new in patch["edits"]:
                    assert source.count(old) == 1
                    source = source.replace(old, new)
                layers.append(release)
        assert sha256(source.encode()).hexdigest() == pinned[key]
        assert source.count(marker) == 1
        report[name] = dict(layers=layers, initial_line=initial,
                            line=source.count("\n", 0, source.index(marker)) + 1, sha256=pinned[key])
    return report


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run without -O so assertions remain active")
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("archive", type=Path)
    cli.add_argument("--output", type=Path, help="Write a separate report to an unused path")
    args = cli.parse_args()
    result = {"legacy_sources": reference()}
    with tempfile.TemporaryDirectory() as work:
        result["corpus"], result["snapshot_library"] = verify(args.archive, Path(work).resolve())
    text = json.dumps(result, indent=2, ensure_ascii=False) + "\n"
    if args.output:
        with args.output.open("x", encoding="utf8", newline="\n") as out:
            out.write(text)
    elif text != (HERE / "results.json").read_text(encoding="utf8"):
        raise ValueError("Report differs from results.json")
    print(text, end="")
