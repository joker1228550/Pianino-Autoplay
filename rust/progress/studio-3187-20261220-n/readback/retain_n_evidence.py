#!/usr/bin/env python3
"""Retain bounded block-N artifact bytes. This does not run semantic readers.

Input: a JSON configuration described in README.md. Output must be new.
The original ZIPs remain the inputs for full application/setup readback.
"""
import argparse
from hashlib import sha256
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import tempfile
import zipfile

SCHEMA = "pianino.block-n.retention-inputs.v1"
PREFIX = {"native": "windows-piano-proof", "focused": "pianino-draft-transfer-focused",
          "setup": "pianino-rust-setup-proof", "setup-kit": "Pianino_Studio_Setup_UNCONFIGURED",
          "rust-windows": "pianino-rust-windows-2022", "rust-linux": "pianino-rust-ubuntu-24.04",
          "format": "pianino-format", "numeric": "dettato-numeric-review"}
PORTABLE = "Pianino_Studio_3.18.7_Rust_Portable.zip"
PORTABLE_META = {"README_RU.txt", "THIRD_PARTY_NOTICES.txt", "build.json", "SHA256SUMS.txt"}
N_PREFIXES = ("window/draft-profile/", "draft-profile-cli/")
EXECUTABLES = {".exe", ".dll", ".pdb", ".so", ".dylib"}
MAX_MEMBER = 256 << 20
MAX_ARCHIVE_CONTENTS = 2 << 30
MAX_RETAINED = 64 << 20


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(raw):
    return sha256(raw).hexdigest()


def file_digest(path):
    h = sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def descriptor(name, raw):
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def safe_name(name):
    p = PurePosixPath(name)
    require(isinstance(name, str) and name and p.as_posix() == name and not p.is_absolute()
            and not {".", ".."}.intersection(p.parts) and "\\" not in name and ":" not in name
            and all(ord(c) >= 32 and ord(c) != 127 for c in name), "unsafe evidence path: " + repr(name))
    return name


def members(archive):
    entries, names, total = archive.infolist(), set(), 0
    require(len(entries) <= 50000, "archive member count exceeds bound")
    for item in entries:
        name = safe_name(item.filename.removesuffix("/") if item.is_dir() else item.filename)
        require(name.casefold() not in names, "duplicate or case-aliased ZIP member: " + name)
        names.add(name.casefold())
        kind = stat.S_IFMT(item.external_attr >> 16)
        require(kind in (0, stat.S_IFREG, stat.S_IFDIR) and not item.flag_bits & 1,
                "linked, special or encrypted ZIP member: " + name)
        require(item.is_dir() == (kind == stat.S_IFDIR) or kind == 0 or kind == stat.S_IFREG and not item.is_dir(),
                "ZIP member kind differs: " + name)
        require(item.file_size <= MAX_MEMBER, "ZIP member exceeds byte bound: " + name)
        total += item.file_size
        require(total <= MAX_ARCHIVE_CONTENTS, "archive expansion exceeds bound")
    for item in entries:
        if not item.is_dir():
            raw = archive.read(item)
            require(len(raw) == item.file_size, "ZIP member size differs")
            yield item.filename, raw


def selection(kind, name, include_setup_sources):
    """Return a destination, or a concrete reason for excluding the bytes."""
    suffix = PurePosixPath(name).suffix.lower()
    if kind in ("native", "focused"):
        if name.startswith(N_PREFIXES) or name.startswith("logs/draft-profile") or name in {"inputs.json", "receipt.json"}:
            return kind + "/" + name, None
    elif kind == "setup" and name.startswith("proof/"):
        if name.startswith("proof/source/") and not include_setup_sources:
            return None, "source-snapshot-indexed-not-copied"
        if suffix not in EXECUTABLES | {".zip"} and (suffix != ".bin" or name == "proof/signatures/setup-public.bin"):
            return "setup/" + name, None
    elif kind == "setup-kit" and name in {"README_RU.md", "build.json", "SHA256SUMS.txt"}:
        return "setup/ordinary-kit-metadata/" + name, None
    elif kind.startswith("rust-") and name.startswith("evidence/") and suffix in {".json", ".csv", ".txt"}:
        return "ci/" + kind + "/" + name.removeprefix("evidence/"), None
    elif kind == "numeric" and suffix == ".json":
        return "ci/numeric/" + name, None
    elif kind == "format" and name == "_temp/rustfmt.patch":
        return "ci/rustfmt.patch", None
    if suffix in EXECUTABLES | {".zip", ".bin", ".wav", ".bgra"} or name.startswith("bin/"):
        return None, "binary-payload-indexed-not-copied"
    if name.startswith(("crates/", "proof/source/")) or "/rust/crates/" in name or "-source/" in name:
        return None, "source-snapshot-indexed-not-copied"
    return None, "outside-bounded-N-selection"


