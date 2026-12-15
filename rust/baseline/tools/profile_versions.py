"""Exercise eight synthetic settings profiles against one .NET 3.18.7 disk library.

Usage: profile_versions.py EXE WORK [PROFILE_PLAN_JSON] [OUTPUT_JSON]
WORK is the temporary interop directory populated by LegacyProbe, never a user profile.
"""
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile
import zipfile

from profile_disk import switch_report
from profile_plan import (
    PINS, command, digest, fingerprint, keys_from, native_receipt, native_shortcuts,
    require, revision_receipt, settings, snapshot, verify_native_map, verify_settings_review,
)

RELEASES = [f"3.18.{n}.0" for n in range(4, 8)]
KEYS = [[113, 114, 115], [117, 115, 114]]
TRANSPORT = ["StartHotkey", "PauseHotkey", "StopHotkey"]


def check_reference(plan, live):
    require(plan["passed"] is True and plan["resolver"] == "pinned .NET Framework" and
            plan["source_unchanged"] is True and plan["real_user_profiles"] is False and
            plan["activated"] is False and re.fullmatch("[a-f0-9]{64}", plan["probe_sha256"]),
            "Expected successful .NET profile evidence")
    if live:
        require(plan["schema"] == "pianino.profile-plan-proof.v1" and
                plan["commit"] == os.environ.get("GITHUB_SHA") and plan["source_pins"] == PINS and
                [s["release"] for s in plan["sources"]] == RELEASES and
                all(re.fullmatch("[a-f0-9]{64}", s[k]) for s in plan["sources"]
                    for k in ("tree_sha256", "playlist_library_sha256")),
                "Wrong commit or source pins")
        rows = {(r["release"], r["variant"]): r for r in plan["profiles"]}
        require(len(rows) == len(plan["profiles"]) == 8, "Missing or repeated profile")
        for release in RELEASES:
            for variant, keys in enumerate(KEYS):
                row = rows[release, variant]
                require(row["legacy_keys"] == keys and
                        row["proposal_sha256"] == digest(native_shortcuts(keys)) and
                        all(row[k] is True for k in ("already", "conflict", "unchanged")),
                        "Unexpected .NET key result or missing controls")
    else:
        require(plan["schema"] == "pianino.profile-plan-evidence.v1" and
                plan["releases"] == RELEASES and plan["profiles"] == 8 and
                plan["variants"] == [{"keys": k, "matches": 4,
                                      "proposal_sha256": digest(native_shortcuts(k))} for k in KEYS],
                "Wrong recorded .NET key evidence")


def make_source(exe, seed, case, release, variant, keys):
    root = case / "Old"
    app, local = root / "App", root / "Local"
    app.mkdir(parents=True)
    local.mkdir()
    args = [exe, app, local]
    if variant == 0:
        (app / "portable.mode").touch()
        source = app / "UserData"
        playlist = source / "playlist"
    else:
        source, playlist = root / "S", root / "Q"
        (root / "P").mkdir()
        (root / "L").mkdir()
        args.extend(["--profile", root / "P", "--settings", source,
                     "--playlist", playlist, "--logs", root / "L"])
    # Never reuse earlier profile_disk.py settings or modify the .NET writer's files.
    shutil.copytree(seed / "settings", source, ignore=shutil.ignore_patterns("settings.json"))
    shutil.copytree(seed / "playlist", playlist)
    values = dict(zip(TRANSPORT, [f"F{k - 111}" for k in keys]))
    values.update(PauseHotkeyMigrationVersion31710="1", SingleKeyHoldMs="35",
                  KeyboardMode="ReliableInput", GetSongBpmApiKey="PN_SECRET_SENTINEL",
                  LastSongSource="PN_PRIVATE_SOURCE", PN_UNKNOWN_FIELD="PN_PRIVATE_UNKNOWN")
    (source / "settings.json").write_bytes(settings(release, values))
    return root, playlist, [*args, "--plan", case / "Active"]


