"""Create/read a complete new Full or Update delivery directory.

The software candidate and its exact fifteen-file Portable stay byte-for-byte
unchanged. Full adds an independently pinned current collection; Update never
contains collection files. Full semantic verification executes only the
companion bytes already verified inside that Portable, with a read-only CLI.
Nothing installs, activates, signs, plays music, or changes an existing profile.
"""
from __future__ import annotations

import argparse
import ctypes
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
from zipfile import BadZipFile, ZipFile
import io

if __package__:
    from . import rust_candidate as candidate
    from . import rust_contract as contract
else:
    import rust_candidate as candidate
    import rust_contract as contract

SCHEMA = "pianino-current-bundle-v1"
PERSONAL_SCHEMA = "pianino-current-bundle-v2"
DELIVERY_SCHEMA = "pianino-rust-delivery-v1"
MANIFEST = "current-bundle.json"
ARCHIVE = "current.pianino.zip"
SOFTWARE = "software.candidate.zip"
RESOURCE_DIRECTORY = "resources/current-bundle"
MAX_MANIFEST = 512 << 10
MAX_ARCHIVE = 256 << 20
MAX_SOFTWARE = MAX_ARCHIVE + (256 << 10)
MAX_TRACKS = 1024
MAX_FILES = 3073
MAX_PERSONAL_FILES = 20001
MUSIC_MANIFEST = "music-transfer.manifest"


