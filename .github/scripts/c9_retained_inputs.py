"""Bind current-bundle GUI proof to the exact, independently checked R2 Portable.

This consumes only the package already built by unified_r2_package.py. It never
recovers a second historical distribution, downloads music, or activates a
profile. Existing focused GUI readers continue to verify their ordinary input
schema; this reader additionally binds every executable and asset to that same
current Portable on Windows and in detached Linux readback.
"""
from __future__ import annotations

import argparse
from pathlib import Path

import unified_r2_package as package

ROOT = package.ROOT
need, digest, parse = package.need, package.digest, package.parse
SCHEMA = "pianino.c9-retained-inputs.v1"
MIDI = "rust/fixtures/neon-etude.mid"


def expected(portable, commit):
    files = portable.files
    payload = {
        "pianino-neon.exe": files["Pianino_Studio.exe"],
        "pianino-profile.exe": files["pianino-profile.exe"],
        "piano.bin": files["bank.bin"],
        "WebView2Loader.dll": files["WebView2Loader.dll"],
        **{name: files[name] for name in package.contract.FONT_ASSETS},
    }
    assets = {name: dict(bytes=len(raw), sha256=digest(raw)) for name, raw in payload.items()
              if not name.endswith(".exe")}
    record = dict(schema="pianino.draft-transfer.focused-inputs.v1", commit=commit,
        exe_sha256=digest(payload["pianino-neon.exe"]),
        worker_sha256=digest(payload["pianino-profile.exe"]),
        bank_sha256=digest(payload["piano.bin"]),
        midi_sha256=digest((ROOT / MIDI).read_bytes()),
        loader_sha256=digest(payload["WebView2Loader.dll"]),
        fonts={name.removeprefix("fonts/"): digest(raw) for name, raw in payload.items()
               if name.startswith("fonts/")},
        source_asset_tree_sha256=digest(package.contract.json_bytes(assets)),
        source_asset_tree_kind="sha256-pinned-portable-assets-v1",
        retained_portable=portable.binding(),
        full_corpus=False, user_playlist=False, physical_input=False, physical_sound=False,
        physical_game=False, production_acceptance=False, portable_built=False)
    return payload, record


def prepare(portable_root, output, commit):
    portable = package.packaged(portable_root, commit)
    payload, record = expected(portable, commit)
    need(not output.exists(), "C9 current input root must be new")
    for name, raw in payload.items():
        target = output / "proof/bin" / name
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open("xb") as stream:
            stream.write(raw)
    (output / "proof/window").mkdir()
    (output / "proof/logs").mkdir()
    package.retained.write(output / "proof/inputs.json", record)
    return verify(portable_root, output, commit)


def verify(portable_root, output, commit):
    portable = package.packaged(portable_root, commit)
    payload, expected_record = expected(portable, commit)
    record = parse((output / "proof/inputs.json").read_bytes())
    need(record == expected_record, "C9 current input record differs from its exact Portable")
    binary = output / "proof/bin"
    names = set()
    for path in binary.rglob("*"):
        need(not path.is_symlink(), "C9 current input contains a linked asset")
        if path.is_file():
            name = path.relative_to(binary).as_posix()
            need(name in payload, "C9 current input contains an additional file")
            need(path.stat().st_size == len(payload[name]) and path.read_bytes() == payload[name],
                 "C9 current input differs from its exact Portable: " + name)
            names.add(name)
    need(names == set(payload), "C9 current input inventory is incomplete")
    return dict(schema=SCHEMA, commit=commit, passed=True, portable=portable.binding(),
                assets_sha256=record["source_asset_tree_sha256"], current_binaries=True,
                network_inputs=False, full_m0_verified=False, production_acceptance=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("prepare", "verify"))
    parser.add_argument("--portable", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    action = prepare if args.action == "prepare" else verify
    result = action(args.portable.resolve(), args.output.resolve(), args.commit)
    if args.report:
        package.retained.write(args.report, result)
    print(package.contract.json_bytes(result).decode("utf-8"), end="")


if __name__ == "__main__":
    main()
