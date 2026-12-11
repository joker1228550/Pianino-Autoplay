"""Offline M0/M1 verification utility only. Excluded from the application distribution.

Read the pinned .NET Full ZIP and write only the verified FreePats Upright Piano KW
(CC0-1.0) PNPIANO1 resource. Neither the application nor the updater is executed.
"""
import argparse
import gzip
import hashlib
import io
import json
from pathlib import Path
import struct
import sys
import zipfile

ROOT = "Pianino_Studio_3.18.7_Neon/"
FULL_SHA256 = "3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5"
EXE_SHA256 = "f86e37566deddcb6c5605f01c64834c26fdee4dd4bb579a89373cc9b2113ca29"
PROVENANCE_SHA256 = "694aac45d4cfbe4c3252e453e3c92fd2aef44a2ebd25ff32533bef54595a0d94"


def verify(data, expected, label):
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError(label + " SHA-256 mismatch")


def read_bank(full):
    if full.stat().st_size != 28_267_933:
        raise ValueError("expected the original 3.18.7 unsigned Full ZIP (28,267,933 bytes)")
    raw = full.read_bytes()
    verify(raw, FULL_SHA256, "Full ZIP")
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        exe = archive.read(ROOT + "App/Tower Unite Instrument Autoplayer.exe")
        meta = archive.read(ROOT + "Licenses/UprightPianoKW/piano-bank-provenance.json")
    verify(exe, EXE_SHA256, "application EXE")
    verify(meta, PROVENANCE_SHA256, "piano-bank-provenance.json")
    p = json.loads(meta)
    if (p["schema"], p["format"], p["source_license"]) != (
        "pianino-sampled-piano-bank-v1", "PNPIANO1", "CC0-1.0"
    ):
        raise ValueError("unexpected bank provenance")

    # In this pinned CLR image the embedded gzip stream follows a u32 byte count.
    size = p["embedded_bytes"]
    marker = struct.pack("<I", size) + b"\x1f\x8b\x08"
    if exe.count(marker) != 1:
        raise ValueError("expected exactly one matching gzip resource")
    offset = exe.index(marker) + 4
    compressed = exe[offset:offset + size]
    if len(compressed) != size:
        raise ValueError("truncated bank resource")
    verify(compressed, p["embedded_sha256"], "embedded gzip")
    data = gzip.decompress(compressed)
    if len(data) != p["decoded_bank_bytes"]:
        raise ValueError("unexpected expanded bank size")
    verify(data, p["decoded_bank_sha256"], "expanded bank")
    if struct.unpack_from("<8sIId", data) != (
        b"PNPIANO1", p["sample_rate"], p["region_count"], p["release_seconds"]
    ):
        raise ValueError("bank header differs from provenance")
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("full", type=Path, help="original Pianino Studio 3.18.7 Neon Full UNSIGNED ZIP")
    parser.add_argument("output", type=Path, help="new bank.bin file in an existing directory")
    args = parser.parse_args()
    data = read_bank(args.full)
    with args.output.open("xb") as target:
        target.write(data)
    print(f"PNPIANO1 verified | bytes={len(data)} | SHA-256={hashlib.sha256(data).hexdigest()}")


if __name__ == "__main__":
    try:
        main()
    except FileExistsError:
        sys.exit("Refusing to overwrite an existing file.")
    except (OSError, ValueError, KeyError, zipfile.BadZipFile) as error:
        sys.exit("Bank extraction failed: " + str(error))
