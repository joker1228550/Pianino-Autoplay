"""Compile the actual Neon modules in test mode, without a Windows desktop."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]


def build(work):
    target = work / "target"
    names = ("pianino-midi", "pianino-assist", "pianino-preview")
    args = ["cargo", "build", "--frozen", "--target-dir", target]
    for name in names:
        args.extend(["-p", name])
    subprocess.run(args, cwd=RUST, check=True)
    exe = work / ("retry.exe" if os.name == "nt" else "retry")
    lib = target / "debug"
    cmd = ["rustc", "--edition=2024", "--test", "--crate-name", "report_probe",
           "-C", "overflow-checks=yes", "-L", f"dependency={lib / 'deps'}", "-o", exe]
    for name in names:
        crate = name.replace("-", "_")
        cmd.extend(["--extern", f"{crate}={lib / ('lib' + crate + '.rlib')}"])
    subprocess.run([*cmd, "-"], cwd=RUST / "crates/neon/src",
                   env=dict(os.environ, RETRY_FIXTURES=str(RUST / "fixtures")),
                   input=(HERE / "retry.rs").read_bytes(), check=True)
    return exe


def inspect(path):
    with zipfile.ZipFile(path) as archive:
        if len(archive.namelist()) != len(set(archive.namelist())):
            raise ValueError("duplicate archive name")
        manifest = json.loads(archive.read("library.json"))
        songs = {n: sha256(archive.read(n)).digest() for n in archive.namelist()
                 if n != "library.json"}
    return manifest, songs


def verify():
    with tempfile.TemporaryDirectory(prefix="pianino-report-") as folder:
        work = Path(folder).resolve()
        exe = build(work)
        subprocess.run([exe, "--exact", "full_import_retry", "--nocapture"],
                       cwd=work, check=True)
        case = work / "Повтор"
        doc, songs = inspect(case / "original.zip")
        other, same = inspect(case / "different.zip")
        if doc == other or songs != same or len(songs) != 2:
            raise ValueError("expected different manifests and identical song members")
        wanted = []
        for name in ("t05-dusk.autoplay", "t08-tail.autoplay"):
            data = (RUST / "fixtures" / name).read_bytes()
            if (case / name).read_bytes() != data:
                raise ValueError(f"source changed: {name}")
            wanted.append(sha256(data).digest())
        if sorted(songs.values()) != sorted(wanted):
            raise ValueError("archive music does not match fixtures")
        print("PASS Python: two intact sources, identical song members, different manifests")


if __name__ == "__main__":
    verify()
