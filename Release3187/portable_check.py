"""Internal Windows QA for two immutable Rust portable packages. Never installs."""
import argparse
import hashlib
import io
import json
import re
import struct
import zipfile
from pathlib import Path

PACKAGE = "Pianino_Studio_3.18.7_Rust_Portable.zip"
BANK = "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"
LIMITS = {"Pianino_Studio.exe": 64 << 20, "pianino-profile.exe": 64 << 20,
          "bank.bin": 128 << 20, "README_RU.txt": 65536, "build.json": 8192,
          "SHA256SUMS.txt": 2048}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def need(ok, message):
    if not ok:
        raise ValueError(message)


def verify(raw, sha, source):
    need(digest(raw) == sha, "package differs from the Windows build log")
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        members = z.infolist()
        need(len(members) == len(LIMITS) and set(z.namelist()) == LIMITS.keys(),
             "wrong portable file set")
        for item in members:
            need(item.orig_filename == item.filename and not item.flag_bits & 1
                 and 0 < item.file_size <= LIMITS[item.filename]
                 and item.compress_type in (zipfile.ZIP_DEFLATED, zipfile.ZIP_STORED)
                 and (item.external_attr >> 16) & 0o170000 in (0, 0o100000),
                 "invalid archive member")
        files = {item.filename: z.read(item) for item in members}
    sums = "".join(f"{digest(data)}  {name}\n" for name, data in files.items()
                   if name != "SHA256SUMS.txt")
    need(sums.encode("ascii") == files["SHA256SUMS.txt"], "wrong checksums")
    build = json.loads(files["build.json"])
    need(re.fullmatch("[a-f0-9]{40}", source) and build["commit"] == source
         and build["version"] == "3.18.7" and build["unsigned"] is True
         and build["ordinary_start_without_external_midi"] is True
         and build["dettato_real_model_accepted"] is False
         and build["exe_sha256"] == digest(files["Pianino_Studio.exe"])
         and build["recognition_worker_sha256"] == digest(files["pianino-profile.exe"])
         and build["bank_sha256"] == BANK == digest(files["bank.bin"]),
         "wrong commit, executable, bank or approval state")
    return files


def inventory(path, sha, source):
    """Canonical staged-file digest for the internal PNUP3 envelope."""
    need(0 < path.stat().st_size <= 256 << 20, "oversized package")
    files = verify(path.read_bytes(), sha, source)
    body = "PNFILES1\n" + "".join(f"{digest(files[name])}  {name}\n" for name in LIMITS)
    return digest(body.encode("ascii"))


def refuse(raw, sha, source):
    try:
        verify(raw, sha, source)
    except (ValueError, zipfile.BadZipFile):
        return
    raise ValueError("negative portable control accepted")


def stage(folder, output, sha, source):
    path = folder / PACKAGE
    need(path.stat().st_size <= 256 << 20, "oversized package")
    raw = path.read_bytes()
    files = verify(raw, sha, source)
    refuse(raw[:-1], sha, source)
    refuse(raw, sha, "0" * 40)
    # Repack a modified binary with valid ZIP CRCs. The inner checksums
    # must still reject it even when supplied the new outer checksum.
    broken = io.BytesIO()
    with zipfile.ZipFile(broken, "w") as z:
        for name, data in files.items():
            if name == "Pianino_Studio.exe":
                data = bytes([data[0] ^ 1]) + data[1:]
            z.writestr(name, data)
    refuse(broken.getvalue(), digest(broken.getvalue()), source)
    output.mkdir()
    for name, data in files.items():
        target = output / name
        with target.open("xb") as f:
            f.write(data)
        need(digest(target.read_bytes()) == digest(data), "stage readback mismatch")
    print("PORTABLE_VERIFIED", source, sha, "negative_controls=3")


def profile(root):
    # Non-default F6 / F4 / F3 with all other optional commands unbound.
    prefs = root / "PianinoStudio" / "NeonPreview"
    prefs.mkdir(parents=True)
    payload = b"PNSHORT1" + struct.pack("<53H", 117, 115, 114, *([0] * 50))
    (prefs / "shortcuts.v1").write_bytes(payload + hashlib.sha256(payload).digest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("previous_sha")
    parser.add_argument("previous_commit")
    parser.add_argument("candidate_sha")
    parser.add_argument("candidate_commit")
    args = parser.parse_args()
    stage(args.root / "previous", args.root / "Студия A", args.previous_sha, args.previous_commit)
    stage(args.root / "candidate", args.root / "Студия B", args.candidate_sha, args.candidate_commit)
    profile(args.root / "Профиль")
