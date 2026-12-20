#!/usr/bin/env python3
"""Private corpus readback through the production music-transfer CLI.

The source is read only. Every publication and restore targets a newly created
private output directory. Logs contain owner identifiers; only aggregate.json
is suitable for a public acceptance report. No playback or settings migration.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import re
import subprocess
import time
import zipfile
from collections import defaultdict


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def inventory(root: pathlib.Path) -> dict[str, str]:
    result = {}
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise RuntimeError("The private source contains a symbolic link")
        if path.is_file():
            result[path.relative_to(root).as_posix()] = digest(path.read_bytes())
    return result


def properties(text: str) -> dict[str, str]:
    return dict(line.split("=", 1) for line in text.splitlines() if "=" in line and not line.startswith("entry="))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--helper", required=True, type=pathlib.Path)
    parser.add_argument("--app", required=True, type=pathlib.Path)
    parser.add_argument("--local", required=True, type=pathlib.Path)
    parser.add_argument("--output", required=True, type=pathlib.Path)
    args = parser.parse_args()
    helper, app, local = (path.resolve(strict=True) for path in (args.helper, args.app, args.local))
    output = args.output.absolute()
    if output.exists() or not output.parent.is_dir() or output.is_relative_to(app) or output.is_relative_to(local):
        raise RuntimeError("A new private output outside the source is required")
    output.mkdir()
    before = inventory(app)
    source = app / "UserData"
    playlist = source / "playlist"
    index = json.loads((playlist / "library.json").read_text(encoding="utf-8-sig"))
    workspace = json.loads((playlist / "workspace.json").read_text(encoding="utf-8-sig"))
    active = index["Entries"]
    trash = [row["Entry"] for row in index["Trash"]]
    ids = [row["Id"] for row in trash]
    package, working, recovered = (output / name for name in ("Package", "Working", "Recovered"))
    result = {"scope": "music-only", "active_source": len(active), "trash_source": len(trash), "settings_migrated": False,
              "native_migration_accepted": False, "gui_accepted": False, "physical_playback_accepted": False,
              "autoplay": False, "steps": {}}

    def run(phase: str, *arguments: object) -> tuple[dict[str, str], str]:
        start = time.monotonic()
        with (output / (phase + ".private.log")).open("wb") as log:
            completed = subprocess.run([str(helper), *(str(value) for value in arguments)], stdout=log, stderr=subprocess.STDOUT, timeout=1200)
        text = (output / (phase + ".private.log")).read_text(encoding="utf-8")
        result["steps"][phase] = {"exit": completed.returncode, "seconds": round(time.monotonic() - start, 3)}
        print(json.dumps({"phase": phase, **result["steps"][phase]}), flush=True)
        if completed.returncode != 0:
            raise RuntimeError(f"Production step {phase} failed; inspect its private log")
        return properties(text), text

    try:
        preview, _ = run("preview_source", "--preview-legacy-music", app, local)
        pin = preview["manifest_sha256"]
        assert (int(preview["active"]), int(preview["trash"])) == (len(active), len(trash))
        exported, _ = run("export_package", "--export-legacy-music", app, local, pin, package)
        assert exported["manifest_sha256"] == pin and exported["published"] == "true"
        verified, _ = run("preview_package", "--preview-music-transfer", package)
        assert verified["manifest_sha256"] == pin and not (package / "UncreatedMusicPreview").exists()
        assert digest((package / "music-transfer.manifest").read_bytes()) == pin
        pins = []
        for line in (package / "music-transfer.manifest").read_text(encoding="utf-8").splitlines():
            if line.startswith("file="):
                match = re.fullmatch(r"file=(.+);bytes=(\d+);sha256=([0-9a-f]{64})", line)
                assert match
                name, length, sha = match.groups()
                data = (package / name).read_bytes()
                assert len(data) == int(length) and digest(data) == sha
                pins.append(name)
        assert len(pins) == int(preview["files"])
        assert set(inventory(package)) == set(pins) | {"music-transfer.manifest"}
        counts = {}
        for folder in ("original-midi", "metadata"):
            raw = source / "workspace" / folder
            count = 0
            for path in sorted(raw.rglob("*")):
                if path.is_file():
                    relative = path.relative_to(raw)
                    assert (package / "source" / folder / relative).read_bytes() == path.read_bytes()
                    count += 1
            counts[folder] = count
        for name in ("library.json", "workspace.json"):
            assert (package / "source" / name).read_bytes() == (playlist / name).read_bytes()
        with zipfile.ZipFile(package / "library.pianino.zip") as archive:
            for row in active:
                assert archive.read(f"songs/{row['Id']}.autoplay") == (playlist / row["FileName"]).read_bytes()
            active_zip_members = len(archive.namelist())
        with zipfile.ZipFile(package / "legacy-preservation.v1.zip") as archive:
            for row in trash:
                assert archive.read(f"trash/{row['Id']}.autoplay") == (playlist / row["FileName"]).read_bytes()
            trash_zip_members = len(archive.namelist())
        receipt = (package / "music-transfer.txt").read_text(encoding="utf-8")
        receipt_fields = properties(receipt)
        result.update({"package_manifest_sha256": pin, "package_files": len(pins),
                       "package_bytes": sum((package / name).stat().st_size for name in pins),
                       "raw_originals_exact": counts["original-midi"], "raw_metadata_files_exact": counts["metadata"],
                       "active_scores_exact": len(active), "trash_scores_exact": len(trash), "source_indices_exact": 2,
                       "active_zip_members": active_zip_members, "preservation_zip_members": trash_zip_members,
                       "optional_active_auto_missing": int(preview["optional_auto_missing"]),
                       "raw_metadata_auto_refs": int(receipt_fields["raw_metadata_auto_refs"]),
                       "raw_metadata_auto_missing_unique": int(receipt_fields["raw_metadata_auto_missing_unique"]),
                       "real_cached_images_preserved": sum(name.startswith("source/cache/covers/") for name in pins)})
        imported, _ = run("import_working", "--import-music-transfer", package, pin, working)
        assert imported["manifest_sha256"] == pin and imported["published"] == "true"
        profile = working / "PianinoStudio" / "NeonPreview"
        music = profile / "Music"
        assert (profile / "music-transfer.receipt").is_file()
        assert inventory(profile / "MusicTransferSource") == inventory(package)
        for path in (profile / "native.manifest", profile / "settings.json", working / "first-start.manifest", music / "queue.pnq"):
            assert not path.exists()
        listed, rows = run("list_initial_trash", "--list-music-trash", working)
        origin = listed["music_origin_sha256"]
        states = dict(re.findall(r"^entry=([^;]+);status=(.+)$", rows, re.MULTILINE))
        assert set(states) == set(ids) and set(states.values()) == {"Archived"}
        by_digest, by_version = defaultdict(list), defaultdict(list)
        for row in trash:
            data = (playlist / row["FileName"]).read_bytes()
            by_digest[digest(data)].append(row["Id"])
            by_version[data.splitlines()[0].decode("ascii")].append(row["Id"])
        selected = []
        def select(value: str) -> None:
            if value in ids and value not in selected:
                selected.append(value)
        for group in by_version.values():
            select(group[0])
        for group in by_digest.values():
            if len(group) > 1:
                for value in group:
                    select(value)
        for value in workspace["Queue"]:
            select(value)
        for value in ids:
            if len(selected) >= min(8, len(ids)):
                break
            select(value)
        restored, _ = run("restore_selected", "--restore-music-trash", working, origin, *selected)
        assert (int(restored["restored"]), int(restored["existing"]), int(restored["active"])) == (len(selected), 0, len(active) + len(selected))
        retry, _ = run("retry_selected", "--restore-music-trash", working, origin, *selected)
        assert (int(retry["restored"]), int(retry["existing"])) == (0, len(selected))
        restored, _ = run("restore_all", "--restore-music-trash", working, origin, *ids)
        assert (int(restored["restored"]), int(restored["existing"]), int(restored["active"])) == (len(ids) - len(selected), len(selected), len(active) + len(ids))
        retry, _ = run("retry_all", "--restore-music-trash", working, origin, *ids)
        assert (int(retry["restored"]), int(retry["existing"]), int(retry["active"])) == (0, len(ids), len(active) + len(ids))
        _, rows = run("list_restarted_trash", "--list-music-trash", working)
        states = dict(re.findall(r"^entry=([^;]+);status=(.+)$", rows, re.MULTILINE))
        assert set(states) == set(ids) and all(re.fullmatch(r"Restored\(\d+\)", value) for value in states.values())
        assert len(set(states.values())) == len(ids)
        reverse, _ = run("reverse_export", "--export-music-playlist", package, pin, recovered)
        assert int(reverse["exported_scores"]) == len(active) + len(trash)
        for row in active + trash:
            assert (recovered / "playlist" / row["FileName"]).read_bytes() == (playlist / row["FileName"]).read_bytes()
        for name in ("library.json", "workspace.json"):
            assert (recovered / "playlist" / name).read_bytes() == (playlist / name).read_bytes()
        for folder in ("original-midi", "metadata"):
            for path in (source / "workspace" / folder).rglob("*"):
                if path.is_file():
                    assert (recovered / "workspace" / folder / path.relative_to(source / "workspace" / folder)).read_bytes() == path.read_bytes()
        for name in pins:
            if name.startswith("source/cache/"):
                assert (recovered / "automatic-cache" / name.removeprefix("source/cache/")).read_bytes() == (package / name).read_bytes()
        assert not (music / "queue.pnq").exists()
        assert inventory(app) == before
        result.update({"selected_restored": len(selected), "selected_retry_added": 0,
                       "all_restored_distinct_ids": len(ids), "all_retry_added": 0,
                       "working_final_active": len(active) + len(ids), "trash_raw_unique": len(by_digest),
                       "selected_legacy_versions": len(by_version), "duplicate_raw_groups": sum(len(group) > 1 for group in by_digest.values()),
                       "pending_links_preserved_inactive": int(listed["pending_queue"]),
                       "reverse_export_exact_scores": len(active) + len(ids), "reverse_export_exact_indices": 2,
                       "source_files_unchanged": len(before), "pass": True})
    except Exception as error:
        result.update({"pass": False, "failure_type": type(error).__name__})
        raise
    finally:
        (output / "aggregate.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(json.dumps({"pass": result.get("pass", False), "completed_steps": len(result["steps"])}), flush=True)


if __name__ == "__main__":
    main()
