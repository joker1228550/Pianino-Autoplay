"""Run only against an isolated, synthetic legacy portable tree on Windows CI."""
import json
from pathlib import Path
import subprocess
import sys
import time

REPO = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(REPO / "Release3187"), str(REPO / "rust/baseline/tools")]
from portable_check import stage
from profile_plan import command, digest, require, snapshot


def fields(text):
    return dict(line.split("=", 1) for line in text.splitlines() if "=" in line)


def fixture(app):
    scope = digest(b"pianino-cache-scope-1\n12:APP:USERDATA21:APP:USERDATA/PLAYLIST")[:32]
    folder = app / "Cache/profiles" / scope / "catalog"
    folder.mkdir(parents=True)
    (folder / ".pianino-cache.lock").touch()
    sizes = {}
    for i in range(1, 769):
        query = f"https://onlinesequencer.net/sequences?search=test&sort=1&date=1&type=1&page={i}"
        data = json.dumps(dict(Version=1, QueryUrl=query, SavedUtcTicks=1,
                               Page=dict(Page=i, HasMore=False, Items=[]))).encode() + b" " * 16384
        path = folder / (digest(query.encode()) + ".page.json")
        sizes[path] = path.write_bytes(data)
    for rel in ["playlist/keep.mid", "workspace/song-recognition/checkpoint.json",
                "diagnostics/game-audio/record.wav", "exports/song.pianino"]:
        path = app / "UserData" / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"protected")
    (folder / "view.json").write_bytes(b"private")
    return sizes


def exercise(worker, root, mode):
    app = root / mode
    sizes = fixture(app)
    user = app / "UserData"
    before = snapshot(user)
    first, *_, last = sorted(sizes)
    stop = root / (mode + ".stop")
    plan = [worker, "--plan-cache-cleanup", app, "pages"]
    apply = [worker, "--apply-cache-cleanup", app, "pages"]
    proposal = fields(command(plan, 0))
    require(int(proposal["eligible.files"]) == len(sizes), "Unrecognized fixture")
    receipt = proposal["plan.sha256"]
    args = [*apply, receipt, stop]
    with (user / "exports/song.pianino").open("ab") as output, \
            (user / "diagnostics/game-audio/record.wav").open("rb") as recording:
        with subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                              encoding="utf-8") as process:
            try:
                deadline = time.monotonic() + 25
                while first.exists() and process.poll() is None and time.monotonic() < deadline:
                    time.sleep(0.001)
                require(not first.exists() and last.exists() and process.poll() is None,
                        "Did not observe a partial deletion")
                if mode == "cancel":
                    stop.touch()
                elif mode == "interrupt":
                    process.kill()
                output.write(b"-complete")
                output.flush()
                with last.open("rb") as held:
                    stdout, err = process.communicate(timeout=30)
                    require(len(held.read()) == sizes[last], "Open cache entry replaced")
                require(recording.read() == b"protected", "Recording changed")
            finally:
                if process.poll() is None:
                    process.kill()
                    process.wait(timeout=10)
    remaining = [p for p in sizes if p.exists()]
    removed = len(sizes) - len(remaining)
    require(removed > 0 and remaining, "No partial result")
    if mode == "interrupt":
        require(process.returncode != 0, "Worker ended normally")
    else:
        result = fields(stdout)
        require(process.returncode == 0 and not err and result["errors.files"] == "0"
                and int(result["removed.files"]) == removed
                and int(result["removed.logical-bytes"]) == sum(sizes[p] for p in sizes if not p.exists())
                and result["preflight.complete"] == "true", "Incorrect result accounting")
        if mode == "cancel":
            require(result["cancelled"] == "true" and int(result["remaining.files"]) == len(remaining),
                    "Missed cancellation")
        else:
            require(result["skipped.changed-or-in-use"] == "1" and remaining == [last]
                    and result["cancelled"] == "false", "Busy page not reported")
    command([*apply, receipt, "-"], 3)
    require(remaining == [p for p in sizes if p.exists()], "Stale plan removed files")
    retry = fields(command(plan, 0))
    require(int(retry["eligible.files"]) == len(remaining), "Wrong new plan")
    done = fields(command([*apply, retry["plan.sha256"], "-"], 0))
    require(int(done["removed.files"]) == len(remaining) and done["errors.files"] == "0"
            and not any(p.exists() for p in sizes), "Incomplete retry")
    export = user / "exports/song.pianino"
    key = str(export.relative_to(user))
    after = snapshot(user)
    before.pop(key)
    after.pop(key)
    require(export.read_bytes() == b"protected-complete" and (first.parent / "view.json").read_bytes() == b"private"
            and before == after, "Protected files changed")
    print("CACHE_RESUME_OK", mode, "removed", removed, "retry", len(remaining))


if __name__ == "__main__":
    root = Path(sys.argv[1]).resolve()
    folder = root / "worker"
    stage(root / "candidate", folder, sys.argv[2], sys.argv[3])
    for action in ("cancel", "interrupt", "locked"):
        exercise(folder / "pianino-profile.exe", root, action)
