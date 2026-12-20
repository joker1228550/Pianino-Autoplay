#!/usr/bin/env python3
"""Collect one fresh Windows release build without executing its application.

The independent reader hashes retained bytes again. This collector grants no
acceptance and never signs, packages, launches a UI, or runs inference.
"""
import argparse
import ctypes
from ctypes import wintypes
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys

import rust_clean_build_receipt as reader


def capture(argv, cwd, timeout=None):
    process = subprocess.run(argv, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             encoding="utf-8", errors="strict", check=True, timeout=timeout)
    return process.stdout.replace("\r\n", "\n")


def file_pin(path):
    before = reader.regular(path)
    reader.require(before <= 1 << 32, "toolchain file exceeds bound")
    state = hashlib.sha256()
    count = 0
    with path.open("rb") as stream:
        while chunk := stream.read(1 << 20):
            count += len(chunk)
            reader.require(count <= 1 << 32, "toolchain file grew beyond bound")
            state.update(chunk)
    reader.require(count == before == reader.regular(path), "toolchain file changed while hashing")
    return {"bytes": count, "sha256": state.hexdigest()}


def rust_inventory(sysroot):
    files = {}
    for directory in (sysroot / "bin", sysroot / "lib/rustlib/x86_64-pc-windows-msvc/lib",
                      sysroot / "lib/rustlib/x86_64-pc-windows-msvc/bin"):
        if directory.is_dir():
            for path in sorted(directory.rglob("*")):
                reader.require(not path.is_symlink(), "linked Rust toolchain input")
                if path.is_file():
                    files[path.relative_to(sysroot).as_posix()] = file_pin(path)
    reader.validate_descriptors(files)
    return files


def msvc_sdk_inventory(repo):
    """Pin available native linker/SDK bytes, not an assumed version label.

    Rust's default MSVC discovery stays identical to the main workflow. All
    installed x64 toolset and SDK versions are inventoried so an ambient
    selection difference cannot be hidden by recording only the newest label.
    """
    import winreg
    locator = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    installs = json.loads(capture([str(locator), "-all", "-products", "*", "-requires",
                                  "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-format", "json"], repo))
    reader.require(isinstance(installs, list) and installs, "MSVC installation missing")
    files = {"discovery/vswhere.exe": file_pin(locator)}

    def add_tree(directory, root, prefix):
        reader.require(directory.is_dir(), "native build input directory missing: " + str(directory))
        for path in sorted(directory.rglob("*")):
            reader.require(not path.is_symlink(), "linked native build input")
            if path.is_file():
                key = prefix + "/" + path.relative_to(root).as_posix()
                reader.require(key not in files, "duplicate native toolchain identity")
                files[key] = file_pin(path)

    for install in installs:
        root = Path(install["installationPath"])
        prefix = "vs/" + install["productId"].rsplit(".", 1)[-1] + "/" + install["installationVersion"]
        defaults = root / "VC/Auxiliary/Build/Microsoft.VCToolsVersion.default.txt"
        files[prefix + "/VC/Auxiliary/Build/Microsoft.VCToolsVersion.default.txt"] = file_pin(defaults)
        for version in sorted((root / "VC/Tools/MSVC").iterdir()):
            if version.is_dir():
                add_tree(version / "bin/Hostx64/x64", root, prefix)
                add_tree(version / "lib/x64", root, prefix)
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows Kits\Installed Roots",
                        0, winreg.KEY_READ | winreg.KEY_WOW64_32KEY) as key:
        sdk = Path(winreg.QueryValueEx(key, "KitsRoot10")[0])
    versions = [path for path in (sdk / "Lib").iterdir() if path.is_dir() and path.name.startswith("10.")]
    reader.require(versions, "Windows SDK libraries missing")
    components = {}
    for version in sorted(versions):
        present = {}
        for family in ("um", "ucrt"):
            directory = version / family / "x64"
            present[family] = directory.is_dir()
            reader.require(not directory.exists() or present[family], "invalid Windows SDK component directory")
            if present[family]:
                add_tree(directory, sdk, "windows-sdk")
        tools = sdk / "bin" / version.name / "x64"
        present["tools"] = tools.is_dir()
        reader.require(not tools.exists() or present["tools"], "invalid Windows SDK tools directory")
        if present["tools"]:
            add_tree(tools, sdk, "windows-sdk")
        components[version.name] = present
    reader.validate_descriptors(files)
    return files, components