def _json(value):
    # The Rust reader requires this field order, compact UTF-8 and one LF.
    return (json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n").encode()


def _fields(value, names, label):
    contract.require(type(value) is dict and set(value) == set(names), label)


def _number(value, maximum, label):
    contract.require(type(value) is int and 0 < value <= maximum, label)
    return value


def _pin(value):
    _fields(value, ("schema", "manifest_bytes", "manifest_sha256"), "invalid current bundle pin")
    contract.require(value["schema"] in (SCHEMA, PERSONAL_SCHEMA), "unsupported current bundle schema")
    return {"schema": value["schema"],
            "manifest_bytes": _number(value["manifest_bytes"], MAX_MANIFEST, "manifest byte limit"),
            "manifest_sha256": contract.hex_value(value["manifest_sha256"], 64, "invalid manifest SHA")}


def package_pin(build, *, required=True):
    contract.require(0 < len(build) <= contract.PAYLOAD_LIMITS["build.json"], "build metadata byte limit")
    value = contract.read_json(build).get("current_bundle")
    if value is None:
        contract.require(not required, "Portable has no pinned current bundle")
        return None
    return _pin(value)


def _path_limit(path):
    contract.require(isinstance(path, str), "invalid resource path")
    if path == "library.json":
        return 16 << 20
    if re.fullmatch(r"songs/[0-9a-f]{32}\.(?:autoplay|mid|midi|pianino|txt)", path):
        return 32 << 20
    if re.fullmatch(r"originals/[0-9a-f]{64}\.mid", path):
        return 32 << 20
    if re.fullmatch(r"covers/[0-9a-f]{32}\.image", path):
        return 2 << 20
    raise contract.CandidateError("resource path outside the closed current bundle inventory")


def _music_path_limit(path, *, manifest=True):
    """The closed music-transfer inventory; no executable or settings paths."""
    contract.require(type(path) is str, "invalid music resource path")
    fixed = {"library.pianino.zip": 128 << 20, "legacy-preservation.v1.zip": 98 << 20,
             "music-transfer.txt": 8 << 20, "source/library.json": 8 << 20,
             "source/workspace.json": 4 << 20}
    if manifest:
        fixed[MUSIC_MANIFEST] = 4 << 20
    if path in fixed:
        return fixed[path]
    if re.fullmatch(r"source/original-midi/[0-9a-f]{64}\.mid", path):
        return 128 << 20
    if re.fullmatch(r"source/metadata/[0-9a-f]{64}\.json(?:\.bak)?", path):
        return 32768
    if re.fullmatch(r"source/metadata/covers/user-[0-9a-f]{64}-[0-9a-f]{16}\.image", path):
        return 2 << 20
    if re.fullmatch(r"source/cache/covers/auto-[0-9a-f]{64}-[0-9a-f]{16}\.image", path):
        return 2 << 20
    raise contract.CandidateError("resource path outside the closed music-transfer inventory")


def _zero_number(value, maximum, label):
    contract.require(type(value) is int and 0 <= value <= maximum, label)
    return value


def resource_manifest(raw):
    contract.require(0 < len(raw) <= MAX_MANIFEST, "resource manifest byte limit")
    value = contract.read_json(raw)
    personal = value.get("schema") == PERSONAL_SCHEMA
    extra = ("trash", "optional_auto_missing", "package_manifest_sha256") if personal else ()
    _fields(value, ("schema", "archive", "archive_bytes", "archive_sha256", "tracks", *extra, "files"),
            "invalid resource manifest fields")
    contract.require(value["schema"] in (SCHEMA, PERSONAL_SCHEMA) and value["archive"] == ARCHIVE,
                     "resource manifest identity")
    result = {"schema": value["schema"], "archive": ARCHIVE,
              "archive_bytes": _number(value["archive_bytes"], MAX_ARCHIVE, "resource archive byte limit"),
              "archive_sha256": contract.hex_value(value["archive_sha256"], 64, "invalid archive SHA"),
              "tracks": _number(value["tracks"], MAX_TRACKS, "resource track limit")}
    if personal:
        result.update(trash=_zero_number(value["trash"], 10000, "resource trash limit"),
            optional_auto_missing=_zero_number(value["optional_auto_missing"], result["tracks"],
                                              "optional automatic cover count"),
            package_manifest_sha256=contract.hex_value(value["package_manifest_sha256"], 64,
                                                       "invalid music package SHA"))
    result["files"] = []
    contract.require(type(value["files"]) is list
                     and (4 if personal else 2) <= len(value["files"]) <= (MAX_PERSONAL_FILES if personal else MAX_FILES),
                     "resource file count")
    previous, total = "", 0
    for item in value["files"]:
        _fields(item, ("path", "bytes", "sha256"), "invalid resource member fields")
        path = item["path"]
        size = _number(item["bytes"], _music_path_limit(path) if personal else _path_limit(path),
                       "resource member byte limit")
        sha = contract.hex_value(item["sha256"], 64, "invalid resource member SHA")
        contract.require(previous < path, "resource paths must be unique and sorted")
        original_prefix = "source/original-midi/" if personal else "originals/"
        if path.startswith(original_prefix):
            contract.require(path[len(original_prefix):-4] == sha, "original MIDI filename and content pin differ")
        total += size
        contract.require(total <= MAX_ARCHIVE, "expanded resource byte limit")
        result["files"].append({"path": path, "bytes": size, "sha256": sha})
        previous = path
    paths = {item["path"] for item in result["files"]}
    required = {MUSIC_MANIFEST, "library.pianino.zip", "music-transfer.txt", "source/library.json"} if personal else {"library.json"}
    contract.require(required <= paths, "current bundle library or music origin is missing")
    if personal:
        contract.require(("legacy-preservation.v1.zip" in paths) == (result["trash"] > 0),
                         "saved trash archive does not match declared scope")
        package = next(item for item in result["files"] if item["path"] == MUSIC_MANIFEST)
        contract.require(package["sha256"] == result["package_manifest_sha256"], "music package manifest pin differs")
    contract.require(raw == _json(result), "noncanonical resource manifest")
    return result


def _music_structure(manifest, files):
    """Check retained source bindings; the native companion validates music semantics."""
    raw = files[MUSIC_MANIFEST]
    contract.require(contract.digest(raw) == manifest["package_manifest_sha256"], "music origin identity differs")
    retained = {name: data for name, data in files.items() if name != MUSIC_MANIFEST}
    expected = ("PIANINO-MUSIC-TRANSFER-1\nscope=music-only\n"
                f"tracks={manifest['tracks']}\ntrash={manifest['trash']}\n"
                f"optional_auto_missing={manifest['optional_auto_missing']}\nfiles={len(retained)}\n")
    for name, data in sorted(retained.items()):
        contract.require(0 < len(data) <= _music_path_limit(name, manifest=False), "music source length differs")
        expected += f"file={name};bytes={len(data)};sha256={contract.digest(data)}\n"
    expected += "END-PIANINO-MUSIC-TRANSFER-1\n"
    contract.require(raw == expected.encode("ascii"), "retained music manifest or source inventory differs")
    library = files["library.pianino.zip"]
    try:
        with ZipFile(io.BytesIO(library)) as archive:
            names = archive.namelist()
            contract.require(2 <= len(names) <= MAX_FILES, "active music member count")
            limits = {name: _path_limit(name) for name in names}
        active = contract.archive_files(library, limits, expanded_limit=128 << 20)
    except (BadZipFile, RuntimeError, NotImplementedError, EOFError) as error:
        raise contract.CandidateError("invalid retained active library") from error
    contract.require("library.json" in active, "retained active index missing")
    return active


def inspect_resources(build, manifest_raw, archive_raw):
    """Bounded structural readback; semantic acceptance still requires the CLI."""
    pin = package_pin(build)
    contract.require(pin["manifest_bytes"] == len(manifest_raw)
                     and pin["manifest_sha256"] == contract.digest(manifest_raw), "Portable resource pin mismatch")
    manifest = resource_manifest(manifest_raw)
    contract.require(pin["schema"] == manifest["schema"], "resource schema differs from Portable pin")
    contract.require(len(archive_raw) == manifest["archive_bytes"]
                     and contract.digest(archive_raw) == manifest["archive_sha256"], "resource archive pin mismatch")
    files = contract.archive_files(archive_raw, {item["path"]: item["bytes"] for item in manifest["files"]})
    for item in manifest["files"]:
        raw = files[item["path"]]
        contract.require(len(raw) == item["bytes"] and contract.digest(raw) == item["sha256"],
                         "resource archive member pin mismatch")
    personal = manifest["schema"] == PERSONAL_SCHEMA
    active = _music_structure(manifest, files) if personal else files
    result = {"manifest_sha256": pin["manifest_sha256"], "archive_sha256": manifest["archive_sha256"],
              "tracks": manifest["tracks"], "originals": sum(p.startswith("originals/") for p in active),
              "covers": sum(p.startswith("covers/") for p in active)}
    if personal:
        result.update(trash=manifest["trash"], optional_auto_missing=manifest["optional_auto_missing"],
            metadata_files=sum(bool(re.fullmatch(r"source/metadata/[0-9a-f]{64}\.json(?:\.bak)?", p)) for p in files),
            package_manifest_sha256=manifest["package_manifest_sha256"])
    result["bytes"] = sum(map(len, files.values()))
    return result


def _semantic_report(raw, summary):
    header = "PNCURRENT2" if "package_manifest_sha256" in summary else "PNCURRENT1"
    expected = header + "\n" + "".join(f"{key}={value}\n" for key, value in summary.items())
    expected += f"published=false\nEND {header}\n"
    contract.require(raw == expected.encode("ascii"), "current bundle semantic receipt mismatch")


def _semantic_verify(worker, build, manifest_raw, archive_raw, summary):
    """No arbitrary executable path or caller-supplied successful receipt."""
    contract._pe(worker)
    contract.require(contract.read_json(build).get("recognition_worker_sha256") == contract.digest(worker),
                     "semantic worker differs from Portable companion")
    with tempfile.TemporaryDirectory(prefix="pianino-current-verify-") as directory:
        folder = Path(directory)
        inputs = {"pianino-profile.exe": worker, "build.json": build,
                  MANIFEST: manifest_raw, ARCHIVE: archive_raw}
        for name, raw in inputs.items():
            _write_new(folder / name, raw)
        command = [str(folder / "pianino-profile.exe"), "--verify-current-bundle",
                   str(folder / "build.json"), str(folder / MANIFEST), str(folder / ARCHIVE)]
        try:
            result = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True,
                                    timeout=60, check=False, cwd=folder)
        except (OSError, subprocess.TimeoutExpired) as error:
            raise contract.CandidateError("packaged Windows companion could not verify within 60 seconds") from error
        contract.require(result.returncode == 0 and result.stderr == b"" and len(result.stdout) <= 4096,
                         "packaged companion refused current bundle verification")
        _semantic_report(result.stdout, summary)
        for name, raw in inputs.items():
            contract.require(contract.bounded_file(folder / name, len(raw)) == raw,
                             "read-only semantic verification changed an input")


