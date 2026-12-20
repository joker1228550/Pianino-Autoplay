"""Build/verify/stage unsigned Rust Full and Update software candidates.

No installer, channel modification, activation, executable launch or signing.
Old .NET packaging and explicit historical Portable readers remain separate.
"""
from __future__ import annotations

import argparse
import io
import json
import os
from pathlib import Path
import stat
import sys
import tempfile
import zipfile

if __package__:
    from . import rust_contract as contract
else:
    import rust_contract as contract

# Public pure reader API for the independent native test controllers.
inspect_portable = contract.inspect_portable
read_candidate = contract.read_candidate
CURRENT_SCHEMA = contract.CURRENT_SCHEMA
LEGACY_SCHEMA = contract.LEGACY_SCHEMA
HISTORICAL_SCHEMA = contract.HISTORICAL_SCHEMA
OUTPUTS = {
    "previous_full": "Previous_Full_CANDIDATE.zip",
    "full": "Pianino_Studio_3.18.7_Rust_Full_CANDIDATE.zip",
    "update": "Pianino_Studio_3.18.7_Rust_Update_CANDIDATE.zip",
}


def candidate_bytes(portable, kind, sequence, previous=None, previous_sequence=None):
    manifest = contract.manifest_for(portable, kind, sequence, previous, previous_sequence)
    files = {"manifest.json": contract.json_bytes(manifest), "portable.zip": portable.raw,
             "README_RU.txt": contract.candidate_readme(manifest)}
    output = io.BytesIO()
    with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_STORED) as archive:
        for name in contract.OUTER_LIMITS:
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_STORED
            archive.writestr(info, files[name])
    raw = output.getvalue()
    contract.require(contract.archive_files(raw, contract.OUTER_LIMITS,
                     contract.MAX_ZIP + (128 << 10)) == files, "candidate ZIP readback failed")
    return raw


def _publish_new(path, raw):
    """Publish one complete file with an atomic no-overwrite hard link."""
    path = Path(path)
    _ordinary_directory(path.parent)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(prefix=".rust-package-", dir=path.parent,
                                         delete=False) as stream:
            temporary = Path(stream.name)
            stream.write(raw)
            stream.flush()
            os.fsync(stream.fileno())
        contract.require(temporary.read_bytes() == raw, "temporary file readback failed")
        _ordinary_directory(path.parent)
        os.link(temporary, path)
        contract.require(contract.bounded_file(path, len(raw)) == raw, "published file readback failed")
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def _ordinary_directory(path):
    """Check the whole path without normalizing a redirected parent away."""
    path = Path(path)
    contract.require(".." not in path.parts, "parent traversal in output path")
    for folder in (path.absolute(), *path.absolute().parents):
        metadata = folder.lstat()
        contract.require(stat.S_ISDIR(metadata.st_mode)
                         and not getattr(metadata, "st_file_attributes", 0) & 0x400,
                         "output ancestor must be an ordinary directory")


def _new_directory(path):
    path = Path(path)
    contract.require(".." not in path.parts, "parent traversal in output path")
    _ordinary_directory(path.parent)
    path.mkdir()
    return path


def _portable(path, sha, commit, schema=None):
    return inspect_portable(contract.bounded_file(path), sha, commit, schema)


def candidate_info(candidate):
    manifest = candidate.manifest
    return {"sha256": candidate.sha256, "bytes": len(candidate.raw),
            "kind": manifest["kind"], "build_id": manifest["build_id"],
            "release_sequence": manifest["release_sequence"], "target": manifest["target"],
            "previous": manifest["previous"], "signed": False,
            "full_release_accepted": False, "installed": False, "activated": False}


