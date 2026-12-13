"""Isolated direct migration of the original 128 stock scores, followed by Rust import/reopen.

The musical bytes come from a pinned archive. Legacy profile fields and IDs
are synthetic test data, not a claim that this is a real user's profile.
"""
import csv
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

from profile_plan import digest, fingerprint, native_receipt, require, revision_receipt, settings, snapshot, verify_native_map, verify_settings_review

RUST = Path(__file__).resolve().parents[2]
ARCHIVES = {
    "97111719f7c29e8f6d9d6c4f9dd4e34ca0979df6f800d22a09095d0f35694220":
        "Pianino_Studio_3.16.3_Keyboard/App/playlist/",
    "3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5":
        "Pianino_Studio_3.18.7_Neon/App/playlist/",
}


def corpus(archive):
    sha = digest(archive.read_bytes())
    require(sha in ARCHIVES, "Expected the exact pinned stock archive")
    with (RUST / "progress/M1-sheets/catalog.csv").open(encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    expected = {row["sha256"]: row for row in rows}
    require(len(rows) == len(expected) == 128, "Unexpected reference catalog")
    sources = {}
    size = 0
    with zipfile.ZipFile(archive) as z:
        for member in z.infolist():
            if member.is_dir() or not member.filename.startswith(ARCHIVES[sha]):
                continue
            name = member.filename[len(ARCHIVES[sha]):]
            require("/" not in name and "\\" not in name and name.endswith(".txt"),
                    "Unexpected stock member")
            require(0 < member.file_size <= 16 * 1024 * 1024, "Stock member exceeds limit")
            size += member.file_size
            require(size <= 64 * 1024 * 1024, "Stock corpus exceeds input budget")
            data = z.read(member)
            key = digest(data)
            require(key in expected and key not in sources, "Stock score differs from 3.18.7 catalog")
            sources[key] = data
    require(set(sources) == set(expected), "Incomplete stock corpus")
    return sha, rows, sources, size


def run_cli(args, code):
    result = subprocess.run([str(arg) for arg in args], capture_output=True,
                            encoding="utf-8", errors="strict", timeout=120)
    require(result.returncode == code,
            f"Profile CLI exit {result.returncode}, expected {code}: {result.stderr[-500:]}")
    return result.stdout


def make_fixture(work, rows, sources):
    app = work / "App"
    profile = app / "UserData"
    playlist = profile / "playlist"
    playlist.mkdir(parents=True)
    local = work / "Local"
    local.mkdir()
    (profile / "settings.json").write_bytes(settings("3.18.7.0", {
        "GetSongBpmApiKey": "PN_CORPUS_SECRET", "StartHotkey": "F2",
        "PauseHotkey": "F3", "StopHotkey": "F4", "PauseHotkeyMigrationVersion31710": "1",
    }))
    # Reverse catalog order; sorting by file name/hash would be incorrect.
    entries = []
    for row in reversed(rows):
        key = row["sha256"]
        ident = key[:32]
        name = ident + ".autoplay"
        (playlist / name).write_bytes(sources[key])
        entries.append({
            "Id": ident, "FileName": name, "Title": "Этюд №" + row["id"],
            "ContentHash": key, "Tags": ["Концерт", "Полночь"],
            "IsFavourite": int(row["id"]) % 2 == 0,
            "VerifiedInGame": False, "TitleIsCustom": True,
        })
    require(len({entry["Id"] for entry in entries}) == 128, "Duplicate fixture ID")
    ids = [entry["Id"] for entry in entries]
    groups = [
        {"Id": "1" * 32, "Name": "Репетиция", "EntryIds": ids[::-1]},
        {"Id": "2" * 32, "Name": "Сцена", "EntryIds": ids[1::2]},
        {"Id": "3" * 32, "Name": "Пауза", "EntryIds": []},
    ]
    (playlist / "library.json").write_text(json.dumps({
        "Version": 1, "LegacyImported": True, "Repeat": "All", "Shuffle": False,
        "Entries": entries, "Trash": [],
    }, ensure_ascii=False), encoding="utf-8")
    (playlist / "workspace.json").write_text(json.dumps({
        "Version": 1, "Collections": groups,
    }, ensure_ascii=False), encoding="utf-8")
    (playlist / "catalog-download-queue.json").write_text("PN_CORPUS_ACTIVE_JOB", encoding="utf-8")
    return app, local, profile, entries, groups


def inspect(candidate, rows, sources, entries, groups):
    expected = {row["sha256"]: int(row["attacks"]) for row in rows}
    path = candidate / "library.pianino.zip"
    with zipfile.ZipFile(path) as z:
        manifest = json.loads(z.read("library.json"))
        require(manifest["Version"] == 1 and manifest["Collections"] == groups,
                "Collection ID, membership or order changed")
        names = {"library.json"}
        notes = 0
        for track, entry in zip(manifest["Songs"], entries, strict=True):
            saved = track["Entry"]
            for key in ("Id", "FileName", "Title", "ContentHash", "Tags", "IsFavourite", "TitleIsCustom"):
                require(saved[key] == entry[key], "Library metadata changed: " + key)
            key = entry["ContentHash"]
            require(track["FileHash"] == key and saved["Notes"] == expected[key],
                    "Stock hash or attack count changed")
            require(not track["OriginalIncluded"] and not track.get("CoverHash"),
                    "Unexpected attachment")
            name = "songs/" + entry["FileName"]
            require(z.read(name) == sources[key], "Archive score bytes changed")
            require((candidate / "songs" / (key + ".autoplay")).read_bytes() == sources[key],
                    "Staged score bytes changed")
            names.add(name)
            notes += saved["Notes"]
        require(set(z.namelist()) == names and len(z.namelist()) == len(names) == 129,
                "ZIP member set differs")
        text = z.read("library.json").decode("utf-8")
        require("PN_CORPUS" not in text and "Source" not in text and "Queue" not in text,
                "Unexpected private or active fields")
    require(len(list((candidate / "songs").iterdir())) == 128, "Unexpected staged song count")
    require(notes == sum(expected.values()), "Incomplete attack count")
    return path, notes


def run(archive, exe):
    archive_sha, rows, sources, size = corpus(archive)
    with tempfile.TemporaryDirectory(prefix="pn-migration-corpus-") as folder:
        work = Path(folder).resolve()
        app, local, profile, entries, groups = make_fixture(work, rows, sources)
        target = work / "Active"
        candidate = work / "Candidate"
        before = snapshot(app)
        args = [exe, app, local, "--plan", target]
        plan = run_cli(args, 0)
        sha = fingerprint(plan)
        require("tracks=128; collections=3; covers=0; originals=0" in plan,
                "Incomplete stock migration proposal")
        require(fingerprint(run_cli(args, 0)) == sha, "Nonrepeatable stock plan")
        require(not target.exists() and not candidate.exists() and snapshot(app) == before,
                "Plan wrote to source or destination")
        receipt = revision_receipt(run_cli([*args, "--stage", candidate, sha], 0), candidate)
        require(snapshot(app) == before and not target.exists(), "Staging changed source or active target")
        path, notes = inspect(candidate, rows, sources, entries, groups)
        archive_hash = digest(path.read_bytes())
        # An explicit restore in a second isolated Rust library must not use
        # the legacy song files, even as a fallback.
        app.rename(work / "Unavailable")
        staged = snapshot(candidate)
        run_cli([exe, "--check-revision", candidate, receipt], 0)
        require(snapshot(candidate) == staged, "Independent verification changed candidate")
        native = work / "Native"
        native_hash = native_receipt(
            run_cli([exe, "--materialize-library", candidate, receipt, native], 0), native)
        require(snapshot(candidate) == staged and not target.exists(), "Native materialization changed candidate")
        mapping = verify_native_map(native, candidate, receipt)
        preferences, fields = verify_settings_review(native, candidate, "All", False)
        require(fields["GetSongBpmApiKey"] == "excluded-secret", "Secret not classified")
        require(mapping["mapped_songs"] == 128 and mapping["mapped_collections"] == 3 and
                mapping["deferred_hashes"] == 0, "Incomplete stock ID map")
        native_snapshot = snapshot(native)
        moved = work / "Native-moved"
        native.rename(moved)
        run_cli([exe, "--check-native", moved, native_hash], 0)
        require(snapshot(moved) == native_snapshot, "Native readback changed files")
        require(verify_native_map(moved, candidate, receipt) == mapping, "Relocated map changed")
        require(verify_settings_review(moved, candidate, "All", False)[0] == preferences,
                "Relocated settings changed")
        env = dict(os.environ, PIANINO_INTEROP_DIR=str(work), PIANINO_INTEROP_PHASE="corpus")
        rust = subprocess.run(
            ["cargo", "test", "--release", "--frozen", "-p", "pianino-neon", "--bin",
             "pianino-neon", "--", "--exact", "bundle::attachments::interop::legacy_exchange",
             "--ignored", "--nocapture"],
            cwd=RUST, env=env, capture_output=True, encoding="utf-8", errors="replace", timeout=120,
        )
        print(rust.stdout, end="")
        require(rust.returncode == 0 and "CORPUS_RESTORE_OK tracks=128 collections=3 repeated=128" in rust.stdout,
                "Rust restore/reopen failed: " + rust.stderr[-500:])
        require(digest(path.read_bytes()) == archive_hash and not target.exists(),
                "Restore changed the candidate or active destination")
        require(digest(archive.read_bytes()) == archive_sha, "Reference archive changed")
        return {
            "schema": "pianino.profile-corpus-proof.v1", "commit": os.environ.get("GITHUB_SHA"),
            **mapping, **preferences,
            "source_archive_sha256": archive_sha, "plan_sha256": sha,
            "candidate_sha256": archive_hash, "revision_sha256": receipt,
            "native_sha256": native_hash, "native_relocated": True,
            "readback_without_source": True, "songs": 128, "source_bytes": size, "attacks": notes,
            "collections": 3, "empty_collections": 1, "reopened": 2, "repeated": 128,
            "source_unchanged": True, "active_unchanged": True, "activated": False,
            "synthetic_profile": True, "passed": True,
        }


if __name__ == "__main__":
    archive, exe, output = (Path(p).resolve() for p in sys.argv[1:])
    proof = run(archive, exe)
    with output.open("x", encoding="utf-8") as f:
        json.dump(proof, f, ensure_ascii=False, indent=2)
        f.write("\n")
    print("M1_PROFILE_CORPUS_PASS 128 stock scores, three ordered collections, restore/reopen")