def _ordinary(path):
    candidate._ordinary_directory(path)
    return [(folder, folder.stat().st_dev, folder.stat().st_ino)
            for folder in (Path(path).absolute(), *Path(path).absolute().parents)]


def _unchanged(guards):
    for path, device, inode in guards:
        meta = path.lstat()
        contract.require(stat.S_ISDIR(meta.st_mode) and not getattr(meta, "st_file_attributes", 0) & 0x400
                         and (meta.st_dev, meta.st_ino) == (device, inode), "directory identity changed")


def _closed_directory(path, expected):
    guards = _ordinary(path)
    contract.require({entry.name for entry in Path(path).iterdir()} == set(expected), "incomplete or extra delivery members")
    for name, directory in expected.items():
        meta = (Path(path) / name).lstat()
        contract.require((stat.S_ISDIR(meta.st_mode) if directory else stat.S_ISREG(meta.st_mode))
                         and not getattr(meta, "st_file_attributes", 0) & 0x400, "redirected delivery member")
    _unchanged(guards)
    return guards


def prepared_resources(directory):
    directory = Path(directory)
    guards = _closed_directory(directory, {MANIFEST: False, ARCHIVE: False})
    manifest = contract.bounded_file(directory / MANIFEST, MAX_MANIFEST)
    archive = contract.bounded_file(directory / ARCHIVE, MAX_ARCHIVE)
    _unchanged(guards)
    return manifest, archive


