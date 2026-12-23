#!/usr/bin/env python3
"""Recover the exact earlier T34 measurement from a nested Actions artifact.

This verifies an existing result; it cannot turn a failed resource screen
into a pass. No executable is run and no new native workload is necessary.
"""
import argparse
import json
from pathlib import Path
import re

from diagnostic_cycle_receipt import digest, require, verify

READER_BLOB = "73fc82be518a94aec5cfde27564cd4cb9ff12b07"


def regular(path, root, maximum):
    require(path.is_relative_to(root), "proof outside artifact")
    current = path
    while current != root:
        require(not current.is_symlink(), "linked retained proof")
        current = current.parent
    require(path.is_file() and 0 < path.stat().st_size <= maximum,
            "missing or oversized proof: " + path.name)
    return path


def locate(artifact, commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "invalid exact producer commit")
    artifact = Path(artifact)
    require(artifact.is_dir() and not artifact.is_symlink(), "invalid artifact folder")
    root = artifact.resolve(strict=True)
    candidates = list(root.rglob("cycles.json"))
    require(len(candidates) == 1, "missing or ambiguous native cycle report")
    report = candidates[0]
    require(report.parent.name == "diagnostic-export" and report.parent.parent.name == "window",
            "unexpected diagnostic folder geometry")
    proof = report.parent.parent.parent
    require(proof.is_relative_to(root), "missing bound proof root")
    regular(report, root, 8 * 1024 * 1024)
    inputs = regular(proof / "inputs.json", root, 512 * 1024)
    exe = regular(proof / "bin/pianino-neon.exe", root, 128 * 1024 * 1024)
    binding = json.loads(inputs.read_bytes())
    require(binding["schema"] == "pianino.draft-transfer.focused-inputs.v1"
            and binding["commit"] == commit
            and binding["exe_sha256"] == digest(exe.read_bytes()),
            "artifact producer/executable binding differs")
    for name in ("cycle-progress.jsonl", "accessibility-client-transcript.jsonl"):
        regular(report.parent / name, root, 32 * 1024 * 1024)
    return report.parent, exe


def readback(artifact, commit, mode):
    folder, exe = locate(artifact, commit)
    evidence = verify(folder, commit, exe, steady=mode == "steady", diagnose=True)
    require(evidence["diagnostic_only"] is True
            and evidence["physical_acceptance"] is False
            and evidence["full_t34"] is False, "diagnostic scope changed")
    if evidence["strict_screen_passed"]:
        verify(folder, commit, exe, steady=mode == "steady")
    else:
        try:
            verify(folder, commit, exe, steady=mode == "steady")
        except ValueError as error:
            require(str(error) == "recomputed settled resource limit failed",
                    "independent strict refusal differs")
        else:
            raise ValueError("failed resource screen unexpectedly accepted")
    return dict(schema="pianino.t34.retained-readback.v1",
                original_commit=commit, mode=mode,
                verified_existing_receipt=True, new_native_execution=False,
                reader_git_blob=READER_BLOB, evidence=evidence,
                full_T34_accepted=False, root_cause_proven=False,
                publication_authorized=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("commit")
    parser.add_argument("mode", choices=("short", "steady"))
    args = parser.parse_args()
    print(json.dumps(readback(args.artifact, args.commit, args.mode), sort_keys=True))
