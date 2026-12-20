#!/usr/bin/env python3
"""Restore only two recorded empty parent snapshots omitted by Actions ZIPs.

Requires an exact, complete extraction of an API-digest-bound artifact. This
does not create package data, change proof flags, or assert native acceptance.
The preparation receipt must be written outside the artifact extraction.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import zipfile

CHECK = "window/draft-profile/check.json"
PARENTS = "window/draft-profile/parents"
RESTORE = (PARENTS + "/before", PARENTS + "/after")
MAX_BYTES = 2 << 30


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(raw):
    return sha256(raw).hexdigest()


def file_hash(path):
    h = sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def safe_name(name):
    p = PurePosixPath(name)
    require(name and p.as_posix() == name and not p.is_absolute() and ".." not in p.parts
            and "\\" not in name and ":" not in name
            and all(ord(c) >= 32 and ord(c) != 127 for c in name), "unsafe artifact path")
    return name


def files(root):
    require(root.is_dir() and not root.is_symlink(), "snapshot root is missing or linked")
    result, total = {}, 0
    for path in root.rglob("*"):
        require(not path.is_symlink(), "snapshot contains a linked path")
        if path.is_dir():
            continue
        require(path.is_file(), "snapshot contains a special file")
        total += path.stat().st_size
        require(total <= MAX_BYTES and len(result) < 50000, "snapshot byte/file bound")
        result[path.relative_to(root).as_posix()] = dict(bytes=path.stat().st_size, sha256=file_hash(path))
    return result


def fingerprint(rows):
    return digest(json.dumps(rows, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode())


def prepare(archive_path, metadata_path, snapshot_path, receipt_path, commit):
    archive_path, metadata_path = Path(archive_path).resolve(strict=True), Path(metadata_path).resolve(strict=True)
    snapshot = Path(snapshot_path).absolute()
    receipt = Path(receipt_path).absolute()
    require(re.fullmatch("[0-9a-f]{40}", commit), "expected full application commit required")
    require(not snapshot.is_symlink() and snapshot.is_dir(), "snapshot root must be an existing ordinary directory")
    for parent in snapshot.parents:
        require(not parent.is_symlink(), "linked snapshot ancestor")
    snapshot = snapshot.resolve(strict=True)
    require(not receipt.resolve(strict=False).is_relative_to(snapshot), "preparation receipt must be outside the artifact")
    require(not os.path.lexists(receipt), "preparation receipt already exists")
    size, archive_hash = archive_path.stat().st_size, file_hash(archive_path)
    metadata_raw = metadata_path.read_bytes()
    metadata = json.loads(metadata_raw)
    candidates = [metadata] if "id" in metadata else metadata.get("artifacts", {}).get("artifacts", [])
    matches = [row for row in candidates if row.get("size_in_bytes") == size and row.get("digest") == "sha256:" + archive_hash]
    require(len(matches) == 1, "artifact API size/digest does not identify this ZIP uniquely")
    api = matches[0]
    require(api["workflow_run"]["head_sha"] == commit, "artifact belongs to another source")
    original, check_raw, names, total = {}, None, set(), 0
    with zipfile.ZipFile(archive_path) as archive:
        entries = archive.infolist()
        require(len(entries) <= 50000, "artifact member count bound")
        for entry in entries:
            name = safe_name(entry.filename.removesuffix("/") if entry.is_dir() else entry.filename)
            require(name.casefold() not in names, "duplicate or case-aliased artifact member")
            names.add(name.casefold())
            require(not any(name == target or name.startswith(target + "/") for target in RESTORE),
                    "artifact already represents a parent snapshot; reconstruction refused")
            kind = stat.S_IFMT(entry.external_attr >> 16)
            require(kind in (0, stat.S_IFREG, stat.S_IFDIR) and not entry.flag_bits & 1,
                    "linked, special or encrypted artifact member")
            total += entry.file_size
            require(entry.file_size <= 256 << 20 and total <= MAX_BYTES, "artifact expansion bound")
            if entry.is_dir():
                continue
            raw = archive.read(entry)
            original[name] = dict(bytes=len(raw), sha256=digest(raw))
            if name == CHECK:
                check_raw = raw
    require(check_raw is not None, "artifact has no native check.json")
    report = json.loads(check_raw)
    require(report.get("commit") == commit and report.get("schema") == "pianino.draft-profile.native.v1",
            "native source/schema differs")
    require(report.get("parent_before") == {} and report.get("parent_after") == {},
            "only two explicitly empty parent inventories can be reconstructed")
    packages = report.get("packages", [])
    require([row.get("stage") for row in packages] == ["initial", "edited", "reopened"],
            "missing package stage, including reopened data; reconstruction refused")
    before = files(snapshot)
    require(before == original and (snapshot / CHECK).read_bytes() == check_raw,
            "extracted file set/bytes differ from the original API-bound ZIP")
    for row in packages:
        prefix = "window/draft-profile/packages/" + row["stage"] + "/"
        members = {name.removeprefix(prefix): value for name, value in before.items() if name.startswith(prefix)}
        require(members and row.get("files") == members, "nonempty package snapshot is missing or differs")
    for name in RESTORE:
        require(not os.path.lexists(snapshot / name), "parent snapshot path already exists or is linked")
    container = snapshot / PARENTS
    require(not os.path.lexists(container) or container.is_dir() and not container.is_symlink(),
            "parent snapshot container is not an ordinary directory")
    created = []
    try:
        if not container.exists():
            container.mkdir()
            created.append(container)
        for name in RESTORE:
            path = snapshot / name
            path.mkdir()
            created.append(path)
        after = files(snapshot)
        require(after == before and all(not list((snapshot / name).iterdir()) for name in RESTORE),
                "artifact files changed or reconstructed parent is not empty")
        result = dict(schema="pianino.block-n.empty-parent-preparation.v1", source_commit=commit,
            artifact_id=api["id"], artifact_name=api["name"], run_id=api["workflow_run"]["id"],
            archive=dict(bytes=size, sha256=archive_hash), metadata_sha256=digest(metadata_raw),
            check_json_sha256=digest(check_raw), tool_sha256=file_hash(Path(__file__)),
            restored_empty_snapshots=list(RESTORE), created_directories=[p.relative_to(snapshot).as_posix() for p in created],
            structural_parent_container=PARENTS, original_parent_zip_members=0,
            file_count=len(before), file_bytes=sum(row["bytes"] for row in before.values()),
            before_files_sha256=fingerprint(before), after_files_sha256=fingerprint(after),
            file_bytes_unchanged=True, missing_nonempty_data_created=False, reopened_data_created=False,
            proof_flags_changed=False, semantic_readback_performed=False, native_acceptance_claimed=False)
        receipt.parent.mkdir(parents=True, exist_ok=True)
        with receipt.open("xb") as stream:
            stream.write((json.dumps(result, ensure_ascii=False, indent=2) + "\n").encode())
        return result
    except BaseException:
        for path in reversed(created):
            path.rmdir()
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("zip", "metadata", "snapshot", "receipt"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    result = prepare(args.zip, args.metadata, args.snapshot, args.receipt, args.commit)
    print(json.dumps({key: result[key] for key in ("artifact_id", "file_count", "file_bytes_unchanged",
        "restored_empty_snapshots", "semantic_readback_performed", "native_acceptance_claimed")}, ensure_ascii=False))


if __name__ == "__main__":
    main()
