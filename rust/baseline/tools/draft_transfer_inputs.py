#!/usr/bin/env python3
"""Prepare the same pinned inputs for focused and Portable draft-transfer proof.

Reuse existing main-job assets only when their bytes match the recovered source.
Retain the two tested binaries so their receipt remains independently reviewable.
"""
import argparse
import gzip
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil

from accessibility_receipt import parse_json, require
from webview2_loader import verified as verified_loader


def digest(raw):
    return sha256(raw).hexdigest()


def inventory(folder):
    require(folder.is_dir() and not folder.is_symlink(), "draft-transfer fonts missing")
    result = {}
    for path in sorted(folder.rglob("*")):
        require(not path.is_symlink(), "linked draft-transfer asset")
        if path.is_file():
            result[path.relative_to(folder).as_posix()] = digest(path.read_bytes())
    require(result, "empty draft-transfer font inventory")
    return result


def retain(path, raw):
    path.parent.mkdir(parents=True, exist_ok=True)
    require(not path.is_symlink(), "linked draft-transfer output")
    if path.exists():
        require(path.is_file() and path.read_bytes() == raw, "existing draft-transfer input differs: " + str(path))
    else:
        with path.open("xb") as output:
            output.write(raw)
    require(path.read_bytes() == raw, "draft-transfer input readback differs")


def prepare(root, binary, midi, commit):
    root, binary, midi = (Path(path).resolve(strict=True) for path in (root, binary, midi))
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "draft-transfer exact commit required")
    identity = parse_json((root / "Evidence/source-identity.json").read_bytes())
    require(identity.get("candidate_version") == "3.18.7.0"
            and re.fullmatch(r"[0-9a-f]{64}", identity.get("candidate_tree_sha256", "")),
            "draft-transfer recovered source identity differs")
    pins = identity["source_files_sha256"]
    asset_name = "Tower Unite Instrument Autoplayer"
    assets = root / "CandidateA" / asset_name
    fonts = inventory(assets / "GUI/Assets/Fonts3180")
    font_prefix = asset_name + "/GUI/Assets/Fonts3180/"
    require(fonts == {name.removeprefix(font_prefix): value for name, value in pins.items()
                      if name.startswith(font_prefix)}, "draft-transfer source fonts differ from their pins")
    piano_name = "Core/Assets/PianoSamples315.bin.gz"
    compressed = (assets / piano_name).read_bytes()
    require(pins.get(asset_name + "/" + piano_name) == digest(compressed),
            "draft-transfer source piano differs from its pin")
    piano = gzip.decompress(compressed)
    require(piano.startswith(b"PNPIANO1"), "draft-transfer source piano is invalid")
    retain(root / "piano.bin", piano)
    if not (binary / "fonts").exists():
        shutil.copytree(assets / "GUI/Assets/Fonts3180", binary / "fonts")
    require(inventory(binary / "fonts") == fonts, "draft-transfer copied fonts differ")
    loader, _ = verified_loader()
    require((binary / "WebView2Loader.dll").read_bytes() == loader, "draft-transfer loader differs")
    binaries = {name: (binary / name).read_bytes()
                for name in ("pianino-neon.exe", "pianino-profile.exe")}
    for name, raw in binaries.items():
        retain(root / "proof/bin" / name, raw)
    for name in fonts:
        retain(root / "proof/bin/fonts" / name, (binary / "fonts" / name).read_bytes())
    retain(root / "proof/bin/WebView2Loader.dll", loader)
    evidence = dict(schema="pianino.draft-transfer.focused-inputs.v1", commit=commit,
        exe_sha256=digest(binaries["pianino-neon.exe"]),
        worker_sha256=digest(binaries["pianino-profile.exe"]), bank_sha256=digest(piano),
        midi_sha256=digest(midi.read_bytes()), loader_sha256=digest(loader), fonts=fonts,
        source_asset_tree_sha256=identity["candidate_tree_sha256"],
        full_corpus=False, user_playlist=False, physical_input=False, physical_sound=False,
        physical_game=False, production_acceptance=False, portable_built=False)
    retain(root / "proof/inputs.json", (json.dumps(evidence, indent=2) + "\n").encode("utf-8"))
    (root / "proof/window").mkdir(exist_ok=True)
    (root / "proof/logs").mkdir(exist_ok=True)
    return evidence


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("root", "binary", "midi", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(prepare(args.root, args.binary, args.midi, args.commit), sort_keys=True))