def forbidden_configuration(repo):
    names = {"RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTDOCFLAGS", "CARGO_ENCODED_RUSTDOCFLAGS",
             "RUSTC", "RUSTDOC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTC_BOOTSTRAP",
             "CARGO_TARGET_DIR", "CARGO_INCREMENTAL", "RUST_COMPILER_RT_ROOT", "CC", "CXX", "AR",
             "CFLAGS", "CXXFLAGS", "LDFLAGS", "SOURCE_DATE_EPOCH", "CL", "_CL_", "LINK", "_LINK_"}
    prefixes = ("CARGO_PROFILE_", "CARGO_TARGET_", "CARGO_BUILD_", "PN_", "PIANINO_")
    found = sorted(name for name, value in os.environ.items() if value and (name in names or name.startswith(prefixes)))
    reader.require(not found, "unreviewed build environment overrides: " + ", ".join(found))
    cargo_home = Path(os.environ.get("CARGO_HOME", str(Path.home() / ".cargo")))
    roots = [repo / "rust", repo, *repo.parents]
    configs = [base / ".cargo" / name for base in roots for name in ("config", "config.toml")]
    configs.extend(cargo_home / name for name in ("config", "config.toml"))
    approved = repo / "rust/.cargo/config.toml"
    reader.require(reader.bounded(approved, 4096) == reader.MSVC_CONFIG, "reviewed MSVC Cargo configuration differs")
    reader.require(not any(path.exists() for path in configs if path != approved),
                   "ambient Cargo configuration requires explicit review")


def windows_locale():
    """Read Windows locale APIs directly; display strings from Python are insufficient."""
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    result = {}
    for name, api in (("user", "GetUserDefaultLocaleName"), ("system", "GetSystemDefaultLocaleName")):
        function = getattr(kernel, api)
        function.argtypes = (wintypes.LPWSTR, ctypes.c_int)
        function.restype = ctypes.c_int
        buffer = ctypes.create_unicode_buffer(85)  # LOCALE_NAME_MAX_LENGTH, including NUL.
        length = function(buffer, len(buffer))
        reader.require(2 <= length <= len(buffer) and length == len(buffer.value) + 1,
                       api + " did not return a bounded locale name")
        result[name] = buffer.value
    for name, api in (("ansi_code_page", "GetACP"), ("oem_code_page", "GetOEMCP")):
        function = getattr(kernel, api)
        function.argtypes = ()
        function.restype = wintypes.UINT
        result[name] = function()
    return result


def machine_identity(repo):
    # Windows runner images may preserve a template COMPUTERNAME. The CIM
    # property is the SMBIOS Type 1 UUID, not that image-level display name.
    value = capture(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
        "$ErrorActionPreference='Stop'; (Get-CimInstance -ClassName Win32_ComputerSystemProduct -Property UUID).UUID"], repo, timeout=30).strip()
    reader.require(re.fullmatch(r"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}", value),
                   "missing or ambiguous SMBIOS VM identity")
    value = value.replace("-", "").lower()
    reader.require(value not in ("0" * 32, "f" * 32), "SMBIOS VM identity is unavailable")
    return {"computer_name": os.environ["COMPUTERNAME"], "runner_name": os.environ["RUNNER_NAME"], "smbios_uuid": value}


def environment(repo):
    rust = repo / "rust"
    compiler = capture(["rustc", "-Vv"], rust)
    cargo = capture(["cargo", "-Vv"], rust)
    sysroot = Path(capture(["rustc", "--print", "sysroot"], rust).strip())
    native, sdk_components = msvc_sdk_inventory(repo)
    value = {
        "image_os": os.environ.get("ImageOS", ""), "image_version": os.environ.get("ImageVersion", ""),
        "os_version": platform.version(), "architecture": platform.machine(),
        "python_version": platform.python_version(), "python_executable": sys.executable,
        "workspace": str(repo), "runner_temp": str(Path(os.environ["RUNNER_TEMP"])),
        "rustc_verbose": compiler, "cargo_verbose": cargo,
        "rust_cfg": capture(["rustc", "--print", "cfg"], rust),
        "windows_locale": windows_locale(),
        "variables": {name: os.environ.get(name, "") for name in reader.VARIABLES},
        "rust_toolchain": rust_inventory(sysroot), "msvc_sdk": native,
        "windows_sdk_components": sdk_components,
    }
    reader.validate_environment(value)
    return value


def run_command(key, argv, cwd, output):
    print("CLEAN_BUILD_PHASE " + key, flush=True)
    stdout, stderr = (output / f"logs/{key}.{stream}.log" for stream in ("stdout", "stderr"))
    stdout.parent.mkdir(parents=True, exist_ok=True)
    with stdout.open("xb") as out, stderr.open("xb") as err:
        result = subprocess.run(argv, cwd=cwd, stdout=out, stderr=err, timeout=1800)
    record = {"argv": argv, "cwd": str(cwd), "exit_code": result.returncode,
              "stdout": stdout.relative_to(output).as_posix(), "stderr": stderr.relative_to(output).as_posix()}
    reader.require(result.returncode == 0, f"{key} failed with exit code {result.returncode}; retained logs contain the error")
    return record


def retain(output, name, raw):
    reader.safe_name(name)
    path = output / name
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("xb") as stream:
        stream.write(raw)
    reader.require(file_pin(path) == reader.descriptor(raw), "retained output readback differs: " + name)