def check_library(candidate, playlist, legacy_zip):
    index = json.loads((playlist / "library.json").read_text(encoding="utf-8-sig"))
    groups = json.loads((playlist / "workspace.json").read_text(encoding="utf-8-sig"))["Collections"]
    with zipfile.ZipFile(candidate / "library.pianino.zip") as new, zipfile.ZipFile(legacy_zip) as old:
        doc = json.loads(new.read("library.json"))
        legacy = json.loads(old.read("library.json"))
        require(len(doc["Songs"]) == len(legacy["Songs"]) == 2 and
                [s["Entry"]["Id"] for s in doc["Songs"]] == [s["Id"] for s in index["Entries"]],
                "Active track count, IDs or order changed")
        require(doc["Collections"] == [{k: g[k] for k in ("Id", "Name", "EntryIds")} for g in groups]
                and len(groups) == 2 and sum(not g["EntryIds"] for g in groups) == 1
                and len(legacy["Collections"]) == 1, "Collection order, empty group or links lost")
        for a, b in zip(doc["Songs"], legacy["Songs"]):
            score = playlist / (a["Entry"]["Id"] + ".autoplay")
            require(a["FileHash"] == b["FileHash"] == digest(score.read_bytes()) and
                    all(a["Entry"][k] == b["Entry"][k] for k in ("Title", "Tags", "IsFavourite")) and
                    a["OriginalIncluded"] is b["OriginalIncluded"] and
                    (a.get("CoverHash") or None) == (b.get("CoverHash") or None),
                    "Song, metadata or attachment association differs")
        names = new.namelist()
        require(sorted(names) == sorted(old.namelist()) and len(names) == len(set(names)),
                "Archive membership differs")
        media = []
        for name in names:
            if name != "library.json":
                data = old.read(name)
                require(data == new.read(name), "Attachment bytes changed")
                media.append(digest(data))
        require(len(media) == 4, "Expected two scores, one cover and one original MIDI")
        return sorted(media)


def check_first_start(exe, case, lab, native, native_hash, media):
    tag = "rev-a:" + native_hash
    head = switch_report(command([exe, "--switch-lab", lab, "rev-a", native_hash, "0" * 64], 0),
                         1, tag, "-")
    out = case / "Fresh"
    prepare = [exe, "--prepare-selected-start", lab]
    report = command([*prepare, head, out], 0)
    marker = (out / "first-start.manifest").read_bytes()
    receipt = digest(marker)
    require("Первый запуск SHA-256: " + receipt in report and
            "selection=" + head in marker.decode() and
            "native.sha256=" + native_hash in marker.decode(), "First-start origin differs")
    command([exe, "--check-first-start", out, receipt], 0)
    profile = out / "PianinoStudio/NeonPreview"
    require({p: v[0] for p, v in snapshot(profile).items()} ==
            {p: v[0] for p, v in snapshot(native).items() if p != "native.manifest"},
            "First-start contents differ")
    files = []
    for pattern, count in (("*.autoplay", 2), ("*.image", 1), ("original-*.mid", 1)):
        paths = list((profile / "Music").glob("pn-import-*/" + pattern))
        require(len(paths) == count, "Unexpected native music file count")
        files.extend(digest(p.read_bytes()) for p in paths)
    require(sorted(files) == media, "Native music differs from the .NET archive")
    # Rollback changes only the isolated selection. Keep edits made after first start.
    (profile / "after-start.txt").write_bytes(b"keep")
    working = snapshot(out)
    back = switch_report(command([exe, "--rollback-lab", lab, head], 0), 2, "-", tag)
    require(switch_report(command([exe, "--switch-status", lab, back], 0), 2, "-", tag) == back,
            "Rollback did not persist")
    for stale in (head, back):
        command([*prepare, stale, case / "Rejected"], 3)
    require(not (case / "Rejected").exists() and snapshot(out) == working,
            "Rollback changed user edits or produced a new working copy")
    return {"first_start_sha256": receipt, "selected_head": head, "rollback_head": back,
            "rollback_to_empty": True, "working_copy_preserved": True}


