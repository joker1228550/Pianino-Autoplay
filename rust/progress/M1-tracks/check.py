"""Pass the original 3.18.7 unsigned Full ZIP and optionally the pinned Runtime ZIP."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
archive = Path(sys.argv[1])
if hashlib.sha256(archive.read_bytes()).hexdigest() != "3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5":
    raise SystemExit("Expected the pinned 3.18.7 unsigned Full zip")
with tempfile.TemporaryDirectory() as scratch, zipfile.ZipFile(archive) as z:
    work = Path(scratch)
    names = sorted(n for n in z.namelist() if "/App/playlist/" in n)
    assert len(names) == 128
    for number, name in enumerate(names, 1):
        (work / str(number)).write_bytes(z.read(name))
    if len(sys.argv) == 3:
        runtime = Path(sys.argv[2])
        if hashlib.sha256(runtime.read_bytes()).hexdigest() != "c392cb6107eced5f3a380891ab8733ed8e405ff634fb73f2da428a64f2b9c87a":
            raise SystemExit("Expected the pinned 3.18.7 Native Candidate Runtime zip")
        with zipfile.ZipFile(runtime) as ref:
            for name in ("Tower Unite Instrument Autoplayer.exe", "Melanchall.DryWetMidi.dll", "WindowsInput.dll"):
                (work / name).write_bytes(ref.read("Runtime/" + name))
        subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-File",
                        HERE / "reference.ps1", "-Work", work], check=True)
        if (work / "reference.csv").read_text() != (HERE / "reference.csv").read_text():
            raise SystemExit("Unexpected .NET track descriptions or choices")
        print("All 470 reference rows match")
    for profile in ["debug", "release"]:
        out = work / profile
        subprocess.run(["cargo", "build", "--frozen", "--target-dir", work, "-p", "pianino-midi",
                        "--manifest-path", HERE.parent.parent / "Cargo.toml"]
                       + (["--release"] if profile == "release" else []), check=True)
        compile_args = ["rustc", "--edition", "2024", "-D", "warnings", "-C", "overflow-checks=yes",
                        "--extern", f"pianino_midi={out}/libpianino_midi.rlib",
                        "-L", f"dependency={out}/deps"]
        subprocess.run(compile_args + ["--test", HERE / "choice.rs", "-o", work / "choice"], check=True)
        subprocess.run([work / "choice"], check=True)
        subprocess.run(compile_args + (["-O"] if profile == "release" else [])
                       + [HERE / "tracks.rs", "-o", work / "tracks"], check=True)
        output = subprocess.check_output([work / "tracks", work])
        if output != (HERE / "tracks.csv").read_bytes():
            raise SystemExit(f"Different projection in {profile}")
        print(f"{profile} matches reference for all 128 documents")
