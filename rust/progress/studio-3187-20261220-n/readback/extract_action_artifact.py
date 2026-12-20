#!/usr/bin/env python3
"""Verify an original API-bound ZIP and extract it without executing content."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import stat
import tempfile
import zipfile

from prepare_n_artifact_snapshot import file_hash, files, fingerprint, require, safe_name


def extract(archive_path, metadata_path, output, receipt_path, commit):
    archive_path, metadata_path = Path(archive_path), Path(metadata_path)
    output, receipt_path = Path(output).absolute(), Path(receipt_path).absolute()
    require(not os.path.lexists(output), "extraction destination already exists")
    require(not os.path.lexists(receipt_path), "extraction receipt already exists")
    require(not receipt_path.is_relative_to(output), "receipt must be outside extraction")
    for parent in output.parents:
        require(not parent.is_symlink(), "linked extraction ancestor")
    metadata_raw = metadata_path.read_bytes()
    api = json.loads(metadata_raw)
    archive_hash = file_hash(archive_path)
    require(api["size_in_bytes"] == archive_path.stat().st_size and api["digest"] == "sha256:" + archive_hash,
            "original ZIP size/digest differs from artifact API")
    require(api["workflow_run"]["head_sha"] == commit, "artifact source differs")
    require(not api["expired"], "artifact was reported expired")
    output.parent.mkdir(parents=True, exist_ok=True)
    temporary = Path(tempfile.mkdtemp(prefix=output.name + ".extracting-", dir=output.parent))
    expected, names, total = {}, set(), 0
    try:
        with zipfile.ZipFile(archive_path) as archive:
            entries = archive.infolist()
            require(len(entries) <= 50000, "artifact member count bound")
            for entry in entries:
                name = safe_name(entry.filename.removesuffix("/") if entry.is_dir() else entry.filename)
                require(name != "." and name.casefold() not in names, "empty, duplicate or case-aliased member")
                names.add(name.casefold())
                kind = stat.S_IFMT(entry.external_attr >> 16)
                require(kind in (0, stat.S_IFREG, stat.S_IFDIR) and not entry.flag_bits & 1,
                        "linked, special or encrypted artifact member")
                require(entry.is_dir() == (kind == stat.S_IFDIR) or kind == 0 or not entry.is_dir() and kind == stat.S_IFREG,
                        "inconsistent artifact member type")
                total += entry.file_size
                require(entry.file_size <= 256 << 20 and total <= 2 << 30, "artifact expansion bound")
            for entry in entries:
                name = entry.filename.removesuffix("/") if entry.is_dir() else entry.filename
                path = temporary / name
                require(path.resolve(strict=False).is_relative_to(temporary), "member escapes extraction")
                if entry.is_dir():
                    path.mkdir(parents=True, exist_ok=True)
                    continue
                path.parent.mkdir(parents=True, exist_ok=True)
                raw = archive.read(entry)
                require(len(raw) == entry.file_size, "artifact member size differs")
                with path.open("xb") as stream:
                    stream.write(raw)
                expected[name] = dict(bytes=len(raw), sha256=sha256(raw).hexdigest())
        actual = files(temporary)
        require(actual == expected, "extracted file bytes differ")
        receipt = dict(schema="pianino.block-n.artifact-extraction.v1", source_commit=commit,
            artifact_id=api["id"], artifact_name=api["name"], run_id=api["workflow_run"]["id"],
            archive=dict(bytes=archive_path.stat().st_size, sha256=archive_hash),
            metadata_sha256=sha256(metadata_raw).hexdigest(), tool_sha256=file_hash(Path(__file__)),
            file_count=len(actual), file_bytes=sum(row["bytes"] for row in actual.values()),
            files_sha256=fingerprint(actual), original_zip_modified=False, binary_executed=False,
            semantic_readback_performed=False, native_acceptance_claimed=False)
        temporary.rename(output)
        receipt_path.parent.mkdir(parents=True, exist_ok=True)
        with receipt_path.open("xb") as stream:
            stream.write((json.dumps(receipt, ensure_ascii=False, indent=2) + "\n").encode())
        return receipt
    except BaseException:
        if temporary.exists():
            shutil.rmtree(temporary)
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("zip", "metadata", "output", "receipt"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    print(json.dumps(extract(args.zip, args.metadata, args.output, args.receipt, args.commit), ensure_ascii=False))