def build(previous_zip, previous_sha, previous_commit, candidate_zip, candidate_sha,
          candidate_commit, previous_sequence, candidate_sequence, output, *,
          previous_schema=None, candidate_schema=None):
    # All input, sequence and schema failures precede creation of an output directory.
    previous = _portable(previous_zip, previous_sha, previous_commit, previous_schema)
    candidate = _portable(candidate_zip, candidate_sha, candidate_commit, candidate_schema)
    contract.sequence(previous_sequence)
    contract.sequence(candidate_sequence)
    contract.require(candidate_sequence > previous_sequence, "candidate sequence must increase")
    data = {
        "previous_full": candidate_bytes(previous, "full", previous_sequence),
        "full": candidate_bytes(candidate, "full", candidate_sequence),
        "update": candidate_bytes(candidate, "update", candidate_sequence, previous, previous_sequence),
    }
    output = _new_directory(output)
    marker = output / ".building"
    _publish_new(marker, b"PIANINO-RUST-CANDIDATE-BUILD-1\n")
    results = {}
    for name, raw in data.items():
        path = output / OUTPUTS[name]
        _publish_new(path, raw)
        update = name == "update"
        checked = read_candidate(path, contract.digest(raw),
            expected_commit=previous_commit if name == "previous_full" else candidate_commit,
            previous=previous if update else None,
            previous_sequence=previous_sequence if update else None)
        results[name] = {"file": path.name, **candidate_info(checked)}
    contract.require(results["full"]["target"] == results["update"]["target"],
                     "Full and Update payload identity differs")
    receipt = {"schema": "pianino-rust-software-candidate-receipt-v1", "passed": True,
               "outputs": results, "signed": False, "full_release_accepted": False,
               "private_playlist_included": False, "native_startup_verified_here": False,
               "installed": False, "activated": False,
               "input_provenance": "caller-pinned-Portable-SHA256-and-source-commit"}
    _publish_new(output / "rust-candidate-receipt.json", contract.json_bytes(receipt))
    marker.unlink()
    return receipt


def _stage_inventory(output, limits):
    """The only permitted directory is fonts; inspect both levels without links."""
    _ordinary_directory(output)
    expected_roots = {name.split("/", 1)[0] for name in limits} | {".staging"}
    seen_roots, seen_files = set(), set()
    for entry in output.iterdir():
        contract.require(entry.name in expected_roots, "unexpected staged root entry")
        seen_roots.add(entry.name)
        metadata = entry.lstat()
        contract.require(not getattr(metadata, "st_file_attributes", 0) & 0x400,
                         "redirected staged member")
        if entry.name == "fonts":
            contract.require(stat.S_ISDIR(metadata.st_mode), "font directory is not ordinary")
            for child in entry.iterdir():
                name = "fonts/" + child.name
                metadata = child.lstat()
                contract.require(name in limits and stat.S_ISREG(metadata.st_mode)
                                 and not getattr(metadata, "st_file_attributes", 0) & 0x400,
                                 "unexpected or linked staged font")
                seen_files.add(name)
        else:
            contract.require(stat.S_ISREG(metadata.st_mode), "staged member is not a file")
            if entry.name != ".staging":
                seen_files.add(entry.name)
    contract.require(seen_roots == expected_roots and seen_files == set(limits),
                     "incomplete staged inventory")


def stage(candidate, output):
    """Materialize only into a fresh directory; interrupted staging stays inert.

    A native launch verifier requires the exact declared 8/15-file schema and
    rechecks its bytes. The .staging marker keeps an interrupted directory inert.
    Existing destinations are never adopted, cleaned up or overwritten.
    """
    portable = candidate.portable
    contract.require(portable.schema in (CURRENT_SCHEMA, LEGACY_SCHEMA), "cannot stage historical6 payload")
    limits = contract.payload_limits(portable.schema)
    contract.require(set(portable.files) == set(limits)
                     and all(type(raw) is bytes and 0 < len(raw) <= limits[name]
                             for name, raw in portable.files.items()), "captured stage payload set changed")
    contract.require(candidate.manifest["target"] == portable.target(), "captured stage binding changed")
    output = _new_directory(output)
    marker = output / ".staging"
    _publish_new(marker, b"PIANINO-RUST-CANDIDATE-STAGE-1\n")
    if portable.schema == CURRENT_SCHEMA:
        (output / "fonts").mkdir()
        _ordinary_directory(output / "fonts")
    for name, raw in portable.files.items():
        _publish_new(output / name, raw)
    _stage_inventory(output, limits)
    for name, expected in portable.files.items():
        contract.require(contract.bounded_file(output / name, limits[name]) == expected,
                         "staged member changed")
    marker.unlink()
    return {"schema": "pianino-rust-candidate-stage-v1", "passed": True,
            "candidate_sha256": candidate.sha256, "source_commit": candidate.portable.source_commit,
            "portable_sha256": candidate.portable.sha256,
            "inventory_sha256": candidate.portable.inventory_sha256,
            "release_sequence": candidate.manifest["release_sequence"],
            "kind": candidate.manifest["kind"], "previous": candidate.manifest["previous"],
            "directory": str(output.resolve()), "files": candidate.manifest["target"]["files"],
            "new_directory_only": True, "installed": False, "activated": False,
            "execution_started": False}