def collect_assets(repo, recovered, output, pins):
    identity = reader.parse_json(reader.bounded(recovered / "Evidence/source-identity.json", 8 << 20))
    reader.require(identity["candidate_version"] == reader.SOURCE_ASSETS["version"]
                   and identity["candidate_tree_sha256"] == reader.SOURCE_ASSETS["tree_sha256"], "recovered source differs")
    prefix = "Tower Unite Instrument Autoplayer/"
    assets = recovered / "CandidateA" / prefix
    compressed = assets / "Core/Assets/PianoSamples315.bin.gz"
    pin = file_pin(compressed)["sha256"]
    reader.require(pin == reader.SOURCE_ASSETS["compressed_bank_sha256"]
                   == identity["source_files_sha256"][prefix + "Core/Assets/PianoSamples315.bin.gz"], "source piano pin differs")
    with gzip.open(compressed, "rb") as stream:
        bank = stream.read((128 << 20) + 1)
    reader.require(len(bank) <= 128 << 20 and bank.startswith(b"PNPIANO1")
                   and reader.digest(bank) == reader.BANK_SHA256, "decompressed piano bank differs")
    retain(output, "resources/bank.bin", bank)
    del bank
    for name in reader.FONT_ASSETS:
        raw = reader.bounded(assets / "GUI/Assets/Fonts3180" / Path(name).name, 2 << 20)
        reader.require(reader.descriptor(raw) == pins["resources/" + name]
                       and reader.digest(raw) == identity["source_files_sha256"][prefix + "GUI/Assets/Fonts3180/" + Path(name).name],
                       "font source pin differs")
        retain(output, "resources/" + name, raw)
    retain(output, "resources/WebView2Loader.dll", reader.bounded(repo / "rust/target/release/WebView2Loader.dll", 2 << 20))
    for name in pins:
        if name.startswith("resources/licenses/"):
            source = repo / "rust/vendor" / name.removeprefix("resources/licenses/")
            retain(output, name, reader.bounded(source, 1 << 20))


def collect(args):
    reader.require(os.name == "nt" and os.environ.get("GITHUB_ACTIONS") == "true", "fresh native Windows Actions job required")
    repo = args.repo.resolve(strict=True)
    output = args.output.resolve()
    recovered = Path(os.environ["RUNNER_TEMP"]) / "pianino-clean-source"
    reader.require(not output.exists() and not (repo / "rust/target").exists() and not recovered.exists(),
                   "output, target or recovery directory already exists; a clean build is required")
    reader.require(args.commit == os.environ.get("GITHUB_SHA"), "collector source differs from workflow SHA")
    forbidden_configuration(repo)
    before = reader.source_inventory(repo, args.commit)
    output.mkdir(parents=True)
    print("CLEAN_BUILD_PHASE toolchain-inventory", flush=True)
    machine = machine_identity(repo)
    build_environment = environment(repo)
    commands = {}
    for key, (argv, cwd) in reader.expected_commands(build_environment).items():
        commands[key] = run_command(key, argv, Path(cwd), output)
    pins = reader.resource_pins(repo)
    collect_assets(repo, recovered, output, pins)
    for name in reader.BINARIES:
        raw = reader.bounded(repo / "rust/target/release" / name, 64 << 20)
        reader.pe_details(raw)
        retain(output, "bin/" + name, raw)
    after = reader.source_inventory(repo, args.commit)
    reader.require(before == after, "source changed during the build")
    forbidden_configuration(repo)
    # Pin environment components again; a toolchain mutation is a failed collection.
    reader.require(build_environment == environment(repo), "build environment changed during the build")
    reader.require(machine == machine_identity(repo), "VM identity changed during the build")
    run = {"commit": args.commit, "id": os.environ["GITHUB_RUN_ID"],
           "attempt": os.environ["GITHUB_RUN_ATTEMPT"], "repository": os.environ["GITHUB_REPOSITORY"]}
    files = {name: file_pin(output / name) for name in sorted(reader.payload_limits(pins))}
    logs = {f"logs/{key}.{stream}.log": file_pin(output / f"logs/{key}.{stream}.log")
            for key in commands for stream in ("stdout", "stderr")}
    receipt = {"schema": reader.SCHEMA, "replica": args.replica, "run": run,
        "machine": machine,
        "source": before, "environment": build_environment, "clean": reader.CLEAN,
        "commands": commands, "source_assets": reader.SOURCE_ASSETS, "files": files, "logs": logs, "scope": reader.SCOPE}
    retain(output, "collection.json", reader.json_bytes(receipt))
    reader.read_replica(output, args.replica, before, run, pins)
    print(json.dumps({"collected": True, "replica": args.replica, "commit": args.commit,
                      "payload_bytes": sum(pin["bytes"] for pin in files.values()), "full_release_accepted": False}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--replica", choices=("a", "b"), required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    try:
        collect(args)
    except Exception as error:
        args.output.mkdir(parents=True, exist_ok=True)
        failure = {"schema": "pianino.clean-build.failure.v1", "replica": args.replica,
                   "commit": args.commit, "error": f"{type(error).__name__}: {error}", "scope": reader.SCOPE}
        (args.output / "failure.json").write_bytes(reader.json_bytes(failure))
        print(json.dumps(failure), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