def run_case(exe, work, case, release, variant, keys):
    seed = work / "profile"
    old, playlist, args = make_source(exe, seed, case, release, variant, keys)
    original = snapshot(old)
    plan = command(args, 0)
    sha = fingerprint(plan)
    expected = native_shortcuts(keys)
    require(keys_from(plan) == keys and "tracks=2; collections=2; covers=1; originals=1" in plan and
            "Кандидат shortcuts.v1 SHA-256=" + digest(expected) in plan and
            all(s not in plan for s in ("PN_PRIVATE", "PN_SECRET", "PN_UNKNOWN")),
            "Unexpected disk plan or unredacted settings")
    require(not (case / "Active").exists() and snapshot(old) == original, "Planning changed files")
    batch = case / "B"
    batch.mkdir()
    once = [*args, "--stage-once", batch, sha]
    candidate = batch / ("pianino-" + sha) / "attempt-00"
    receipt = revision_receipt(command(once, 0), candidate)
    sealed = snapshot(batch)
    require(revision_receipt(command(once, 0), candidate) == receipt and
            list(candidate.parent.glob("attempt-*")) == [candidate] and snapshot(batch) == sealed,
            "Staging replay duplicated or changed data")
    command([exe, "--check-revision", candidate, receipt], 0)
    media = check_library(candidate, playlist, work / "legacy.zip")
    lab = case / "Lab"
    command([exe, "--init-switch-lab", lab], 0)
    native = lab / "revisions/rev-a"
    create = [exe, "--materialize-library", candidate, receipt, native]
    native_hash = native_receipt(command(create, 0), native)
    frozen = snapshot(native)
    command([exe, "--check-native", native, native_hash], 0)
    mapping = verify_native_map(native, candidate, receipt)
    prefs, fields = verify_settings_review(native, candidate, "One", True)
    require(all((p / "shortcuts.v1").read_bytes() == expected for p in (candidate, native)),
            "Shortcut bytes differ from the .NET transport result")
    for key, value in {
        "release": release, "backup": "0", "unknown": "1",
        "SingleKeyHoldMs": "review:35", "KeyboardMode": "review:ReliableInput",
        "LastSongSource": "deferred-private", "GetSongBpmApiKey": "excluded-secret",
        **dict.fromkeys(TRANSPORT, "converted"),
    }.items():
        require(fields.get(key) == value, "Wrong settings review field: " + key)
    switched = check_first_start(exe, case, lab, native, native_hash, media)
    require(snapshot(batch) == sealed and snapshot(native) == frozen and
            snapshot(old) == original and not (case / "Active").exists(),
            "Sealed data, old profile or active target modified")
    launch = [exe, "--prepare-session", batch, sha, receipt]
    inspect = [exe, "--inspect-session", candidate.parent]
    resume = [exe, "--resume-session", batch, sha, receipt]
    command(inspect, 3)
    command(resume, 3)
    require(not list(batch.glob("Studio-*")), "Read-only inspection created a new profile")
    command([*launch[:-1], "0" * 64], 3)
    require(snapshot(batch) == sealed, "Invalid receipt wrote a session")
    report = command(launch, 0)
    session = batch / ("Studio-" + receipt[:16])
    working = session / "Working"
    marker = working / "first-start.manifest"
    proof = marker.read_bytes()
    require("Копия Studio SHA-256: " + receipt in report and
            (working / "PianinoStudio/NeonPreview/shortcuts.v1").read_bytes() == expected,
            "Prepared session detached from approved revision")
    command([exe, "--check-first-start", working, digest(proof)], 0)
    review = session / "Reference/native.manifest"
    require(("source=" + receipt) in review.read_text(encoding="utf-8"), "Wrong session source")
    (working / "PianinoStudio/NeonPreview/user-edit.txt").write_bytes(b"keep")
    resumed = snapshot(batch)
    command(launch, 0)
    offline = old.with_name("Detached")
    old.rename(offline)
    try:
        report = command(inspect, 0)
        require(fingerprint(report) == sha and "Копия Studio SHA-256: " + receipt in report,
                "Inspection selected the wrong copy")
        command(resume, 0)
        command([*resume[:-1], "0" * 64], 3)
        command([exe, "--inspect-session", session], 3)
    finally:
        offline.rename(old)
    require(snapshot(batch) == resumed, "Reopen overwrote a working edit")
    for item in (marker, working / "initial-native.manifest", review, session / "session.lock",
                 working / "PianinoStudio/NeonPreview/Music/music.pnlib"):
        saved = item.read_bytes()
        item.write_bytes(saved + b"!")
        damaged = snapshot(batch)
        command(launch, 3)
        command(inspect, 3)
        command(resume, 3)
        require(snapshot(batch) == damaged, "Repaired a broken receipt without consent")
        item.write_bytes(saved)
    command(launch, 0)
    require(snapshot(old) == original and not (case / "Active").exists(),
            "Session setup changed the old profile or active directory")
    return {"release": release, "variant": variant, "legacy_keys": keys,
            "layout": "portable" if variant == 0 else "split",
            "shortcuts_sha256": digest(expected), "plan_sha256": sha,
            "revision_sha256": receipt, "native_sha256": native_hash, "media_sha256": media,
            "stage_once_reused": True, "source_unchanged": True, "active_unchanged": True,
            "songs": 2, "collections": 2, "empty_collections": 1, "covers": 1, "originals": 1,
            **mapping, **prefs, **switched, "passed": True}


