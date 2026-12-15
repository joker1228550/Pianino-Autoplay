"""Exercise explicit recovery with the packaged worker in a disposable root."""
from pathlib import Path
import json
import sys

RUST = Path(__file__).resolve().parents[1] / "rust"
sys.path.insert(0, str(RUST / "baseline/tools"))
from profile_plan import (command, digest, fingerprint, require, revision_receipt,
                          settings, snapshot)


def exercise(root):
    exe = root / "Студия B/pianino-profile.exe"
    work = root / "Сбой переноса"
    app, local, target, dest = (work / name for name in ("App", "Local", "Active", "Staged"))
    source = app / "UserData"
    playlist = source / "playlist"
    playlist.mkdir(parents=True)
    local.mkdir()
    song = "0" * 31 + "1"
    score = (RUST / "fixtures/t08-tail.autoplay").read_bytes()
    name = song + ".autoplay"
    (playlist / name).write_bytes(score)
    entry = dict(Id=song, FileName=name, Title="Старая", ContentHash=digest(score))
    data = {
        source / "settings.json": settings("3.18.7", {"GetSongBpmApiKey": "PN_SECRET_SENTINEL"}),
        playlist / "library.json": json.dumps(dict(Version=1, Entries=[entry], LegacyImported=True,
                                                    Repeat="None", Shuffle=False)).encode(),
        playlist / "workspace.json": b'{"Version":1,"Collections":[],"Queue":[]}',
    }
    plan = [exe, app, local, "--plan", target]
    for path, content in data.items():
        path.write_bytes(b"{")
        path.with_suffix(".json.bak").write_bytes(content)
    for path in data:
        command(plan, 3)
        plan.extend(["--recover-json", path.stem])
    preview = command(plan, 0)
    require("PN_SECRET_SENTINEL" not in preview, "Private setting leaked")
    stage = [*plan, "--stage", dest, fingerprint(preview)]
    for path, original in data.items():
        for item, value in ((path, b"{"), (path.with_suffix(".json.bak"), original)):
            item.write_bytes(value + b" ")
            before = snapshot(app)
            command(stage, 3)
            require(snapshot(app) == before and not target.exists() and not dest.exists(),
                    "Failed stage wrote files")
            item.write_bytes(value)
    before = snapshot(app)
    receipt = revision_receipt(command(stage, 0), dest)
    staged = snapshot(dest)
    require("library.pianino.zip" in staged, "Missing recovered library")
    command(stage, 3)
    command([exe, "--check-revision", dest, receipt], 0)
    require(before == snapshot(app) and staged == snapshot(dest) and not target.exists(),
            "Source or revision changed after restart")
    batch = work / "Copies"
    batch.mkdir()
    sha = fingerprint(preview)
    staged = batch / ("pianino-" + sha) / "attempt-00"
    approved = revision_receipt(command([*plan, "--stage-once", batch, sha], 0), staged)
    launch = [exe, "--prepare-session", batch, sha, approved]
    command(launch, 0)
    session = batch / ("Studio-" + approved[:16])
    working = session / "Working"
    index = working / "PianinoStudio/NeonPreview/Music/music.pnlib"
    require(index.is_file() and before == snapshot(app) and not target.exists(), "Session failed")
    saved = index.read_bytes()
    index.write_bytes(saved[:-1])
    damaged = snapshot(batch)
    command(launch, 3)
    require(snapshot(batch) == damaged, "Repaired broken live index")
    index.write_bytes(saved)
    restored = snapshot(batch)
    command(launch, 0)
    require(snapshot(batch) == restored, "Working session changed on reopen")
    print("PORTABLE_RECOVERY_OK indexes=3 stale_rejections=6 verified_revision=" + receipt)


if __name__ == "__main__":
    exercise(Path(sys.argv[1]).resolve())
