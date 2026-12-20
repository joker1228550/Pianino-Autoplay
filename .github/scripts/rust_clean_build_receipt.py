#!/usr/bin/env python3
"""Read real clean-build artifacts. Raw differences are never normalized away.

This is a build comparison, not a Portable, UI, inference or release receipt.
The command-line reader binds both replicas to its own immutable checkout.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath, PureWindowsPath
import re
import stat
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "Release3187Package"))
from rust_contract import BANK_SHA256, FONT_ASSETS, LOADER_SHA256

SCHEMA = "pianino.clean-build.collection.v1"
REVIEW_SCHEMA = "pianino.clean-build.comparison.v1"
BUILD = ["cargo", "build", "--frozen", "--release", "--bin", "pianino-probe",
         "--bin", "pianino-neon", "--bin", "pianino-recognize", "--bin", "pianino-profile"]
BINARIES = ("pianino-neon.exe", "pianino-profile.exe", "pianino-probe.exe", "pianino-recognize.exe")
MSVC_CONFIG = b'[target.x86_64-pc-windows-msvc]\nrustflags = ["-C", "link-arg=/Brepro"]\n'
SOURCE_ASSETS = {
    "version": "3.18.7.0",
    "tree_sha256": "0a8b1616f51b79963863b196d41e4084b274f76728786f52c0f69063b36b0909",
    "compressed_bank_sha256": "14304bdf2a67f2f00caf27379988076df5b05b5d60930e2689b51ad516866a76",
}
SCOPE = {
    "build_only": True, "unsigned_application_binaries": True,
    "ui_executed": False, "inference_executed": False, "physical_devices_tested": False,
    "portable_packaged": False, "full_update_compared": False,
    "publisher_signature_verified": False, "published": False, "full_release_accepted": False,
}
CLEAN = {
    "target_absent_before": True, "restore_root_absent_before": True,
    "git_clean_before": True, "git_clean_after": True, "build_cache_restored": False,
    "dependency_sources": "workspace-and-vendored-only", "forbidden_overrides": [],
}
VARIABLES = ("PATH", "LIB", "LIBPATH", "INCLUDE", "VCINSTALLDIR", "VCToolsInstallDir",
             "WindowsSdkDir", "WindowsSDKVersion", "RUSTUP_TOOLCHAIN", "CARGO_HOME",
             "RUSTUP_HOME", "PROCESSOR_ARCHITECTURE", "SYSTEMROOT", "TEMP", "TMP",
             "VSINSTALLDIR", "VCToolsVersion", "WindowsSdkVerBinPath", "UniversalCRTSdkDir",
             "UCRTVersion", "WindowsSdkBinPath", "WindowsSDKLibVersion", "VSCMD_ARG_TGT_ARCH",
             "VSCMD_ARG_HOST_ARCH", "PreferredToolArchitecture", "LANG", "LC_ALL", "TZ",
             "LC_CTYPE", "LC_COLLATE", "LC_NUMERIC", "LC_TIME", "LC_MONETARY", "LC_MESSAGES")
ENVIRONMENT_KEYS = {"image_os", "image_version", "os_version", "architecture", "python_version",
                    "python_executable", "workspace", "runner_temp", "rustc_verbose",
                    "cargo_verbose", "rust_cfg", "variables", "rust_toolchain", "msvc_sdk", "windows_locale",
                    "windows_sdk_components"}
SOURCE_PREFIXES = ("rust/crates/", "rust/vendor/", "Release3187Upgrade/Current/")
SOURCE_EXACT = {
    "rust/Cargo.toml", "rust/Cargo.lock", "rust/rust-toolchain.toml", "rust/.cargo/config.toml",
    ".github/workflows/pianino-rust3187-reference.yml", ".github/workflows/pianino-clean-build.yml",
    ".github/scripts/rust_clean_build.py", ".github/scripts/rust_clean_build_receipt.py",
    ".github/scripts/test_rust_clean_build_receipt.py", "Release3187Package/rust_contract.py",
    "rust/baseline/tools/webview2_loader.py", "rust/reference/sources.sha256",
}
MAX_TOTAL = 384 << 20


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def descriptor(raw):
    return {"bytes": len(raw), "sha256": digest(raw)}


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode("utf-8")


def exact(left, right):
    # Python otherwise considers True == 1 and False == 0.
    return json_bytes(left) == json_bytes(right)


def _pairs(items):
    value = {}
    for key, item in items:
        require(key not in value, "duplicate JSON key: " + key)
        value[key] = item
    return value


def parse_json(raw):
    require(len(raw) <= 8 << 20, "oversized JSON receipt")
    return json.loads(raw.decode("utf-8"), object_pairs_hook=_pairs,
                      parse_constant=lambda value: require(False, "non-finite JSON: " + value))


def regular(path):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and not path.is_symlink()
            and not (getattr(info, "st_file_attributes", 0) & 0x400), "non-regular file: " + str(path))
    return info.st_size


def bounded(path, limit):
    require(regular(path) <= limit, "oversized file: " + str(path))
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    require(len(raw) <= limit, "file grew beyond limit: " + str(path))
    return raw


def safe_name(name):
    require(isinstance(name, str) and name and "\\" not in name and ":" not in name
            and not any(ord(char) < 32 for char in name), "invalid relative path")
    path = PurePosixPath(name)
    require(not path.is_absolute() and str(path) == name
            and all(part not in ("", ".", "..") for part in path.parts), "unsafe relative path: " + name)
    return name


def validate_descriptors(items, *, git=False):
    require(isinstance(items, dict) and 0 < len(items) <= 12000, "invalid descriptor inventory")
    for name, pin in items.items():
        safe_name(name)
        fields = {"bytes", "sha256", "git_blob"} if git else {"bytes", "sha256"}
        require(isinstance(pin, dict) and set(pin) == fields, "invalid descriptor: " + name)
        require(type(pin["bytes"]) is int and 0 <= pin["bytes"] <= 1 << 32
                and isinstance(pin["sha256"], str) and re.fullmatch("[0-9a-f]{64}", pin["sha256"]),
                "invalid size or hash: " + name)
        if git:
            require(isinstance(pin["git_blob"], str) and re.fullmatch("[0-9a-f]{40}", pin["git_blob"]),
                    "invalid Git blob: " + name)


def source_inventory(repo, commit):
    """Verify working bytes against tracked blobs, then hash the build closure.

    The whole Git tree ID also binds recovery overlays. Only the bounded Rust
    build closure is expanded into individual SHA-256 entries in the receipt.
    """
    def git(*args):
        return subprocess.check_output(["git", "-C", str(repo), *args])
    require(git("rev-parse", "HEAD").decode().strip() == commit, "reader checkout is not the exact source commit")
    require(git("rev-parse", "--show-object-format").decode().strip() == "sha1", "unsupported Git object format")
    require(not git("status", "--porcelain", "--untracked-files=no"), "tracked source is dirty")
    files = {}
    for entry in git("ls-tree", "-r", "-z", "HEAD").split(b"\0"):
        if not entry:
            continue
        header, encoded_name = entry.split(b"\t", 1)
        name = encoded_name.decode("utf-8")
        if name not in SOURCE_EXACT and not name.startswith(SOURCE_PREFIXES):
            continue
        mode, kind, blob = header.decode("ascii").split()
        safe_name(name)
        require(mode in ("100644", "100755") and kind == "blob", "linked or special source: " + name)
        raw = bounded(repo / name, 64 << 20)
        actual_blob = hashlib.sha1(b"blob " + str(len(raw)).encode("ascii") + b"\0" + raw).hexdigest()
        require(actual_blob == blob, "source bytes differ from committed blob: " + name)
        files[name] = {**descriptor(raw), "git_blob": blob}
    require(SOURCE_EXACT <= set(files), "incomplete clean-build source closure")
    validate_descriptors(files, git=True)
    command = " ".join(BUILD)
    require((repo / ".github/workflows/pianino-rust3187-reference.yml").read_text(encoding="utf-8").count(command) == 1,
            "main release build command changed; review the comparison configuration")
    require('channel = "1.88.0"' in (repo / "rust/rust-toolchain.toml").read_text(encoding="utf-8"),
            "Rust toolchain pin changed")
    require(bounded(repo / "rust/.cargo/config.toml", 4096) == MSVC_CONFIG,
            "reviewed common MSVC link configuration differs")
    require("source = " not in (repo / "rust/Cargo.lock").read_text(encoding="utf-8"),
            "external Cargo dependency source requires an explicit reproducibility policy")
    return {"commit": commit, "tree": git("rev-parse", "HEAD^{tree}").decode().strip(), "files": files}


def resource_pins(repo):
    pins = {"resources/bank.bin": {"sha256": BANK_SHA256},
            "resources/WebView2Loader.dll": {"bytes": 195424, "sha256": LOADER_SHA256}}
    pins.update({"resources/" + name: pin for name, pin in FONT_ASSETS.items()})
    for package, names in {
        "webview2-loader": ("UPSTREAM.json", "LICENSE.txt"),
        "lewton": ("UPSTREAM.json", "LICENSE"),
        "byteorder": ("UPSTREAM.json", "COPYING", "LICENSE-MIT", "UNLICENSE"),
        "tinyvec": ("UPSTREAM.json", "LICENSE-APACHE.md", "LICENSE-MIT.md", "LICENSE-ZLIB.md"),
        "tinyvec_macros": ("UPSTREAM.json", "LICENSE-APACHE.md", "LICENSE-MIT.md", "LICENSE-ZLIB.md"),
    }.items():
        for name in names:
            pins[f"resources/licenses/{package}/{name}"] = descriptor(bounded(repo / "rust/vendor" / package / name, 1 << 20))
    return pins


def payload_limits(pins):
    return {**{"bin/" + name: 64 << 20 for name in BINARIES},
            **{name: (128 << 20 if name == "resources/bank.bin" else 2 << 20) for name in pins}}


def file_inventory(folder):
    require(folder.is_dir() and not folder.is_symlink()
            and not (getattr(folder.lstat(), "st_file_attributes", 0) & 0x400), "artifact root is missing or linked")
    files, directories = set(), set()
    for base, dirs, names in os.walk(folder, followlinks=False):
        for name in dirs:
            path = Path(base) / name
            info = path.lstat()
            require(not path.is_symlink() and stat.S_ISDIR(info.st_mode)
                    and not (getattr(info, "st_file_attributes", 0) & 0x400), "linked artifact directory")
            directories.add(path.relative_to(folder).as_posix())
        for name in names:
            path = Path(base) / name
            regular(path)
            files.add(safe_name(path.relative_to(folder).as_posix()))
    return files, directories


def pe_details(raw):
    """Report PE fields without rewriting timestamp, checksum, debug or resource bytes."""
    require(len(raw) >= 64 and raw[:2] == b"MZ", "application binary is not a PE file")
    offset = struct.unpack_from("<I", raw, 60)[0]
    require(64 <= offset <= len(raw) - 24 and raw[offset:offset + 4] == b"PE\0\0", "invalid PE header")
    machine, count, timestamp, _, _, optional_size, flags = struct.unpack_from("<HHIIIHH", raw, offset + 4)
    optional = offset + 24
    require(machine == 0x8664 and 1 <= count <= 96 and optional_size >= 152
            and optional + optional_size + count * 40 <= len(raw), "invalid x64 PE section headers")
    require(flags & 2 and not flags & 0x2000 and struct.unpack_from("<H", raw, optional)[0] == 0x20B,
            "expected an executable x64 PE32+ application")
    directory_count = struct.unpack_from("<I", raw, optional + 108)[0]
    require(5 <= directory_count <= 16 and optional_size >= 112 + directory_count * 8, "invalid PE data directory")
    certificate = struct.unpack_from("<II", raw, optional + 112 + 4 * 8)
    require(certificate == (0, 0), "application is signed; this gate compares unsigned build outputs")
    headers_size = struct.unpack_from("<I", raw, optional + 60)[0]
    require(optional + optional_size + count * 40 <= headers_size <= len(raw), "invalid PE header size")
    sections, ranges = [], []
    for index in range(count):
        start = optional + optional_size + index * 40
        name = raw[start:start + 8].rstrip(b"\0").decode("ascii", errors="backslashreplace")
        virtual_size, rva, size, position = struct.unpack_from("<IIII", raw, start + 8)
        require(position <= len(raw) and size <= len(raw) - position, "PE section exceeds the actual file")
        if size:
            require(position >= headers_size and all(position + size <= a or position >= b for a, b in ranges),
                    "overlapping PE sections")
            ranges.append((position, position + size))
        sections.append({"name": name, "virtual_size": virtual_size, "rva": rva,
                         "offset": position, "bytes": size, "sha256": digest(raw[position:position + size])})
    debug, fields = [], [{"name": "COFF.TimeDateStamp", "offset": offset + 8, "bytes": 4}]
    if directory_count > 6:
        rva, length = struct.unpack_from("<II", raw, optional + 112 + 6 * 8)
        require((rva == 0) == (length == 0) and length <= 28 * 32 and length % 28 == 0, "invalid PE debug directory size")
        if length:
            locations = [s["offset"] + rva - s["rva"] for s in sections
                         if s["rva"] <= rva and rva + length <= s["rva"] + s["bytes"]]
            require(len(locations) == 1, "unmapped or ambiguous PE debug directory")
            for index in range(length // 28):
                at = locations[0] + index * 28
                _, stamp, major, minor, kind, size, address, pointer = struct.unpack_from("<IIHHIIII", raw, at)
                require(pointer <= len(raw) and size <= len(raw) - pointer, "PE debug record exceeds file")
                body = raw[pointer:pointer + size]
                row = {"index": index, "type": kind, "directory_offset": at, "timestamp": stamp,
                       "data_offset": pointer, "data_size": size, "data_sha256": digest(body)}
                fields.append({"name": f"DebugDirectory[{index}].TimeDateStamp", "offset": at + 4, "bytes": 4})
                if kind == 2 and body.startswith(b"RSDS"):
                    require(25 <= len(body) <= 4096 and body.endswith(b"\0"), "invalid bounded CodeView RSDS data")
                    row.update(signature="RSDS", guid=body[4:20].hex(), age=struct.unpack_from("<I", body, 20)[0],
                               pdb_path=body[24:-1].decode("utf-8", errors="backslashreplace"))
                    fields.append({"name": f"CodeView[{index}].Guid", "offset": pointer + 4, "bytes": 16})
                debug.append(row)
    return {"timestamp": timestamp, "checksum": struct.unpack_from("<I", raw, optional + 64)[0],
            "image_base": struct.unpack_from("<Q", raw, optional + 24)[0],
            "subsystem": struct.unpack_from("<H", raw, optional + 68)[0],
            "security_directory": list(certificate), "sections": sections,
            "debug_records": debug, "diagnostic_fields": fields}


def diagnose_pe_difference(left, right):
    """Classify every actual differing byte, but never grant a byte exemption."""
    a, b = pe_details(left), pe_details(right)
    fields = a["diagnostic_fields"] if a["diagnostic_fields"] == b["diagnostic_fields"] else []
    covered = {offset for item in fields for offset in range(item["offset"], item["offset"] + item["bytes"])}
    total, outside, sample = 0, 0, []
    for offset, (x, y) in enumerate(zip(left, right)):
        if x != y:
            total += 1
            if offset not in covered:
                outside += 1
                if len(sample) < 64:
                    sample.append(offset)
    return {"a": a, "b": b, "different_bytes": total, "length_delta": len(right) - len(left),
            "diagnosed_metadata_fields": fields, "outside_metadata_count": outside,
            "outside_metadata_offset_sample": sample, "normalization_applied": False,
            "raw_equal": left == right}


def validate_environment(environment):
    require(isinstance(environment, dict) and set(environment) == ENVIRONMENT_KEYS, "environment schema differs")
    for name in ENVIRONMENT_KEYS - {"variables", "rust_toolchain", "msvc_sdk", "windows_locale", "windows_sdk_components"}:
        require(isinstance(environment[name], str) and 0 < len(environment[name]) <= 65536, "missing environment field: " + name)
    require(environment["image_os"] == "win22" and environment["architecture"].lower() in ("amd64", "x86_64"),
            "expected Windows Server 2022 x64 runner")
    require(environment["rustc_verbose"].startswith("rustc 1.88.0 ")
            and "\nhost: x86_64-pc-windows-msvc\n" in environment["rustc_verbose"]
            and "\nrelease: 1.88.0\n" in environment["rustc_verbose"], "exact Rust 1.88.0 MSVC compiler required")
    require(environment["cargo_verbose"].startswith("cargo 1.88.0 "), "exact Cargo 1.88.0 required")
    require(isinstance(environment["variables"], dict) and set(environment["variables"]) == set(VARIABLES)
            and all(isinstance(value, str) and len(value) <= 65536 for value in environment["variables"].values()),
            "environment variable inventory differs")
    locale = environment["windows_locale"]
    require(isinstance(locale, dict) and set(locale) == {"user", "system", "ansi_code_page", "oem_code_page"},
            "Windows locale schema differs")
    require(all(isinstance(locale[name], str) and 1 <= len(locale[name]) < 85
                and not any(ord(char) < 32 for char in locale[name]) for name in ("user", "system")),
            "invalid Windows locale name")
    require(all(type(locale[name]) is int and 1 <= locale[name] <= 65535
                for name in ("ansi_code_page", "oem_code_page")), "invalid Windows code page")
    validate_descriptors(environment["rust_toolchain"])
    validate_descriptors(environment["msvc_sdk"])
    require("bin/rustc.exe" in environment["rust_toolchain"] and "bin/cargo.exe" in environment["rust_toolchain"]
            and any(name.startswith("lib/rustlib/x86_64-pc-windows-msvc/lib/") for name in environment["rust_toolchain"]),
            "incomplete compiler or target-library inventory")
    tools = {name.lower() for name in environment["msvc_sdk"]}
    require(any(name.endswith("/bin/hostx64/x64/link.exe") for name in tools)
            and any("/lib/x64/" in name and name.endswith(".lib") for name in tools)
            and any("/um/x64/" in name and name.endswith(".lib") for name in tools)
            and any("/ucrt/x64/" in name and name.endswith(".lib") for name in tools),
            "incomplete MSVC or Windows SDK inventory")
    components = environment["windows_sdk_components"]
    require(isinstance(components, dict) and 0 < len(components) <= 64, "invalid Windows SDK component catalog")
    complete = False
    for version, families in components.items():
        require(isinstance(version, str) and re.fullmatch(r"10\.\d+\.\d+\.\d+", version)
                and isinstance(families, dict) and set(families) == {"um", "ucrt", "tools"}
                and all(type(value) is bool for value in families.values()), "invalid Windows SDK component entry")
        complete |= families["um"] and families["ucrt"]
        for family, present in families.items():
            prefix = (f"windows-sdk/bin/{version}/x64/" if family == "tools"
                      else f"windows-sdk/lib/{version}/{family}/x64/")
            require(present == any(name.startswith(prefix) for name in tools),
                    "Windows SDK component presence differs from retained inventory: " + version + "/" + family)
    require(complete, "no complete x64 UM/UCRT Windows SDK in the environment")
    for name in tools:
        if name.startswith(("windows-sdk/lib/", "windows-sdk/bin/")):
            require(name.split("/")[2] in components, "Windows SDK version omitted from component catalog")


def expected_commands(environment):
    workspace, temp = PureWindowsPath(environment["workspace"]), PureWindowsPath(environment["runner_temp"])
    python = environment["python_executable"]
    return {
        "prepare": ([python, "Release3187/native.py", "prepare", "--root", str(temp / "pianino-clean-source")], str(workspace)),
        "build": (BUILD, str(workspace / "rust")),
        "loader": ([python, "-B", "rust/baseline/tools/webview2_loader.py", "rust/target/release"], str(workspace)),
    }


def read_replica(folder, expected_replica, expected_source, run, pins):
    data = parse_json(bounded(folder / "collection.json", 8 << 20))
    require(isinstance(data, dict) and set(data) == {"schema", "replica", "run", "machine", "source",
            "environment", "clean", "commands", "source_assets", "files", "logs", "scope"}, "collection schema differs")
    require(data["schema"] == SCHEMA and data["replica"] == expected_replica, "wrong build replica")
    require(exact(data["run"], run) and exact(data["source"], expected_source), "source or workflow run differs")
    require(exact(data["clean"], CLEAN) and exact(data["scope"], SCOPE), "clean-build conditions or scope differ")
    require(data["source_assets"] == SOURCE_ASSETS, "recovered source asset identity differs")
    require(isinstance(data["machine"], dict) and set(data["machine"]) == {"computer_name", "runner_name", "smbios_uuid"}
            and all(isinstance(value, str) and 0 < len(value) <= 256 for value in data["machine"].values()), "missing machine identity")
    require(re.fullmatch("[0-9a-f]{32}", data["machine"]["smbios_uuid"])
            and data["machine"]["smbios_uuid"] not in ("0" * 32, "f" * 32), "invalid SMBIOS VM identity")
    validate_environment(data["environment"])
    expected = expected_commands(data["environment"])
    require(isinstance(data["commands"], dict) and set(data["commands"]) == set(expected), "build command inventory differs")
    for key, (argv, cwd) in expected.items():
        require(data["commands"][key] == {"argv": argv, "cwd": cwd, "exit_code": 0,
                "stdout": f"logs/{key}.stdout.log", "stderr": f"logs/{key}.stderr.log"}
                and type(data["commands"][key]["exit_code"]) is int, "build command differs or failed: " + key)
    validate_descriptors(data["files"])
    validate_descriptors(data["logs"])
    limits = payload_limits(pins)
    require(set(data["files"]) == set(limits), "application/resource inventory differs")
    log_names = {f"logs/{key}.{stream}.log" for key in expected for stream in ("stdout", "stderr")}
    require(set(data["logs"]) == log_names, "raw build log inventory differs")
    actual_files, actual_dirs = file_inventory(folder)
    names = set(limits) | log_names | {"collection.json"}
    directories = {str(parent) for name in names for parent in PurePosixPath(name).parents if str(parent) != "."}
    require(actual_files == names and actual_dirs == directories, "unexpected or missing artifact member")
    actual, pe, total = {}, {}, 0
    for name, limit in {**limits, **{name: 16 << 20 for name in log_names}}.items():
        raw = bounded(folder / name, limit)
        total += len(raw)
        require(total <= MAX_TOTAL, "artifact exceeds expanded byte limit")
        pin = descriptor(raw)
        claimed = data["files"].get(name, data["logs"].get(name))
        require(pin == claimed, "actual retained bytes differ from receipt: " + name)
        if name in pins:
            require(all(pin.get(key) == value for key, value in pins[name].items()), "resource pin differs: " + name)
        if name.startswith("bin/"):
            pe[name] = pe_details(raw)
        actual[name] = pin
    return data, actual, pe


def differences(left, right, prefix=""):
    """Bounded field names; never dump PATH or arbitrary environment values."""
    if left == right:
        return []
    if isinstance(left, dict) and isinstance(right, dict):
        found = []
        for key in sorted(set(left) | set(right)):
            path = prefix + "/" + str(key)
            found.extend(differences(left.get(key), right.get(key), path))
            if len(found) >= 128:
                return found[:128]
        return found
    return [prefix or "/"]


def byte_difference(left, right):
    offsets, count = [], 0
    for offset, (a, b) in enumerate(zip(left, right)):
        if a != b:
            count += 1
            if len(offsets) < 64:
                offsets.append({"offset": offset, "a": a, "b": b})
    return {"different_bytes_in_common_length": count, "length_delta_b_minus_a": len(right) - len(left),
            "first_different_bytes": offsets, "sample_truncated": count > len(offsets)}


def compare(a, b, source, run, pins):
    report = {"schema": REVIEW_SCHEMA, "run": run, "scope": dict(SCOPE), "comparison_passed": False,
              "raw_equal": False, "environment_equal": False, "inventory_equal": False,
              "normalization_applied": False, "external_signature_or_timestamp_exemptions": [],
              "errors": [], "differences": [], "replicas": {}}
    valid = {}
    for replica, folder in (("a", a), ("b", b)):
        try:
            data, actual, pe = read_replica(folder, replica, source, run, pins)
            valid[replica] = (data, actual, pe)
            report["replicas"][replica] = {"machine": data["machine"], "collection_sha256": digest(bounded(folder / "collection.json", 8 << 20)),
                "source_tree": source["tree"], "files": actual, "pe": pe}
        except (ValueError, OSError, KeyError, TypeError, struct.error) as error:
            report["errors"].append(f"{replica}: {error}")
    if len(valid) != 2:
        return report
    da, files_a, pe_a = valid["a"]
    db, files_b, pe_b = valid["b"]
    if (da["machine"]["smbios_uuid"] == db["machine"]["smbios_uuid"]
            or da["machine"]["runner_name"].casefold() == db["machine"]["runner_name"].casefold()):
        report["errors"].append("replicas have the same VM or runner identity; independent clean VMs not established")
    report["environment_equal"] = da["environment"] == db["environment"]
    report["environment_difference_fields"] = differences(da["environment"], db["environment"])
    names = set(da["files"])
    report["inventory_equal"] = names == set(db["files"])
    for name in sorted(names):
        if files_a[name] == files_b[name]:
            continue
        item = {"path": name, "a": files_a[name], "b": files_b[name],
                **byte_difference(bounded(a / name, payload_limits(pins)[name]), bounded(b / name, payload_limits(pins)[name]))}
        if name in pe_a:
            item["pe_difference_fields"] = differences(pe_a[name], pe_b[name])
        report["differences"].append(item)
    report["raw_equal"] = not report["differences"]
    report["comparison_passed"] = (not report["errors"] and report["raw_equal"]
                                   and report["environment_equal"] and report["inventory_equal"])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("a", "b", "repo", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    for name in ("commit", "run-id", "run-attempt", "repository"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args()
    run = {"commit": args.commit, "id": args.run_id, "attempt": args.run_attempt, "repository": args.repository}
    try:
        require(re.fullmatch("[0-9a-f]{40}", args.commit), "exact commit required")
        require(args.run_id.isdecimal() and args.run_attempt.isdecimal(), "numeric workflow identity required")
        report = compare(args.a, args.b, source_inventory(args.repo.resolve(), args.commit), run, resource_pins(args.repo))
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        report = {"schema": REVIEW_SCHEMA, "run": run, "scope": SCOPE,
                  "comparison_passed": False, "normalization_applied": False, "errors": [str(error)]}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(json_bytes(report))
    print(json.dumps({key: report.get(key) for key in ("comparison_passed", "raw_equal", "environment_equal", "errors")}))
    return 0 if report["comparison_passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
