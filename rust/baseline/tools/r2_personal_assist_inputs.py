#!/usr/bin/env python3
"""Prepare local-only R2 UI inputs: existing test bank, pinned fonts and loader.

This helper never acquires a source archive, playlist, composition or model.
The 66-region bank is byte-for-byte the existing preview::bank test fixture;
it establishes decode/transport operation and makes no piano sound-quality claim.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess

from accessibility_receipt import require
from attempt_review_receipt import fixture_bytes
from draft_transfer_inputs import inventory, retain
from webview2_loader import verified as verified_loader

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.r2-personal-assist.inputs.v1"
BANK_SHA256 = "dd46415d0ac5782522590391a5bf584a2188db165ca88cd0c775529d7fc29eb2"
CI_BANK_FIXTURE = "pianino-preview-bank-v1"
BANK_SOURCE = "rust/crates/preview/src/bank.rs"
FONT_ROOT = "Release3180/Overlay/files/Tower Unite Instrument Autoplayer/GUI/Assets/Fonts3180"
FONTS = {
    "Manrope-Bold.ttf": "484d10f0683e9e9f588de978f70cd3ad17cb3522bc0ca6efc4491c83429d323c",
    "Manrope-OFL.txt": "58172e0c0fac2cda8a37b348164bb55e44b0e69051e557e92b1d3f6910141f7b",
    "Manrope-Regular.ttf": "d23d6eedf51dd495138aa1a83588027d4a63549cdfcc2fa5e0d8e84e09cf4cb1",
    "Manrope-SemiBold.ttf": "f43edb46a08e1538413ea2383ef01ed93cdab191a2c57d2489d9590985858cf7",
    "Unbounded-Medium.ttf": "8ace04d59ab94e4dee1013a7ff336c1fc50bf14eaa0dac6dc4517ff591a56831",
    "Unbounded-OFL.txt": "37a475d6c62e6a536d5bd1f617f975368e47a1469da28a13f069f9774fa2cb23",
    "font-provenance.json": "6951f45b67c4566bb9fbdd24facdb90d6ba8dde50bfa2f017af497b520b3840a",
}
VARIANT_TITLE = "Variant nine-note exercise"
CORRUPT_MIDI = b"MThd\x00\x00\x00\x06\x00\x00"


def digest(raw):
    return sha256(raw).hexdigest()


def bank_bytes():
    # Match the established fixture in preview/src/bank.rs, including its
    # finite final region and both complete, non-overlapping velocity layers.
    raw = bytearray(struct.pack("<8siid", b"PNPIANO1", 44100, 66, .6))
    for low_velocity, high_velocity, polarity in ((1, 80, 1), (81, 127, -1)):
        for region in range(33):
            first, last = 21 + region*88//33, 20 + (region+1)*88//33
            start, end = (-1, -1) if last == 108 else (1, 5)
            raw += struct.pack("<8i2d", first, last, first, low_velocity, high_velocity,
                               start, end, 6, 0., 1.)
            raw += struct.pack("<6h", *(sample*polarity for sample in (4096, 8192, 16384, -8192, -16384, 24576)))
    require(len(raw) == 3984 and digest(raw) == BANK_SHA256, "existing synthetic bank fixture identity differs")
    return bytes(raw)


def variant_bytes():
    """Same original notes and timings, with a distinct local track name only."""
    original = fixture_bytes()
    before, after = b"Attempt review", b"R2 local variant"
    marker = b"\xff\x03" + bytes((len(before),)) + before
    replacement = b"\xff\x03" + bytes((len(after),)) + after
    track = original[22:]
    require(track.count(marker) == 1 and original[14:18] == b"MTrk", "original fixture track identity")
    track = track.replace(marker, replacement, 1)
    return original[:18] + struct.pack(">I", len(track)) + track


def font_bytes(directory=None):
    directory = Path(directory) if directory is not None else ROOT / FONT_ROOT
    require(inventory(directory) == FONTS, "local embedded font inventory differs from its pins")
    return {name: (directory / name).read_bytes() for name in FONTS}


def prepare(root, binary, commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact input source commit required")
    tree = subprocess.check_output(["git", "rev-parse", commit + "^{tree}"], cwd=ROOT).decode().strip()
    require(re.fullmatch(r"[0-9a-f]{40}", tree), "exact input source tree required")
    root, binary = Path(root).resolve(), Path(binary).resolve(strict=True)
    require(not root.exists() and not root.is_symlink(), "preserve the previous native input root")
    require(binary.is_dir() and not binary.is_symlink(), "native binary directory required")
    # Validate every local input before creating the new proof root.
    bank, fonts = bank_bytes(), font_bytes()
    loader, _ = verified_loader()
    binaries = {name: (binary / name).read_bytes() for name in ("pianino-neon.exe", "pianino-profile.exe")}
    require(all(raw.startswith(b"MZ") and 64 <= len(raw) <= 256*1024*1024 for raw in binaries.values()),
            "built native Windows binaries required")
    root.mkdir(parents=True)
    for name, raw in fonts.items():
        retain(binary / "fonts" / name, raw)
        retain(root / "proof/bin/fonts" / name, raw)
    require(inventory(binary / "fonts") == FONTS, "installed local font inventory differs")
    retain(binary / "WebView2Loader.dll", loader)
    retain(root / "proof/bin/WebView2Loader.dll", loader)
    retain(root / "piano.bin", bank)
    retain(root / "proof/bin/piano.bin", bank)
    retain(root / "original-exercise.mid", fixture_bytes())
    retain(root / "variant-exercise.mid", variant_bytes())
    retain(root / "corrupt-exercise.mid", CORRUPT_MIDI)
    for name, raw in binaries.items():
        retain(root / "proof/bin" / name, raw)
    evidence = dict(schema=SCHEMA, commit=commit, tree=tree,
        exe_sha256=digest(binaries["pianino-neon.exe"]), worker_sha256=digest(binaries["pianino-profile.exe"]),
        exe_bytes=len(binaries["pianino-neon.exe"]), worker_bytes=len(binaries["pianino-profile.exe"]),
        bank_sha256=digest(bank), bank_bytes=len(bank), bank_source=BANK_SOURCE + "::fixture",
        midi_sha256=digest(fixture_bytes()), loader_sha256=digest(loader), fonts=FONTS,
        variant_midi_sha256=digest(variant_bytes()), corrupt_midi_sha256=digest(CORRUPT_MIDI),
        synthetic_bank=True, ci_bank_fixture=CI_BANK_FIXTURE, sampled_piano_quality=False, network_inputs=False,
        model_weights=False, full_corpus=False, user_playlist=False,
        physical_input=False, physical_sound=False, physical_game=False,
        production_acceptance=False, portable_built=False)
    retain(root / "proof/inputs.json", (json.dumps(evidence, indent=2)+"\n").encode())
    return evidence


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("root", "binary"):
        parser.add_argument(name, type=Path)
    parser.add_argument("commit")
    args = parser.parse_args()
    print(json.dumps(prepare(args.root, args.binary, args.commit), sort_keys=True))
