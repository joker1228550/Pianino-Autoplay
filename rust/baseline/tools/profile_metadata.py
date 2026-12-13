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
    # Move only the automatic image to another scope in this synthetic tree.
    cover_dir = profile / "app" / "Cache" / "profiles" / expected["Scope"] / "covers"
    covers = sorted(cover_dir.glob("auto-*.image"))
    require(bool(covers), "Missing .NET cache scope")
    wrong = cover_dir.parent.parent / "wrong-scope" / "covers"
    wrong.mkdir(parents=True)
    for cover in covers:
        cover.rename(wrong / cover.name)
    blocked = command(args, 3)
    require("Библиотека:" in blocked and not target.exists(), "Wrong cache scope accepted")
    rejected = work / "Rejected-meta"
    command([*args, "--stage", rejected, sha], 3)
    require(not rejected.exists(), "Blocked candidate created")
    return {"schema": "pianino.profile-metadata-proof.v1", "commit": os.environ.get("GITHUB_SHA"),
            "cache_scope": expected["Scope"], "archive_sha256": digest(archive.read_bytes()),
            "rows": 2, "fallback": 1, "automatic": 1, "wrong_scope_rejected": True,
            "source_unchanged_before_fault": True, "activated": False, "passed": True}


if __name__ == "__main__":
    exe, work, output = (Path(p).resolve() for p in sys.argv[1:])
    proof = run(exe, work)
    with output.open("x", encoding="utf-8") as file:
        json.dump(proof, file, ensure_ascii=False, indent=2)
        file.write("\n")
    print("M1_PROFILE_METADATA_PASS automatic cache, legacy cover, wrong-scope refusal")
