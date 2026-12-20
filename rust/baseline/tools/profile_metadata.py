"""Compare metadata migration with an isolated fixture written by the pinned .NET store."""
import json
import os
import sys
import zipfile
from pathlib import Path

from profile_plan import command, digest, fingerprint, require, settings, snapshot


def run(exe, work):
    profile = work / "profile-meta"
    source = profile / "settings"
    playlist = profile / "playlist"
    target = work / "Rust-meta"
    candidate = work / "Candidate-meta"
    expected = json.loads((work / "metadata-reference.json").read_text(encoding="utf-8"))
    (source / "settings.json").write_bytes(settings("3.18.7.0", {}))
    before = snapshot(profile)
    args = [exe, profile / "app", profile / "local", "--profile", profile,
            "--settings", source, "--playlist", playlist, "--logs", profile / "logs",
            "--plan", target]
    plan = command(args, 0)
    sha = fingerprint(plan)
    require("tracks=2; collections=2; covers=2; originals=1" in plan, "Missing metadata attachment")
    require("fallback=1; automatic=1" in plan, "Wrong metadata resolution")
    require(fingerprint(command(args, 0)) == sha, "Nonrepeatable metadata plan")
    command([*args, "--stage", candidate, sha], 0)
    require(snapshot(profile) == before and not target.exists(), "Source or active target modified")
    archive = candidate / "library.pianino.zip"
    with zipfile.ZipFile(archive) as z:
        rows = json.loads(z.read("library.json"))["Songs"]
        require(len(rows) == len(expected["Rows"]), "Wrong row count")
        for row, old in zip(rows, expected["Rows"]):
            require(row["Entry"]["Id"] == old["Id"], "Row identity changed")
            for field in ("Title", "CoverHash", "UserCover", "UserTitle"):
                require(row.get(field) == old[field], "Metadata differs: " + field)
            require(digest(z.read("covers/" + old["Id"] + ".image")) == old["CoverHash"],
                    "Cover bytes differ")
    # A missing automatic page image is optional. Another profile's cache must
    # still never supply it, and the old proposal must no longer be usable.
    cover_dir = profile / "app" / "Cache" / "profiles" / expected["Scope"] / "covers"
    covers = sorted(cover_dir.glob("auto-*.image"))
    require(len(covers) == 1, "Missing or ambiguous .NET automatic cache fixture")
    wrong = cover_dir.parent.parent / "wrong-scope" / "covers"
    wrong.mkdir(parents=True)
    for cover in covers:
        cover.rename(wrong / cover.name)
    missing_before = snapshot(profile)
    missing = command(args, 0)
    missing_sha = fingerprint(missing)
    require(missing_sha != sha, "Missing automatic cache did not invalidate the proposal")
    require("tracks=2; collections=2; covers=1; originals=1" in missing and
            "fallback=1; automatic=0" in missing and "OPTIONAL-AUTO-CACHE-1 " in missing,
            "Automatic absence was not explicit or another scope was reused")
    rejected = work / "Rejected-stale-meta"
    command([*args, "--stage", rejected, sha], 3)
    require(not rejected.exists(), "Stale metadata proposal created a candidate")
    absent_candidate = work / "Candidate-meta-missing-auto"
    command([*args, "--stage", absent_candidate, missing_sha], 0)
    absent_archive = absent_candidate / "library.pianino.zip"
    automatic = [row for row in expected["Rows"] if not row["UserCover"]]
    require(len(automatic) == 1, "Ambiguous automatic fixture")
    absent_entry = "covers/" + automatic[0]["Id"] + ".image"
    with zipfile.ZipFile(archive) as original, zipfile.ZipFile(absent_archive) as current:
        require(set(current.namelist()) == set(original.namelist()) - {absent_entry},
                "Optional image absence changed unrelated attachments")
        for name in current.namelist():
            if name != "library.json":
                require(current.read(name) == original.read(name), "Changed attachment: " + name)
        rows = json.loads(current.read("library.json"))["Songs"]
        require(len(rows) == len(expected["Rows"]), "Optional image absence lost music")
        for row, old in zip(rows, expected["Rows"]):
            require(row["Entry"]["Id"] == old["Id"], "Optional image absence changed identity")
            for field in ("Title", "UserCover", "UserTitle"):
                require(row.get(field) == old[field], "Optional image absence changed " + field)
            require(row.get("CoverHash") == (old["CoverHash"] if old["UserCover"] else None),
                    "Missing automatic image was silently substituted")
    require(snapshot(profile) == missing_before and not target.exists(),
            "Planning or staging changed the source or activated the profile")

    # Missing manual artwork and corrupt images remain required refusals.
    manual_rows = [row for row in expected["Rows"] if row["UserCover"]]
    require(len(manual_rows) == 1, "Ambiguous .NET manual artwork fixture")
    metadata_root = source / "workspace" / "metadata"
    manual = []
    for record_path in metadata_root.glob("*.json"):
        record = json.loads(record_path.read_text(encoding="utf-8-sig"))
        name = record.get("UserCoverFile")
        if record.get("UserTitle") == manual_rows[0]["Title"] and name:
            require(Path(name).name == name, "Unexpected manual fixture binding")
            manual.append(metadata_root / "covers" / name)
    require(len(manual) == 1 and digest(manual[0].read_bytes()) == manual_rows[0]["CoverHash"],
            "Missing or ambiguous active .NET manual artwork binding")
    saved_manual = work / "manual-cover-held.image"
    manual[0].rename(saved_manual)
    fault_before = snapshot(profile)
    try:
        blocked = command(args, 3)
        require("Библиотека:" in blocked and snapshot(profile) == fault_before,
                "Missing manual artwork was accepted or changed the source")
    finally:
        saved_manual.rename(manual[0])
    corrupt_checks = 0
    for path in (cover_dir / covers[0].name, manual[0]):
        original_bytes = path.read_bytes() if path.exists() else None
        path.write_bytes(b"corrupt image")
        fault_before = snapshot(profile)
        try:
            blocked = command(args, 3)
            require("Библиотека:" in blocked and snapshot(profile) == fault_before,
                    "Corrupt artwork was accepted or changed the source")
            corrupt_checks += 1
        finally:
            if original_bytes is None:
                path.unlink()
            else:
                path.write_bytes(original_bytes)
    return {"schema": "pianino.profile-metadata-proof.v2", "commit": os.environ.get("GITHUB_SHA"),
            "cache_scope": expected["Scope"], "archive_sha256": digest(archive.read_bytes()),
            "rows": 2, "fallback": 1, "automatic": 1, "wrong_scope_not_reused": True,
            "optional_auto_absence_staged": True, "stale_proposal_rejected": True,
            "missing_auto_archive_sha256": digest(absent_archive.read_bytes()),
            "manual_absence_rejected": True, "corrupt_image_refusals": corrupt_checks,
            "source_unchanged_before_fault": True, "activated": False, "passed": True}


if __name__ == "__main__":
    exe, work, output = (Path(p).resolve() for p in sys.argv[1:])
    proof = run(exe, work)
    with output.open("x", encoding="utf-8") as file:
        json.dump(proof, file, ensure_ascii=False, indent=2)
        file.write("\n")
    print("M1_PROFILE_METADATA_PASS optional automatic cache, legacy manual cover, strict image refusals")
