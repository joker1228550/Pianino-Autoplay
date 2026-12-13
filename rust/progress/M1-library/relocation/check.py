"""Move the real test executable, its profile and a separate MIDI in distinct steps."""
from hashlib import sha256
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]
SCANNER = runpy.run_path(str(HERE.parent / "folders/verify.py"))


def snapshot(folder):
    return {p.relative_to(folder): (p.stat().st_mtime_ns, sha256(p.read_bytes()).digest())
            for p in folder.rglob("*") if p.is_file()}


def run(tmp):
    src = RUST / "crates/neon/src"
    for name in ("bundle", "collection"):
        shutil.copytree(src / name, tmp / name)
        shutil.copyfile(src / (name + ".rs"), tmp / (name + ".rs"))
    exe = SCANNER["build"](tmp, scenario=HERE / "relocation.rs")
    app = tmp / "Приложение"
    profile = tmp / "Данные"
    root = tmp / "Внешние"
    deep = tmp.joinpath(*[f"Папка номер {i} с длинным названием" for i in range(10)])
    app.mkdir()
    deep.mkdir(parents=True)
    exe.rename(app / exe.name)
    (root / "Диск").mkdir(parents=True)
    solo = root / "Диск/Соло.mid"
    other = root / "Сборник.mid"
    shutil.copyfile(RUST / "fixtures/p06-dusk.mid", solo)
    shutil.copyfile(RUST / "fixtures/t10-chords.mid", other)

    def start(stage):
        subprocess.run([app / exe.name, stage, solo], cwd=root,
                       env=dict(os.environ, LOCALAPPDATA=str(profile)), check=True)

    start("create")
    files = snapshot(profile)
    path = Path("PianinoStudio/NeonPreview/Music/music.pnlib")
    assert len(files) == 4 and path in files
    index = (profile / path).read_bytes()
    assert sha256(index[:-32]).digest() == index[-32:]
    old_profile = profile
    app = app.rename(deep / "Студия")
    start("app")
    assert snapshot(profile) == files
    profile = profile.rename(deep / "Профиль")
    start("profile")
    assert str(solo).encode() in index and str(old_profile).encode() not in index
    assert snapshot(profile) == files

    root = root.rename(deep / "Внешние")
    (root / "Диск").rename(root / "Замена")
    (root / "Подмена").mkdir()
    shutil.copyfile(root / "Сборник.mid", root / "Подмена/Соло.mid")
    start("move")
    fresh = snapshot(profile)
    assert fresh.keys() == files.keys()
    assert {k for k in files if files[k] != fresh[k]} == {path}
    moved = root / "Замена/Соло.mid"
    original = moved.read_bytes()
    # Change only the first note velocity. Both variants are valid MIDI of identical size.
    changed = original.replace(bytes.fromhex("90 3E 50"), bytes.fromhex("90 3E 51"), 1)
    assert changed != original
    moved.write_bytes(changed)
    start("changed")
    assert moved.read_bytes() == changed and snapshot(profile) == fresh
    moved.write_bytes(original)
    start("reopen")
    assert snapshot(profile) == fresh
    data = (profile / path).read_bytes()
    assert sha256(data[:-32]).digest() == data[-32:]
    assert str(moved).encode() in data and str(solo).encode() not in data
    assert str(profile).encode() not in data
    archive = (root / "before.zip").read_bytes()
    assert archive == (root / "after.zip").read_bytes()
    with zipfile.ZipFile(root / "after.zip") as z:
        assert z.testzip() is None
        assert len([s for s in z.namelist() if s.startswith("songs/")]) == 3
    print(f"ZIP bytes={len(archive)} sha256={sha256(archive).hexdigest()}")
    assert (root / "Замена/Соло.mid").read_bytes() == (RUST / "fixtures/p06-dusk.mid").read_bytes()
    print("PASS 6 starts, 3 tracks, metadata, protected attachment, busy, changed MIDI, stable index and ZIP")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Assertions required")
    with tempfile.TemporaryDirectory(prefix="pn-move-") as work:
        run(Path(work).resolve())
