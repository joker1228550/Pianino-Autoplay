"""Compile the Studio folder scanner and feed it the authenticated Full playlist."""
from hashlib import sha256
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]
corpus = runpy.run_path(str(RUST / "progress/M1-bundle/corpus/verify.py"))


def build(tmp, *, scenario=None):
    src = RUST / "crates/neon/src"
    music = (src / "win/music.rs").read_text(encoding="utf8")
    win = (src / "win.rs").read_text(encoding="utf8")
    # Use the actual functions verbatim. A moved boundary must fail this probe.
    code = (music[music.index("type Files ="):music.index("#[derive", music.index("const LIMIT:"))]
            + win[win.index("fn read_file("):win.index("fn open_bank(")]
            + music[music.index("fn supported_file("):music.index("fn start(hwnd:")])
    (tmp / "scanner.rs").write_text(code, encoding="utf8")
    for name in ("library.rs", "notes.rs", "shortcuts.rs"):
        shutil.copyfile(src / name, tmp / name)
    shutil.copytree(src / "notes", tmp / "notes")
    with (tmp / "notes/writing.rs").open("a", encoding="utf8") as f:
        f.write("\n#[cfg(not(windows))]\npub use composition::Input;\n")
    harness = (HERE / "folders.rs").read_text(encoding="utf8")
    if scenario is not None:
        # Reuse the instrumented scanner verbatim in the 10,000-file disk run.
        harness = harness[:harness.index("fn main() {")] + scenario.read_text(encoding="utf8")
    (tmp / "folders.rs").write_text(harness, encoding="utf8")
    target = tmp / "target"
    subprocess.run(["cargo", "build", "--release", "--frozen", "--target-dir", target,
                    "-p", "pianino-midi", "-p", "pianino-preview"], cwd=RUST, check=True)
    lib = target / "release"
    binary = tmp / ("folders.exe" if os.name == "nt" else "folders")
    cmd = ["rustc", "--edition=2024", "-O", "-C", "overflow-checks=yes",
           "folders.rs", "-L", f"dependency={lib / 'deps'}", "-o", binary]
    for name in ("pianino_midi", "pianino_preview"):
        cmd.extend(["--extern", f"{name}={lib / ('lib' + name + '.rlib')}"])
    subprocess.run(cmd, cwd=tmp, check=True)
    return binary


def verify(archive, tmp):
    rows = corpus["sources"](archive, tmp)
    raw = tmp / "raw"
    names = sorted((r["title"] + ".txt", r["source_sha256"]) for r in rows.values())
    # Deliberately create the directory entries in reverse order, not the expected order.
    staged = tmp / "staged"
    raw.rename(staged)
    raw.mkdir()
    for name, _ in reversed(names):
        (staged / name).rename(raw / name)
    (tmp / "expected.txt").write_text("".join(f"{d} {n}\n" for n, d in names), encoding="utf8")
    shutil.copyfile(RUST / "fixtures/p06-dusk.mid", tmp / "Начало.MiDi")
    subprocess.run([build(tmp)], cwd=tmp, check=True)
    for name, digest in names:
        assert sha256((raw / name).read_bytes()).hexdigest() == digest
    print(f"PASS original files intact=128 bytes={sum(int(r['source_bytes']) for r in rows.values())}")


if __name__ == "__main__":
    if not __debug__ or len(sys.argv) != 2:
        raise SystemExit("Usage: python3 -B verify.py PATH_TO_FULL_ZIP")
    with tempfile.TemporaryDirectory(prefix="pn-folders-") as temp:
        verify(Path(sys.argv[1]), Path(temp).resolve())
