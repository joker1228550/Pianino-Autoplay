#!/usr/bin/env python3
"""Replay the e51a5ec9 PE diagnosis from the two original GitHub artifact ZIPs.

python -B replay_pe_diagnosis.py build-a.zip build-b.zip --output diagnosis.json
No normalization, executable launch, network, extraction or release acceptance.
"""
import argparse
from pathlib import Path
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / ".github/scripts"))
import rust_clean_build_receipt as reader

PINS = {
    "a": (17378028277, 31285300, "2f7896e7c808a7479af97674955aed618f759758f39b015dd253279619cbf29d"),
    "b": (17377848902, 31285294, "9906e3c03e66db0112b809240cb06fd5f2f20c45df9cc4069cbc77e1a504b7d0"),
}
COMMIT = "e51a5ec9125914eb0b29c5be02167514e47c01ce"
TREE = "a91ebe1f6413415366b410db6dceb2156213a117"


def inspect_archives(archives, comparison):
    values = {}
    for replica, archive in archives.items():
        collection = reader.parse_json(archive.read("collection.json"))
        reader.require(collection["source"]["commit"] == COMMIT and collection["source"]["tree"] == TREE,
                       "original source binding differs")
        reader.require(reader.digest(archive.read("collection.json")) == comparison["replicas"][replica]["collection_sha256"],
                       "original collection differs")
        values[replica] = {}
        for name in reader.BINARIES:
            name = "bin/" + name
            raw = archive.read(name)
            reader.require(reader.descriptor(raw) == comparison["replicas"][replica]["files"][name]
                           == collection["files"][name], "original binary differs")
            values[replica][name] = raw
    results = {}
    for name, a in values["a"].items():
        b = values["b"][name]
        result = reader.diagnose_pe_difference(a, b)
        previous = next(row for row in comparison["differences"] if row["path"] == name)
        reader.require(result["different_bytes"] == previous["different_bytes_in_common_length"]
                       and result["length_delta"] == 0, "original differing-byte count changed")
        results[name] = {"a_file": reader.descriptor(a), "b_file": reader.descriptor(b), **result}
    return {"schema": "pianino.clean-build.pe-difference-replay.v1", "run_id": 50656718208,
            "source_commit": COMMIT, "source_tree": TREE, "files": results,
            "normalization_applied": False, "comparison_passed": False, "full_release_accepted": False}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("a", type=Path)
    parser.add_argument("b", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    for replica in PINS:
        _, size, sha = PINS[replica]
        raw = reader.bounded(getattr(args, replica), size)
        reader.require(reader.descriptor(raw) == {"bytes": size, "sha256": sha}, "original artifact ZIP differs")
    comparison = reader.parse_json((Path(__file__).parent / "comparison-e51a5ec9.json").read_bytes())
    with zipfile.ZipFile(args.a) as a, zipfile.ZipFile(args.b) as b:
        result = inspect_archives({"a": a, "b": b}, comparison)
    args.output.write_bytes(reader.json_bytes(result))
    print({name: {key: row[key] for key in ("different_bytes", "outside_metadata_count", "raw_equal")}
           for name, row in result["files"].items()})


if __name__ == "__main__":
    main()
