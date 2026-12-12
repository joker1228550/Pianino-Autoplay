"""Audit keyboard commands and, optionally, Unicode 15.1 boundaries."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parent.parent
NEON = RUST / "crates/neon/src"
PIN = "ed9c5e92fd0911ccbeeb63c97cb19c519ea272ff1112ce843abd991582dd848f"


def run(work, unicode, measure):
    release = work / "target/release"
    exe = work / ("commands.exe" if os.name == "nt" else "commands")
    cargo = ["cargo", "build", "--frozen", "--release", "--lib",
             "--manifest-path", RUST / "Cargo.toml", "--target-dir", work / "target"]
    rustc = ["rustc", "--edition", "2024", "-C", "overflow-checks=yes",
             "-O", "-L", f"dependency={release / 'deps'}"]
    for lib in ("midi", "preview", "assist"):
        cargo.extend(["-p", f"pianino-{lib}"])
        name = "pianino_" + lib
        rustc.extend(["--extern", f"{name}={release / ('lib' + name + '.rlib')}"])
    subprocess.run(cargo, check=True)
    for source in ("notes.rs", "shortcuts.rs"):
        shutil.copyfile(NEON / source, work / source)
    shutil.copytree(NEON / "notes", work / "notes")
    for file in ("check.rs", "latency.rs"):
        shutil.copyfile(HERE / file, work / file)
    subprocess.run([*rustc, work / "check.rs", "-o", exe], check=True)
    args = [exe]
    if unicode:
        if hashlib.sha256(unicode.read_bytes()).hexdigest() != PIN:
            raise SystemExit("Expected unmodified GraphemeBreakTest-15.1.0.txt")
        args.append(unicode.resolve())
    env = os.environ.copy()
    if measure:
        env["PIANINO_TEXT_LATENCY"] = "1"
    subprocess.run(args, cwd=work, check=True, env=env)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--unicode", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--latency", action="store_true")
    parser.add_argument("--expected", type=Path, help="Reference CSV for the current command set")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        run(work, args.unicode, args.latency)
        data = (work / "profiles.csv").read_bytes()
        if args.output:
            with args.output.open("xb") as out:
                out.write(data)
        elif data != (args.expected or HERE.parent / "M1-project-copy" / "profiles.csv").read_bytes():
            raise SystemExit("Profile results changed")
        else:
            print("All rows match the reference CSV")
