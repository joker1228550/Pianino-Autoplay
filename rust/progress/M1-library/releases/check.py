"""Compile the standalone decision component with the workspace's JSON reader."""
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
MIDI = HERE.parents[2] / "crates/midi"


def run(*args, work):
    subprocess.run(args, cwd=work, check=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pn-releases-") as tmp:
        work = Path(tmp)
        for name in ("lib.rs", "parse.rs", "tests.rs", "requests.rs"):
            src = HERE.parents[2] / "crates/neon/src"
            original = src / "releases.rs" if name == "lib.rs" else src / "releases" / name
            shutil.copyfile(original, work / name)
        (work / "Cargo.toml").write_text(f"""[package]
name="pianino-release-selection"
version="3.18.7"
edition="2024"
rust-version="1.88"
publish=false
[lib]
path="lib.rs"
[dependencies]
pianino-midi={{path='{MIDI.as_posix()}'}}
""", encoding="utf8")
        run("cargo","generate-lockfile","--offline",work=work)
        run("cargo","fmt","--","--check",work=work)
        run("cargo","clippy","--all-targets","--frozen","--","-D","warnings",work=work)
        for flags in ([],["--release"]):
            run("cargo","test","--frozen",*flags,work=work)
