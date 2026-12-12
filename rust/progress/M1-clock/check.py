"""Run from rust with python3 progress/M1-clock/check.py FULL.zip."""
from pathlib import Path
import argparse
import os
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent / 'M1-tracks'))
from verify_core import unpack

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("archive", type=Path)
parser.add_argument("--output", type=Path, help="New CSV path, must not exist")
args = parser.parse_args()
with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    unpack(args.archive, work)
    target = work / "target"
    release = target / "release"
    names = ["midi", "assist", "preview"]
    cargo = ["cargo", "build", "--locked", "--frozen", "--release",
             "--manifest-path", HERE.parent.parent / "Cargo.toml", "--target-dir", target]
    exe = work / ("check.exe" if os.name == "nt" else "check")
    rustc = ["rustc", "--edition", "2024", "--test", "-C", "overflow-checks=yes",
             "-D", "warnings", "-O", "-L", f"dependency={release / 'deps'}"]
    for name in names:
        cargo.extend(["-p", f"pianino-{name}"])
        lib = f"pianino_{name}"
        rustc.extend(["--extern", f"{lib}={release / ('lib' + lib + '.rlib')}"])
    subprocess.run(cargo, check=True)
    subprocess.run([*rustc, HERE / "check.rs", "-o", exe], check=True)
    subprocess.run([exe, "--exact", "full_midi_layers", "--nocapture"], check=True,
                   env=dict(os.environ, PIANINO_NUMBERED_INPUT=str(work)))
    if args.output:
        with args.output.open("xb") as output, (work / "clock.csv").open("rb") as source:
            shutil.copyfileobj(source, output)