def run(exe, work, reference=None):
    recorded = Path(__file__).resolve().parents[2] / "progress/M1-profile/plan-proof.json"
    raw = (reference or recorded).read_bytes()
    plan = json.loads(raw)
    check_reference(plan, reference is not None)
    seed = work / "profile"
    legacy = work / "legacy.zip"
    before = snapshot(seed)
    archive_hash = digest(legacy.read_bytes())
    cases = []
    with tempfile.TemporaryDirectory(prefix="pv-", dir=work) as directory:
        for release in RELEASES:
            for variant, keys in enumerate(KEYS):
                print(f"Checking synthetic profile {release} variant {variant}", flush=True)
                case = Path(directory) / str(len(cases))
                cases.append(run_case(exe, work, case, release, variant, keys))
        # Relocate two different saved revisions to the same parent. The
        # picker must not pair the selected plan with the newest neighbour.
        moved = Path(directory) / "Копии"
        moved.mkdir()
        for i, item in enumerate(cases[:2]):
            for folder in (Path(directory) / str(i) / "B").iterdir():
                shutil.copytree(folder, moved / folder.name)
        saved = snapshot(moved)
        for i, item in enumerate(cases[:2]):
            plan_id = item["plan_sha256"]
            receipt = item["revision_sha256"]
            result = command([exe, "--inspect-session", moved / ("pianino-" + plan_id)], 0)
            require(fingerprint(result) == plan_id and receipt in result, "Sibling selected")
            command([exe, "--resume-session", moved, plan_id, receipt], 0)
            command([exe, "--resume-session", moved, plan_id, cases[1-i]["revision_sha256"]], 3)
        require(snapshot(moved) == saved, "Inspection edited relocated profiles")
        print("M1_OFFLINE_COPY_PASS 8 detached profiles, two moved revisions, cross-pair refusal")
    require(before == snapshot(seed) and digest(legacy.read_bytes()) == archive_hash,
            "Original .NET data changed")
    require(len({c["settings_sha256"] for c in cases}) == 4 and
            all(c["media_sha256"] == cases[0]["media_sha256"] for c in cases),
            "Release identity or common music diverged across profiles")
    return {"schema": "pianino.profile-versions-proof.v1", "commit": os.environ.get("GITHUB_SHA"),
            "real_user_profiles": False, "synthetic_settings": True,
            "library_writer": "LegacyProbe .NET Framework 3.18.7.0",
            "legacy_zip_sha256": archive_hash, "legacy_unchanged": True,
            "key_reference": "same-run" if reference else "recorded",
            "key_reference_sha256": digest(raw), "probe_sha256": plan["probe_sha256"],
            "profiles": cases, "activated": False, "full_window_passed": False, "passed": True}


if __name__ == "__main__":
    exe, work, *extra = (Path(p).resolve() for p in sys.argv[1:])
    require(len(extra) <= 2, "Expected EXE WORK [PROFILE_PLAN_JSON] [OUTPUT_JSON]")
    proof = run(exe, work, extra[0] if extra else None)
    if len(extra) == 2:
        with extra[1].open("x", encoding="utf-8") as file:
            json.dump(proof, file, ensure_ascii=False, indent=2)
            file.write("\n")
    print("M1_PROFILE_VERSIONS_PASS 8 synthetic profiles, .NET library, stage-once, first start, rollback, persistent session, tamper refusal")