def verify_output(root):
    root = Path(root).resolve(strict=True)
    expected = {}
    for line in (root / "SHA256SUMS.txt").read_text(encoding="utf-8").splitlines():
        value, name = line.split("  ", 1)
        safe_name(name)
        require(re.fullmatch("[0-9a-f]{64}", value) and name not in expected and name != "SHA256SUMS.txt",
                "invalid output checksum row")
        expected[name] = value
    actual = {}
    for path in root.rglob("*"):
        require(not path.is_symlink(), "retained output contains a symbolic link")
        if path.is_dir():
            continue
        require(path.is_file(), "retained output contains a special file")
        name = path.relative_to(root).as_posix()
        if name != "SHA256SUMS.txt":
            actual[name] = file_digest(path)
    require(expected == actual, "retained output file set/checksums differ")
    return dict(byte_checksums_verified=True, files=len(actual),
                checksum_manifest_excludes_itself=True, semantic_readback_performed=False)


def retain(config_path, output, allow_incomplete=False):
    config_path, output = Path(config_path).resolve(strict=True), Path(output).absolute()
    config = json.loads(config_path.read_bytes())
    require(config.get("schema") == SCHEMA, "unknown retention configuration")
    artifacts = config.get("artifacts", [])
    require(artifacts and len({row["kind"] for row in artifacts}) == len(artifacts), "missing or duplicate artifact kinds")
    require(not os.path.lexists(output), "output must be new")
    include_sources = config.get("include_setup_sources", False)
    require(type(include_sources) is bool, "include_setup_sources must be boolean")
    output.parent.mkdir(parents=True, exist_ok=True)
    stage = Path(tempfile.mkdtemp(prefix="." + output.name + "-", dir=output.parent))
    copied, inventories, binary_exclusions, summaries = [], [], [], []
    total_written = 0

    def source(value):
        path = Path(value)
        return (config_path.parent / path).resolve(strict=True) if not path.is_absolute() else path.resolve(strict=True)

    def write(name, raw):
        nonlocal total_written
        name = safe_name(name)
        dest = stage / name
        if dest.exists():
            require(dest.is_file() and dest.read_bytes() == raw, "different bytes target the same retained path: " + name)
            return descriptor(name, raw)
        total_written += len(raw)
        require(total_written <= MAX_RETAINED, "retained output exceeds 64 MiB bound")
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(raw)
        require(dest.read_bytes() == raw, "retained byte copy differs: " + name)
        return descriptor(name, raw)

    def document(name, value):
        return write(name, (json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode())

    try:
        write(".gitattributes", b"* -text\n")
        for item in artifacts:
            kind = item["kind"]
            require(kind in PREFIX, "unknown artifact kind: " + kind)
            path, api_path = source(item["zip"]), source(item["metadata"])
            api_raw = api_path.read_bytes()
            api = json.loads(api_raw)
            identity = api["id"]
            require(type(identity) is int and identity > 0, "invalid artifact id")
            size, archive_hash = path.stat().st_size, file_digest(path)
            require(api["size_in_bytes"] == size and api["digest"] == "sha256:" + archive_hash,
                    "outer artifact differs from API size/digest: " + kind)
            expected_commit = config.get("setup_commit" if kind.startswith("setup") else "application_commit")
            if expected_commit is not None:
                require(re.fullmatch("[0-9a-f]{40}", expected_commit)
                        and api["workflow_run"]["head_sha"] == expected_commit, "artifact source differs: " + kind)
            name_match = re.fullmatch(re.escape(PREFIX[kind]) + r"-(\d+)-(\d+)", api["name"])
            require(name_match and int(name_match[1]) == api["workflow_run"]["id"] and int(name_match[2]) > 0,
                    "artifact kind/run/attempt name differs: " + kind)
            run_id, attempt = int(name_match[1]), int(name_match[2])
            write(f"ci/artifact-{identity}.json", api_raw)
            for field in ("run", "jobs"):
                if item.get(field):
                    raw = source(item[field]).read_bytes()
                    value = json.loads(raw)
                    if field == "run":
                        require(value["id"] == run_id and value["head_sha"] == api["workflow_run"]["head_sha"]
                                and value["run_attempt"] == attempt, "run metadata identity differs")
                    else:
                        rows = value["jobs"]
                        require(len(rows) == value["total_count"] and all(r["run_id"] == run_id and r["run_attempt"] == attempt
                                and r["head_sha"] == api["workflow_run"]["head_sha"] for r in rows), "job metadata identity/coverage differs")
                    write(f"ci/{field}-{run_id}.json", raw)
            rows, seen, portable_rows = [], set(), []
            with zipfile.ZipFile(path) as archive:
                for name, raw in members(archive):
                    seen.add(name)
                    target, excluded = selection(kind, name, include_sources)
                    row = dict(**descriptor(name, raw), retained_as=target, exclusion=excluded)
                    rows.append(row)
                    if target:
                        copied.append(dict(**write(target, raw), artifact_id=identity, artifact_member=name,
                                           crlf_pairs=raw.count(b"\r\n")))
                    elif excluded == "binary-payload-indexed-not-copied":
                        binary_exclusions.append(dict(**descriptor(name, raw), artifact_id=identity, kind=kind))
                    if kind == "native" and name == PORTABLE:
                        with zipfile.ZipFile(io.BytesIO(raw)) as inner:
                            for inner_name, content in members(inner):
                                target = "native/portable-metadata/" + inner_name if inner_name in PORTABLE_META else None
                                portable_rows.append(dict(**descriptor(inner_name, content), retained_as=target))
                                if target:
                                    copied.append(dict(**write(target, content), artifact_id=identity,
                                                       artifact_member=name + "!/" + inner_name, crlf_pairs=content.count(b"\r\n")))
                        require(PORTABLE_META <= {r["file"] for r in portable_rows}, "Portable metadata incomplete")
            required = {"window/draft-profile/check.json", "window/draft-profile/independent-readback.json",
                        "draft-profile-cli/proof.json", "inputs.json"} if kind in ("native", "focused") else set()
            if kind == "native":
                required.add(PORTABLE)
            if kind == "setup":
                required.add("proof/rust-setup-native.json")
            missing = sorted(required - seen)
            require(allow_incomplete or not missing, "expected evidence paths absent: " + repr(missing))
            inventory = dict(schema="pianino.block-n.artifact-inventory.v1", kind=kind, artifact_id=identity,
                source_commit=api["workflow_run"]["head_sha"], run_id=run_id, run_attempt=attempt,
                archive=dict(file=path.name, bytes=size, sha256=archive_hash), api_size_digest_matched=True,
                members=rows, portable_members=portable_rows, missing_expected_paths=missing,
                semantic_readback_performed=False)
            inventories.append(document(f"ci/inventory-{identity}.json", inventory))
            summaries.append({k: inventory[k] for k in ("kind", "artifact_id", "source_commit", "run_id", "run_attempt", "archive", "missing_expected_paths")})
        for item in config.get("extra_files", []):
            raw = source(item["path"]).read_bytes()
            target = safe_name(item["target"])
            require(target.startswith(("readback/", "ci/", "review/")), "extra files must use readback/, ci/ or review/")
            require(not (stage / target).exists(), "extra file target already exists")
            write(target, raw)
        document("binary-exclusions.json", dict(schema="pianino.block-n.binary-exclusions.v1", files=binary_exclusions,
            original_artifacts_required_for_full_readback=True, binaries_executed=False))
        document("retention.json", dict(schema="pianino.block-n.retention.v1", byte_copy_verified=True,
            semantic_readback_performed=False, acceptance_status_changed=False, include_setup_sources=include_sources,
            full_readback_requires_original_artifacts=True, artifacts=summaries, inventories=inventories,
            copied_artifact_files=copied, copied_artifact_bytes=sum(r["bytes"] for r in copied),
            historical_evidence_trees_copied=False, source_snapshots_copied=include_sources))
        sums = []
        for path in sorted(p for p in stage.rglob("*") if p.is_file()):
            sums.append(file_digest(path) + "  " + path.relative_to(stage).as_posix() + "\n")
        write("SHA256SUMS.txt", "".join(sums).encode())
        result = verify_output(stage)
        require(not os.path.lexists(output), "output appeared during retention")
        stage.rename(output)
        return dict(**result, output=str(output), artifacts=len(artifacts), retained_artifact_files=len(copied),
                    retained_artifact_bytes=sum(r["bytes"] for r in copied))
    finally:
        if stage.exists():
            shutil.rmtree(stage)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--allow-incomplete", action="store_true", help="retain failed attempts; report missing paths")
    parser.add_argument("--verify-output", type=Path)
    args = parser.parse_args()
    if args.verify_output:
        require(not args.config and not args.output and not args.allow_incomplete, "choose retention or output verification")
        result = verify_output(args.verify_output)
    else:
        require(args.config and args.output, "--config and --output are required")
        result = retain(args.config, args.output, args.allow_incomplete)
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
