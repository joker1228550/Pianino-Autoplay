"""Read original N Portable bytes and rerun its existing Python receipt gates.

This does not execute downloaded Windows programs. The output must be new.
"""
from pathlib import Path, PurePosixPath
from hashlib import sha256
from zipfile import ZipFile
import argparse
import json
import os
import subprocess
import sys


def digest(raw):
    return sha256(raw).hexdigest()


def source_closure(repo, commit, report):
    rows = report["source_files"]
    paths = [r["file"] for r in rows]
    assert len(paths) == len(set(paths))
    for name in paths:
        p = PurePosixPath(name)
        assert not p.is_absolute() and ".." not in p.parts and "\\" not in name
    request = "".join(f"{commit}:{name}\n" for name in paths).encode()
    data = subprocess.check_output(["git", "cat-file", "--batch"], input=request, cwd=repo)
    pos = 0
    for row in rows:
        end = data.index(b"\n", pos)
        header = data[pos:end].split()
        assert len(header) == 3 and header[1] == b"blob", row["file"]
        length = int(header[2]); pos = end + 1
        raw = data[pos:pos + length]; pos += length + 1
        assert digest(raw) == row["sha256"], row["file"]
    assert pos == len(data)
    return {"source_commit": commit, "files": len(rows), "all_git_blob_bytes_match": True}


def verify(repo, native, commit, output):
    assert len(commit) == 40 and all(c in "0123456789abcdef" for c in commit)
    assert not output.exists()
    original = native / "Pianino_Studio_3.18.7_Rust_Portable.zip"
    raw = original.read_bytes()
    expected = {"Pianino_Studio.exe", "pianino-profile.exe", "bank.bin", "WebView2Loader.dll",
                "README_RU.txt", "THIRD_PARTY_NOTICES.txt", "build.json", "SHA256SUMS.txt"}
    with ZipFile(original) as archive:
        names = archive.namelist()
        assert len(names) == len(expected) and set(names) == expected
        assert archive.testzip() is None
        files = {name: archive.read(name) for name in names}
    sums = {}
    for line in files["SHA256SUMS.txt"].decode("ascii").splitlines():
        value, name = line.split("  ", 1)
        assert name not in sums and name in expected - {"SHA256SUMS.txt"}
        assert digest(files[name]) == value, name
        sums[name] = value
    assert set(sums) == expected - {"SHA256SUMS.txt"}
    build = json.loads(files["build.json"])
    assert build.get("commit") == commit or build.get("source_commit") == commit, build.keys()
    for name, proof_name in (("Pianino_Studio.exe", "pianino-neon.exe"),
                             ("pianino-profile.exe", "pianino-profile.exe")):
        assert files[name] == (native / "bin" / proof_name).read_bytes(), proof_name
    output.mkdir(parents=True)
    payload = output / "verified-inputs"; payload.mkdir()
    aliases = {"Pianino_Studio.exe": "pianino-neon.exe", "bank.bin": "piano.bin"}
    for name, data in files.items():
        (payload / aliases.get(name, name)).write_bytes(data)
    sys.path.insert(0, str(repo / "rust/baseline/tools"))
    from draft_profile_native_receipt import verify as verify_profile
    receipt = native / "window/draft-profile/check.json"
    exe, worker = payload / "pianino-neon.exe", payload / "pianino-profile.exe"
    profile = verify_profile(receipt, exe, worker, commit)
    assert profile["exe_sha256"] == digest(files["Pianino_Studio.exe"])
    assert profile["worker_sha256"] == digest(files["pianino-profile.exe"])
    assert profile["bank_sha256"] == digest(files["bank.bin"])
    sources = source_closure(repo, commit, json.loads(receipt.read_bytes()))
    rebuilt = output / "repacked.zip"
    command = [sys.executable, "-B", str(repo / "rust/baseline/tools/package_portable.py"),
               str(exe), str(payload / "piano.bin"), str(native / "window/window-check.json"),
               commit, str(rebuilt), "--recognition-worker", str(worker),
               "--recognition-proof", str(native / "native-recognition.json")]
    result = subprocess.run(command, capture_output=True, env=dict(os.environ, PYTHONDONTWRITEBYTECODE="1"))
    (output / "packer.stdout.log").write_bytes(result.stdout)
    (output / "packer.stderr.log").write_bytes(result.stderr)
    assert result.returncode == 0, result.stderr.decode("utf-8", errors="replace")[-8000:]
    with ZipFile(rebuilt) as archive:
        assert set(archive.namelist()) == expected
        for name, data in files.items():
            assert archive.read(name) == data, "repacked member differs: " + name
    report = dict(schema="pianino.block-n.portable-readback.v1", passed=True,
                  source_commit=commit,
                  portable=dict(file=original.name, bytes=len(raw), sha256=digest(raw)),
                  members=[dict(file=name, bytes=len(data), sha256=digest(data))
                           for name, data in sorted(files.items())],
                  checked_internal_sha256=len(sums), rebuilt_identical_members=len(files),
                  outer_repacked_zip_identity_claimed=False,
                  draft_profile=profile, source_closure=sources,
                  packer_reexecuted=True, artifact_programs_executed_locally=False,
                  physical_acceptance=False, full_user_corpus=False)
    (output / "readback.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("native", type=Path)
    parser.add_argument("commit")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(json.dumps(verify(args.repo.resolve(), args.native.resolve(), args.commit,
                            args.output.resolve()), ensure_ascii=False))
