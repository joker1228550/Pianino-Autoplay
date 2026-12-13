"""Verify direct migration against a synthetic library written by the pinned .NET probe."""
import json
import os
import sys
import zipfile
from pathlib import Path

from profile_plan import command, digest, fingerprint, native_receipt, require, revision_receipt, settings, snapshot


def run(exe, work):
    profile = work / "profile"
    source = profile / "settings"
    playlist = profile / "playlist"
    target = work / "Rust"
    candidate = work / "Candidate"
    settings_path = source / "settings.json"
    require(not settings_path.exists(), "Unexpected legacy settings file")
    settings_path.write_bytes(settings("3.18.7.0", dict(
        StartHotkey="F2", PauseHotkey="F3", StopHotkey="F4",
        PauseHotkeyMigrationVersion31710="1", GetSongBpmApiKey="PN_SECRET_SENTINEL")))
    before = snapshot(profile)
    args = [exe, profile / "app", profile / "local", "--profile", profile,
            "--settings", source, "--playlist", playlist, "--logs", profile / "logs",
            "--plan", target]
    plan = command(args, 0)
    sha = fingerprint(plan)
    require("tracks=2; collections=2; covers=1; originals=1" in plan, "Incomplete direct proposal")
    require("PN_SECRET_SENTINEL" not in plan, "Private field exposed")
    require(fingerprint(command(args, 0)) == sha, "Nonrepeatable direct plan")
    require(not target.exists() and not candidate.exists(), "Planning wrote files")
    receipt = revision_receipt(command([*args, "--stage", candidate, sha], 0), candidate)
    audit = [exe, "--check-revision", candidate]
    verified = snapshot(candidate)
    command([*audit, receipt], 0)
    command([*audit, "0" * 64], 3)
    require(snapshot(candidate) == verified, "Readback changed candidate")
    # A matching, newly computed hash alone cannot make an invalid schema
    # valid. Test only files inside this disposable synthetic revision.
    marker = candidate / "candidate.manifest"
    original_marker = marker.read_bytes()
    malformed = original_marker.replace(b"file=", b"file=../", 1)
    require(malformed != original_marker, "Missing staged song manifest row")
    marker.write_bytes(malformed)
    command([*audit, digest(malformed)], 3)
    marker.write_bytes(original_marker)
    extra = candidate / "extra-file"
    extra.write_bytes(b"unexpected")
    command([*audit, receipt], 3)
    extra.unlink()
    archive = candidate / "library.pianino.zip"
    original = archive.read_bytes()
    damaged = bytearray(original)
    damaged[-1] ^= 1
    archive.write_bytes(damaged)
    command([*audit, receipt], 3)
    archive.write_bytes(original)
    command([*audit, receipt], 0)
    require(snapshot(profile) == before and not target.exists(), "Migration changed a source or active target")
    archive = candidate / "library.pianino.zip"
    with zipfile.ZipFile(archive) as zip_, zipfile.ZipFile(work / "legacy.zip") as reference:
        disk = json.loads(zip_.read("library.json"))
        legacy = json.loads(reference.read("library.json"))
        index = json.loads((playlist / "library.json").read_text(encoding="utf-8-sig"))
        workspace = json.loads((playlist / "workspace.json").read_text(encoding="utf-8-sig"))
        rows = disk["Songs"]
        require([row["Entry"]["Id"] for row in rows] == [row["Id"] for row in index["Entries"]],
                "Active library IDs/order changed")
        require(disk["Collections"] == [
            {k: row[k] for k in ("Id", "Name", "EntryIds")} for row in workspace["Collections"]
        ], "Collection order or membership changed")
        require(len(disk["Collections"]) == 2 and len(legacy["Collections"]) == 1,
                "The direct path must retain the empty collection lost by the old exporter")
        for a, b in zip(rows, legacy["Songs"]):
            require(a["FileHash"] == b["FileHash"], "Song file hash changed")
            require(a["Entry"]["Title"] == b["Entry"]["Title"], "Title changed")
            require(a["Entry"]["Tags"] == b["Entry"]["Tags"], "Tags changed")
            require(a["Entry"]["IsFavourite"] == b["Entry"]["IsFavourite"], "Favourite changed")
            # .NET serializes absent artwork as null; Rust omits the field.
            # Only null/missing/empty string are equivalent, not invalid types.
            def cover_identity(row):
                value = row.get("CoverHash")
                if value is None or value == "":
                    return None
                require(isinstance(value, str) and len(value) == 64 and
                        all(c in "0123456789abcdef" for c in value), "Invalid cover hash")
                return value
            require(cover_identity(a) == cover_identity(b), "Cover hash changed")
            require(type(a["OriginalIncluded"]) is bool and type(b["OriginalIncluded"]) is bool
                    and a["OriginalIncluded"] == b["OriginalIncluded"], "Original attachment changed")
        require(set(zip_.namelist()) == set(reference.namelist()), "Attachment membership changed")
        require(len(zip_.namelist()) == len(set(zip_.namelist())), "Duplicate ZIP member")
        for name in zip_.namelist():
            if name != "library.json":
                require(zip_.read(name) == reference.read(name), "Attachment bytes changed")
    native = work / "Native"
    staged = snapshot(candidate)
    native_hash = native_receipt(command([exe, "--materialize-library", candidate, receipt, native], 0), native)
    require(snapshot(candidate) == staged and snapshot(profile) == before and not target.exists(),
            "Materialization changed source or active profile")
    require((native / "Music/music.pnlib").read_bytes().startswith(b"PNMUSIC5"), "Not native index")
    command([exe, "--materialize-library", candidate, receipt, native], 3)
    native_snapshot = snapshot(native)
    moved = work / "Native-moved"
    native.rename(moved)
    command([exe, "--check-native", moved, native_hash], 0)
    require(snapshot(moved) == native_snapshot, "Native readback changed files")
    command([exe, "--check-native", moved, "0" * 64], 3)
    attachments = list((moved / "Music").glob("pn-import-*/*.image"))
    require(len(attachments) == 1, "Native cover missing")
    original = attachments[0].read_bytes()
    damaged = bytearray(original)
    damaged[-1] ^= 1
    attachments[0].write_bytes(damaged)
    command([exe, "--check-native", moved, native_hash], 3)
    attachments[0].write_bytes(original)
    command([exe, "--check-native", moved, native_hash], 0)
    return {"schema": "pianino.profile-disk-proof.v1", "commit": os.environ.get("GITHUB_SHA"),
            "plan_sha256": sha, "archive_sha256": digest(archive.read_bytes()),
            "revision_sha256": receipt, "readback": True, "tamper_refused": True,
            "native_sha256": native_hash, "native_relocated": True, "native_tamper_refused": True,
            "songs": 2, "collections": 2, "empty_collections": 1, "covers": 1, "originals": 1,
            "source_unchanged": True, "active_unchanged": True, "activated": False, "passed": True}


if __name__ == "__main__":
    exe, work, output = (Path(p).resolve() for p in sys.argv[1:])
    proof = run(exe, work)
    with output.open("x", encoding="utf-8") as file:
        json.dump(proof, file, ensure_ascii=False, indent=2)
        file.write("\n")
    print("M1_PROFILE_DISK_PASS 2 songs, 2 collections, exact attachments, unchanged source")
