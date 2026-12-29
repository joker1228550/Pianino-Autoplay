"""Stage only the exact archive already read from the owner's connected library.

The shared legacy-source action never requests musical inputs. This separate,
explicit M0 input retains the original stock gate bytes and their provenance.
No corpus discovery, alternate file ID, source substitution or musical contents
are included in the repository or the preparation receipt.
"""
from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[3]
IDENTITY = dict(
    access="authorized_connected_google_drive",
    drive_id="1ltKMa5DsQlDIPNjGi2Z3sN2i8R7FYjEy",
    name="Pianino_Studio_3.16.3_Keyboard.zip",
    size_bytes=28_178_973,
    sha256="97111719f7c29e8f6d9d6c4f9dd4e34ca0979df6f800d22a09095d0f35694220",
    zip_entries=180,
)
PROVENANCE_SHA = "ce543ec4847d891ee86b511a708f01ee475e25206c4243f579c6cc6a178fbe90"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    value = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(block)
    return value.hexdigest()


def authorization(manifest, provenance):
    policy = json.loads(Path(manifest).read_text(encoding="utf-8"))
    proof = json.loads(Path(provenance).read_text(encoding="utf-8"))
    require(policy.get("schema") == "pianino.provided-stock-input.v1"
            and proof.get("schema") == "pianino.provided-stock-library.v1",
            "Exact provided-library input and provenance schemas required")
    for key, expected in IDENTITY.items():
        require(policy.get(key) == expected and proof.get(key) == expected,
                "Provided stock identity differs: " + key)
    require(policy.get("provenance_sha256") == PROVENANCE_SHA == digest(provenance),
            "Connected-library authorization receipt differs")
    require(proof.get("archive_crc_passed") is True
            and proof.get("downloaded_via_authenticated_connector_file_reference") is True
            and proof.get("provided_stock_identity_matches_original_gate") is True
            and proof.get("corpus_acceptance") is False
            and policy.get("corpus_acceptance") is False
            and proof.get("music_not_committed") is True
            and policy.get("music_not_committed") is True,
            "Provided archive provenance or acceptance scope differs")
    return policy


def receive_provided(destination):
    # Same exact file ID already read through the authorized library connector.
    # Reuse the bounded existing transport, without a general URL/file argument.
    spec = importlib.util.spec_from_file_location(
        "provided_stock_transport", ROOT / "Release3180/download_exact_public3180.py")
    transport = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(transport)
    require(transport.FILE_ID == IDENTITY["drive_id"]
            and transport.EXPECTED_SHA == IDENTITY["sha256"],
            "Existing transport does not identify the provided archive")
    require(transport.main(destination) == 0, "Provided archive transport failed")


def prepare(manifest, provenance, output, receipt, local_source=None):
    policy = authorization(manifest, provenance)
    output, receipt = Path(output), Path(receipt)
    require(output != receipt and all(not p.exists() and not p.is_symlink()
                                     for p in (output, receipt)),
            "Preserve existing input or receipt")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".provided-stock-", dir=output.parent) as folder:
        staged = Path(folder) / "playlist.zip"
        if local_source is None:
            receive_provided(staged)
            transport = "authorized_connected_library_exact_id"
        else:
            source = Path(local_source)
            require(source.is_file() and not source.is_symlink()
                    and source.stat().st_size == IDENTITY["size_bytes"],
                    "Provided local archive is not the exact ordinary input")
            shutil.copyfile(source, staged)
            transport = "provided_local_copy"
        require(staged.stat().st_size == IDENTITY["size_bytes"]
                and digest(staged) == IDENTITY["sha256"],
                "Provided archive length or SHA-256 differs")
        with zipfile.ZipFile(staged) as archive:
            require(len(archive.infolist()) == IDENTITY["zip_entries"]
                    and archive.testzip() is None, "Provided archive CRC or entry count differs")
        # Exclusive publication; a concurrent destination is never overwritten.
        os.link(staged, output)
    result = dict(schema="pianino.provided-stock-preparation.v1", **IDENTITY,
                  transport=transport, manifest_sha256=digest(manifest),
                  provenance_sha256=policy["provenance_sha256"], archive_crc_passed=True,
                  input_ready=True, corpus_acceptance=False, music_not_committed=True)
    receipt.parent.mkdir(parents=True, exist_ok=True)
    with receipt.open("x", encoding="utf-8") as stream:
        stream.write(json.dumps(result, indent=2) + "\n")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", required=True, type=Path)
    parser.add_argument("--provenance", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--receipt", required=True, type=Path)
    parser.add_argument("--local-source", type=Path,
                        help="Use already provided local bytes without any network access")
    args = parser.parse_args()
    print(json.dumps(prepare(args.manifest, args.provenance, args.output, args.receipt,
                             args.local_source), sort_keys=True))