def pin_prepared(build, directory, worker):
    """Portable-build glue: derive a pin only after actual semantic validation."""
    manifest, archive = prepared_resources(directory)
    resource = resource_manifest(manifest)
    pin = {"schema": resource["schema"], "manifest_bytes": len(manifest), "manifest_sha256": contract.digest(manifest)}
    value = contract.read_json(build)
    existing = package_pin(build, required=False)
    contract.require(existing is None or existing == pin, "cannot replace an already pinned current bundle")
    value["current_bundle"] = pin
    updated = _json(value)
    summary = inspect_resources(updated, manifest, archive)
    _semantic_verify(worker, updated, manifest, archive, summary)
    return updated


def delivery_bytes(kind, software, pin):
    contract.require(kind in ("full", "update") and (kind == "full") == (pin is not None), "delivery role/resource mismatch")
    return _json({"schema": DELIVERY_SCHEMA, "kind": kind, "software_file": SOFTWARE,
                  "software_bytes": _number(len(software), MAX_SOFTWARE, "software candidate byte limit"),
                  "software_sha256": contract.digest(software), "current_bundle": _pin(pin) if pin is not None else None})


def _checked_candidate(path, expected_sha, commit, kind, previous, previous_sequence, minimum_sequence):
    contract.hex_value(commit, 40, "invalid expected source commit")
    value = contract.read_candidate(path, expected_sha, expected_commit=commit, previous=previous,
                                    previous_sequence=previous_sequence, minimum_sequence=minimum_sequence)
    contract.require(value.manifest["kind"] == kind, "software candidate and delivery role differ")
    contract.require(value.portable.schema == contract.CURRENT_SCHEMA, "delivery requires the fifteen-file Portable")
    return value


def _write_new(path, raw):
    with Path(path).open("xb") as stream:
        stream.write(raw)
        stream.flush()
        os.fsync(stream.fileno())


def _move_new(source, target):
    # os.replace/rename on POSIX can replace an existing empty directory.
    # Use the OS no-replacement operation, and fail closed if unavailable.
    if sys.platform == "win32":
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        move = kernel.MoveFileExW
        move.argtypes, move.restype = [ctypes.c_wchar_p, ctypes.c_wchar_p, ctypes.c_ulong], ctypes.c_int
        if not move(str(source), str(target), 8):
            raise ctypes.WinError(ctypes.get_last_error())
    elif sys.platform.startswith("linux"):
        library = ctypes.CDLL(None, use_errno=True)
        try:
            move = library.renameat2
        except AttributeError as error:
            raise contract.CandidateError("atomic directory publication is unavailable") from error
        move.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint]
        move.restype = ctypes.c_int
        if move(-100, os.fsencode(source), -100, os.fsencode(target), 1):
            error = ctypes.get_errno()
            raise OSError(error, os.strerror(error), str(target))
    else:
        raise contract.CandidateError("atomic directory publication is unsupported on this OS")


def _readback(folder, files):
    full = any(name.startswith("resources/") for name in files)
    guards = _closed_directory(folder, {"delivery.json": False, SOFTWARE: False, **({"resources": True} if full else {})})
    if full:
        guards += _closed_directory(folder / "resources", {"current-bundle": True})
        guards += _closed_directory(folder / RESOURCE_DIRECTORY, {MANIFEST: False, ARCHIVE: False})
    for name, raw in files.items():
        contract.require(contract.bounded_file(folder / name, len(raw)) == raw, "delivery readback differs")
    _unchanged(guards)


def _publish(output, files):
    output = Path(output).absolute()
    guards = _ordinary(output.parent)
    contract.require(not os.path.lexists(output), "delivery output already exists")
    with tempfile.TemporaryDirectory(prefix=".pianino-delivery-", dir=output.parent) as directory:
        stage = Path(directory)
        if any(name.startswith("resources/") for name in files):
            (stage / RESOURCE_DIRECTORY).mkdir(parents=True)
        for name, raw in files.items():
            _write_new(stage / name, raw)
        _readback(stage, files)
        _unchanged(guards)
        _move_new(stage, output)
        _readback(output, files)
        _unchanged(guards)


