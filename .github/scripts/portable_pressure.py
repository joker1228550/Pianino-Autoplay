"""ENOSPC followed by explicit cleanup and verified retry in a new small VHDX."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "rust/scripts"))
from check_performance_import import MAIN, BACKUP, entry, encoded

MIB = 1 << 20


def check(condition):
    if not condition:
        raise ValueError("Unexpected storage behavior")


def exercise(root, drive):
    check(os.environ.get("PN_RUNNER_ENVIRONMENT") == "github-hosted" and
          drive.is_absolute() and drive.parent == drive and
          96*MIB <= shutil.disk_usage(drive).total <= 128*MIB)
    work = drive / "Пианино"
    work.mkdir()
    exe = root / "Студия B/pianino-profile.exe"

    def run(*args, ok=True):
        p = subprocess.run([exe, *args], timeout=60, capture_output=True, encoding="utf-8")
        if p.returncode != (0 if ok else 3):
            raise ValueError((p.returncode, p.stdout, p.stderr))
        return dict(line.split("=", 1) for line in p.stdout.splitlines() if "=" in line)

    app = work / "App"
    history = app / "UserData"
    songs = history / "playlist"
    songs.mkdir(parents=True)
    song = songs / "original.mid"
    song.write_bytes(b"keep unchanged")
    snapshot = encoded([entry(1)], [entry(1)]).ljust(6*MIB, b" ")
    (history / MAIN).write_bytes(snapshot)
    frame = "pianino-cache-scope-1\n" + "".join(
        f"{len(k)}:{k}" for k in ("APP:USERDATA", "APP:USERDATA/PLAYLIST"))
    scope = hashlib.sha256(frame.encode()).hexdigest()[:32]
    pages = app / "Cache/profiles" / scope / "catalog"
    pages.mkdir(parents=True)
    (pages / ".pianino-cache.lock").touch()
    keep = pages / "unknown.txt"
    keep.write_bytes(b"private")
    for page in range(1, 33):
        url = f"https://onlinesequencer.net/sequences?search=fixture&sort=1&date=1&type=1&page={page}"
        data = dict(Version=1, QueryUrl=url, SavedUtcTicks=1,
                    Page=dict(Page=page, HasMore=False, Items=[]))
        path = pages / (hashlib.sha256(url.encode()).hexdigest() + ".page.json")
        path.write_bytes(json.dumps(data).encode().ljust(MIB//2, b" "))
    plan = run("--plan-cache-cleanup", app, "pages")
    check(plan["eligible.files"] == "32")
    free = shutil.disk_usage(work).free
    check(40*MIB < free <= 128*MIB)
    with (work / "reserved.bin").open("xb") as f:
        f.write(b"\x5a" * (free - 8*MIB))
        f.flush()
        os.fsync(f.fileno())
    before = shutil.disk_usage(work).free
    check(6*MIB < before < 10*MIB)
    target = work / "Проверено"
    run("--import-performance", history, target, ok=False)
    check(not target.exists() and (history / MAIN).read_bytes() == snapshot)
    limited = shutil.disk_usage(work).free
    # A failed second write used to strand the whole first file here.
    check(limited >= before - 128*1024 and not list(work.glob(".pianino-performance-*")))
    result = run("--apply-cache-cleanup", app, "pages", plan["plan.sha256"], "-")
    check(result["removed.files"] == "32" and result["removed.logical-bytes"] == str(16*MIB)
          and result["errors.files"] == result["skipped.changed-or-in-use"] == "0")
    after = shutil.disk_usage(work).free
    check(after >= 12*MIB)
    run("--import-performance", history, target)
    check((target / MAIN).read_bytes() == (target / BACKUP).read_bytes() == snapshot)
    check((history / MAIN).read_bytes() == snapshot and song.read_bytes() == b"keep unchanged"
          and keep.read_bytes() == b"private")
    print("PORTABLE_ENOSPC_PASS", before, limited, after, result)


if __name__ == "__main__":
    exercise(Path(sys.argv[1]), Path(sys.argv[2]))
