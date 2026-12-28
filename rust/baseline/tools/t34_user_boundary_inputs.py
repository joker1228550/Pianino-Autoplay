#!/usr/bin/env python3
"""Retain only the pinned completed Windows matrix binaries and provenance."""
import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess

from t34_user_receipt import checked, digest, json_value, require

ROOT = Path(__file__).resolve().parents[3]
PIN = ROOT / "rust/baseline/tools/t34_user_boundary_input.json"
SCHEMA = "pianino.t34-user-boundary.binary-origin.v1"


def record(path):
    raw = path.read_bytes()
    return dict(file=path.name, bytes=len(raw), sha256=digest(raw))


def manifest_digest(rows):
    return digest(json.dumps(rows, sort_keys=True, separators=(",", ":")).encode("utf-8"))


def source_contract(rows, pin, commit):
    require(type(rows) is dict and len(rows) == pin["matrix_source_files"] == 916
            and manifest_digest(rows) == pin["matrix_source_manifest_sha256"], "pinned matrix source inventory differs")
    names = sorted(rows)
    require(all(re.fullmatch(r"crates/[A-Za-z0-9_./-]+\.rs", name) and ".." not in Path(name).parts
                and re.fullmatch(r"[0-9a-f]{64}", rows[name]) for name in names), "matrix source path/digest scope")
    stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=ROOT, timeout=25,
        input="".join(f"{commit}:rust/{name}\n" for name in names).encode())
    at = 0
    for name in names:
        end = stream.index(b"\n", at); header = stream[at:end].split()
        require(len(header) == 3 and header[1] == b"blob", "matrix source missing from exact observer commit")
        size = int(header[2]); raw = stream[end + 1:end + 1 + size]; at = end + 2 + size
        require(digest(raw) == rows[name] and (ROOT / "rust" / name).read_bytes() == raw,
                "observer checkout differs from the actual matrix product source")
    require(at == len(stream), "matrix source stream has trailing data")


def verify_origin(root, commit):
    root = Path(root); pin = json_value(PIN.read_bytes())
    origin = json_value((root / "binary-origin.json").read_bytes())
    require(origin.get("schema") == SCHEMA and origin.get("pin_sha256") == digest(PIN.read_bytes())
            and origin.get("observer_commit") == commit and origin.get("product_commit") == pin["product_commit"]
            and origin.get("artifact_id") == pin["artifact_id"] and origin.get("workflow_run") == pin["workflow_run"]
            and origin.get("m0_binary_identity") is False and origin.get("delivered_portable_identity") is False,
            "matrix PE provenance changed or promoted")
    require(checked(root, origin["commit"]).decode().strip() == pin["product_commit"], "retained matrix source commit differs")
    compiler = checked(root, origin["compiler"]).decode()
    require(compiler.startswith("rustc 1.88.0 ") and "host: x86_64-pc-windows-msvc" in compiler,
            "retained matrix compiler/target differs")
    rows = json_value(checked(root, origin["sources"], 512 * 1024))
    source_contract(rows, pin, commit)
    require(type(origin.get("binaries")) is dict and set(origin["binaries"]) == set(pin["binaries"]),
            "matrix PE inventory differs")
    for name, expected in pin["binaries"].items():
        raw = checked(root / "bin", origin["binaries"][name], 32 * 1024 * 1024)
        require(origin["binaries"][name]["file"] == name and expected == dict(bytes=len(raw), sha256=digest(raw)),
                "actual retained matrix PE differs")
    return dict(product_commit=pin["product_commit"], artifact_id=pin["artifact_id"], workflow_run=pin["workflow_run"],
                binaries=pin["binaries"], source_files=len(rows), m0_binary_identity=False, delivered_portable_identity=False)


def prepare(artifact, proof, commit):
    artifact = Path(artifact).resolve(strict=True); proof = Path(proof).absolute()
    require(not proof.exists() and not proof.is_symlink()
            and all(not parent.is_symlink() for parent in proof.parents), "matrix proof output must be a fresh unlinked root")
    proof.mkdir(parents=True, exist_ok=False); proof = proof.resolve(strict=True)
    binary = proof / "bin"; binary.mkdir(exist_ok=False)
    pin = json_value(PIN.read_bytes())
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact observer source commit required")
    rows = {}
    for path in sorted(artifact.rglob("*")):
        require(not path.is_symlink(), "linked matrix artifact refused")
        if not path.is_file(): continue
        name = path.relative_to(artifact).as_posix()
        if name.startswith("evidence/"): continue
        rows[name] = digest(path.read_bytes())
    source_contract(rows, pin, commit)
    sources = proof / "matrix-sources.json"; sources.write_text(json.dumps(rows, sort_keys=True, indent=2) + "\n")
    for old, new in (("commit.txt", "matrix-commit.txt"), ("rustc.txt", "matrix-rustc.txt")):
        shutil.copyfile(artifact / "evidence" / old, proof / new)
    binaries = {}
    for name, expected in pin["binaries"].items():
        raw = (artifact / "evidence" / name).read_bytes()
        require(expected == dict(bytes=len(raw), sha256=digest(raw)), "downloaded matrix PE bytes differ")
        path = binary / name; path.write_bytes(raw); binaries[name] = record(path)
    origin = dict(schema=SCHEMA, pin_sha256=digest(PIN.read_bytes()), observer_commit=commit,
        product_commit=pin["product_commit"], artifact_id=pin["artifact_id"], workflow_run=pin["workflow_run"],
        binaries=binaries, sources=record(sources), compiler=record(proof / "matrix-rustc.txt"),
        commit=record(proof / "matrix-commit.txt"), m0_binary_identity=False, delivered_portable_identity=False)
    (proof / "binary-origin.json").write_text(json.dumps(origin, indent=2) + "\n")
    return verify_origin(proof, commit)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("artifact", "proof", "commit"): parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(prepare(args.artifact, args.proof, args.commit), indent=2))