def _previous_args(parser):
    parser.add_argument("--previous-zip", type=Path)
    parser.add_argument("--previous-sha")
    parser.add_argument("--previous-commit")
    parser.add_argument("--previous-sequence", type=int)
    parser.add_argument("--previous-schema", choices=(CURRENT_SCHEMA, LEGACY_SCHEMA, HISTORICAL_SCHEMA))


def _checked(args):
    fields = (args.previous_zip, args.previous_sha, args.previous_commit, args.previous_sequence)
    contract.require(all(v is None for v in fields) or all(v is not None for v in fields),
                     "all previous binding arguments are required together")
    previous = _portable(args.previous_zip, args.previous_sha, args.previous_commit,
                         args.previous_schema) if args.previous_zip is not None else None
    return read_candidate(args.archive, args.sha, expected_commit=args.commit,
                          previous=previous, previous_sequence=args.previous_sequence,
                          minimum_sequence=args.minimum_sequence)


def parser():
    result = argparse.ArgumentParser(description=__doc__)
    commands = result.add_subparsers(dest="command", required=True)
    build_args = commands.add_parser("build", help="build three unsigned candidates into a new directory")
    for prefix in ("previous", "candidate"):
        build_args.add_argument(f"--{prefix}-zip", type=Path, required=True)
        build_args.add_argument(f"--{prefix}-sha", required=True)
        build_args.add_argument(f"--{prefix}-commit", required=True)
        build_args.add_argument(f"--{prefix}-sequence", type=int, required=True)
    build_args.add_argument("--output", type=Path, required=True)
    for prefix in ("previous", "candidate"):
        build_args.add_argument(f"--{prefix}-schema", choices=(CURRENT_SCHEMA, LEGACY_SCHEMA))
    for name in ("verify", "stage"):
        check = commands.add_parser(name, help="verify exact bindings" if name == "verify" else "stage into a new directory; never install")
        check.add_argument("archive", type=Path)
        check.add_argument("--sha", required=True, help="expected outer SHA256 from outside the archive")
        check.add_argument("--commit", required=True, help="expected target source commit")
        check.add_argument("--minimum-sequence", type=int, default=0)
        _previous_args(check)
        if name == "stage":
            check.add_argument("--output", type=Path, required=True)
    inspect = commands.add_parser("verify-portable", help="read exact current15/legacy8 or explicitly historical6 Portable")
    inspect.add_argument("archive", type=Path)
    inspect.add_argument("--sha", required=True)
    inspect.add_argument("--commit", required=True)
    inspect.add_argument("--schema", choices=(CURRENT_SCHEMA, LEGACY_SCHEMA, HISTORICAL_SCHEMA))
    return result


def main(argv=None):
    args = parser().parse_args(argv)
    try:
        if args.command == "build":
            result = build(args.previous_zip, args.previous_sha, args.previous_commit,
                           args.candidate_zip, args.candidate_sha, args.candidate_commit,
                           args.previous_sequence, args.candidate_sequence, args.output,
                           previous_schema=args.previous_schema, candidate_schema=args.candidate_schema)
        elif args.command == "verify-portable":
            result = _portable(args.archive, args.sha, args.commit, args.schema).target()
        else:
            candidate = _checked(args)
            result = candidate_info(candidate) if args.command == "verify" else stage(candidate, args.output)
        print("RUST_CANDIDATE_" + args.command.upper().replace("-", "_") + " " +
              json.dumps(result, ensure_ascii=False, sort_keys=True, separators=(",", ":")))
        return 0
    except (contract.CandidateError, OSError, ValueError) as error:
        print("Rust candidate refused: " + str(error), file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
