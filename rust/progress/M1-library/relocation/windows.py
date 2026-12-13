"""Verify the Windows rerun after changing the index against the M1.51 observations."""
import argparse
import json
from pathlib import Path
import runpy
import zipfile

HERE = Path(__file__).resolve().parent
FOLDERS = HERE.parent / "folders"
BASE = runpy.run_path(str(FOLDERS / "windows.py"))
check, digest = BASE["check"], BASE["digest"]


def verify(path, proof, counts=(213, 13, 110)):
    previous = json.loads((FOLDERS / "checkpoint.json").read_bytes())
    BASE["verify"](previous)
    check(digest(path.read_bytes()) == proof["artifact_sha256"], "artifact SHA-256")
    with zipfile.ZipFile(path) as z:
        raw = z.read("window/window-check.json")
    check(digest(raw) == proof["window_check_sha256"], "receipt SHA-256")
    source = json.loads(raw)
    check(source["commit"] == proof["commit"] and source["exe_sha256"] == proof["exe_sha256"], "revision")
    check(source["bank_sha256"] == previous["bank_sha256"], "stock bank")
    check(not source["physical_sound"] and not source["physical_input"], "test output")
    for key, count in previous["previous_tests"].items():
        check(source[key]["checks"] == count, key)
    for key in ("choice", "intake"):
        check(source[key]["source_sha256"] == previous[key]["source_sha256"], key)
    check(source["studio_save"]["repeat_unchanged"], "repeat studio save")
    check(source["session"]["index_sha256"] == source["session"]["final_index_sha256"], "session")
    check(source["retry"]["recovered_sha256"] == source["retry"]["repaired_sha256"], "retry")
    check(source["library"]["before_removal_sha256"] == source["library"]["after_undo_sha256"]
          == source["library"]["after_rejection_sha256"], "undo")
    check(source["workspace"]["source_sha256"] == source["workspace"]["exported_midi_sha256"], "MIDI")
    check(source["queue"]["order"] == [3, 1, 2] and source["queue"]["shuffled"] == [3, 2, 1], "queue")
    for k in ("paint_test", "elapsed_ms", "resize_acknowledged", "clipped_prints",
              "black_margin_prints", "client_only_recoveries", "client_surfaces"):
        check(source[k] == proof[k], k)
    surfaces = source["client_surfaces"]
    for name, size in (("queue-order", (880, 520)), ("queue-wide", (1280, 720))):
        check([(f["width"], f["height"]) for f in surfaces if f["name"] == name] == [size], name)
    for f in surfaces:
        area = f["width"] * f["height"]
        check(area <= 3 * f["matched"] <= 3 * area, "verified RGB area")
        check(f["recovered"] == (f["matched"] < area), "crop status")
    frames = {f["file"]: f["sha256"] for f in source["captures"]}
    check(set(proof["images"]) == {n for n in previous["images"] if not n.startswith("before-")},
          "same frames as M1.51")
    for name, h in proof["images"].items():
        check(frames[name] == h, name)
    data = {**source, **proof, "choice_checks": previous["choice_checks"],
            "intake_checks": previous["intake_checks"]}
    BASE["verify_runtime"](data)
    BASE["archive"](path, data, counts)
    check(len(data["images"]) == 10, "library frames")
    print("PASS submitted client, same 82 observations and sources, studio, session, undo and queue")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("zip", type=Path)
    verify(cli.parse_args().zip, json.loads((HERE / "windows.json").read_bytes()))