def create(kind, software_path, expected_sha, commit, output, *, resources=None,
           previous=None, previous_sequence=None, minimum_sequence=0):
    contract.require(kind in ("full", "update"), "invalid delivery role")
    contract.require((kind == "full") == (resources is not None), "Full needs resources; Update forbids resources")
    # Reject collisions before executing even the read-only semantic command.
    _ordinary(Path(output).parent)
    contract.require(not os.path.lexists(output), "delivery output already exists")
    checked = _checked_candidate(software_path, expected_sha, commit, kind, previous, previous_sequence, minimum_sequence)
    files, pin, summary = {SOFTWARE: checked.raw}, None, None
    if resources is not None:
        manifest, archive = prepared_resources(resources)
        contract.require(not Path(output).absolute().is_relative_to(Path(resources).absolute()),
                         "delivery output must be outside the prepared resource directory")
        build = checked.portable.files["build.json"]
        summary = inspect_resources(build, manifest, archive)
        _semantic_verify(checked.portable.files["pianino-profile.exe"], build, manifest, archive, summary)
        pin = package_pin(build)
        files.update({f"{RESOURCE_DIRECTORY}/{MANIFEST}": manifest, f"{RESOURCE_DIRECTORY}/{ARCHIVE}": archive})
    files["delivery.json"] = delivery_bytes(kind, checked.raw, pin)
    _publish(output, files)
    return {"schema": DELIVERY_SCHEMA, "kind": kind, "passed": True, "software_sha256": checked.sha256,
            "current_bundle": pin, "semantic_summary": summary, "files": sorted(files),
            "signed": False, "installed": False, "activated": False, "full_release_accepted": False}


def verify(directory, expected_sha, commit, kind, *, previous=None, previous_sequence=None, minimum_sequence=0):
    directory = Path(directory)
    contract.require(kind in ("full", "update"), "invalid delivery role")
    guards = _closed_directory(directory, {"delivery.json": False, SOFTWARE: False,
                                           **({"resources": True} if kind == "full" else {})})
    checked = _checked_candidate(directory / SOFTWARE, expected_sha, commit, kind, previous, previous_sequence, minimum_sequence)
    pin, summary = None, None
    if kind == "full":
        guards += _closed_directory(directory / "resources", {"current-bundle": True})
        guards += _closed_directory(directory / RESOURCE_DIRECTORY, {MANIFEST: False, ARCHIVE: False})
        manifest, archive = prepared_resources(directory / RESOURCE_DIRECTORY)
        build = checked.portable.files["build.json"]
        summary = inspect_resources(build, manifest, archive)
        pin = package_pin(build)
    raw = contract.bounded_file(directory / "delivery.json", 4096)
    contract.require(raw == delivery_bytes(kind, checked.raw, pin), "delivery metadata differs from verified inputs")
    if kind == "full":
        _semantic_verify(checked.portable.files["pianino-profile.exe"], build, manifest, archive, summary)
    _unchanged(guards)
    return {"schema": DELIVERY_SCHEMA, "kind": kind, "passed": True, "software_sha256": checked.sha256,
            "current_bundle": pin, "semantic_summary": summary}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=("create", "verify"))
    parser.add_argument("kind", choices=("full", "update"))
    parser.add_argument("source", type=Path, help="candidate ZIP for create, delivery directory for verify")
    parser.add_argument("--software-sha256", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--resources", type=Path, help="prepared current bundle directory; create Full only")
    parser.add_argument("--previous-full", type=Path)
    parser.add_argument("--previous-sha256")
    parser.add_argument("--previous-commit")
    parser.add_argument("--minimum-sequence", type=int, default=0)
    args = parser.parse_args()
    try:
        previous = None
        supplied = (args.previous_full, args.previous_sha256, args.previous_commit)
        contract.require(all(item is not None for item in supplied) if args.kind == "update"
                         else all(item is None for item in supplied), "Update needs an independently pinned previous Full")
        if args.kind == "update":
            previous = contract.read_candidate(args.previous_full, args.previous_sha256, expected_commit=args.previous_commit)
        options = {"previous": previous.portable if previous else None,
                   "previous_sequence": previous.manifest["release_sequence"] if previous else None,
                   "minimum_sequence": args.minimum_sequence}
        if args.operation == "create":
            contract.require(args.output is not None, "create requires a new output directory")
            result = create(args.kind, args.source, args.software_sha256, args.commit, args.output,
                            resources=args.resources, **options)
        else:
            contract.require(args.output is None and args.resources is None, "verify does not accept output/resources")
            result = verify(args.source, args.software_sha256, args.commit, args.kind, **options)
        print(json.dumps(result, ensure_ascii=False, sort_keys=True))
    except (contract.CandidateError, OSError) as error:
        print(f"current delivery refused: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
