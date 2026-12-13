"""Recheck the retained online editor evidence, optionally against the complete Actions ZIP."""
import argparse
import json
from pathlib import Path
import runpy
import zipfile

HERE = Path(__file__).resolve().parent
BASE = runpy.run_path(str(HERE.parent / "relocation/windows.py"))
COVERS = runpy.run_path(str(HERE.parent / "covers/verify_window.py"))
EXTRA = runpy.run_path(str(HERE / "verify_window.py"))
check, digest = BASE["check"], BASE["digest"]


def condense(source):
    fields = ("passed", "closed_cleanly", "physical_input", "physical_sound", "online")
    data = {k: source[k] for k in fields}
    data["captures"] = EXTRA["captures"](source)
    data["notation"] = {"checks": [c for c in source["notation"]["checks"] if c["step"].startswith("Online ")]}
    return data


def previous_run(path=None):
    proof = json.loads((HERE / "windows59.json").read_bytes())
    frame = next(f for f in proof["online_frames"] if f["file"] == "online-link.png")
    check(digest((HERE / "before-link.png").read_bytes()) == frame["sha256"], "previous link")
    if path is not None:
        BASE["verify"](path, proof, (238, 13, 117))
        with zipfile.ZipFile(path) as archive:
            source = json.loads(archive.read("window/window-check.json"))
        COVERS["verify"](source)
        EXTRA["verify"](source, pages=False)
        check(proof["online"] == source["online"], "previous observations")
        check(proof["online_frames"] == EXTRA["captures"](source), "previous shots")
        check(proof["public_reference"] == source["public_reference"], "previous reference")
        print("PASS M1.59, 151 observations, 251 images and 117 clean exits")


def verify(proof, path=None):
    retained = proof["editor"]
    EXTRA["verify"](retained)
    for frame in retained["captures"]:
        check(digest((HERE / frame["file"]).read_bytes()) == frame["sha256"], frame["file"])
    previous = json.loads((HERE.parent / "covers/windows.json").read_bytes())
    name = "covers-preview.png"
    old = next(f for f in previous["editor"]["captures"] if f["file"] == name)
    check(digest((HERE.parent / "covers" / name).read_bytes()) == old["sha256"], "M1.55 preview")
    check(digest((HERE / name).read_bytes()) == proof["preview"] != old["sha256"], "current preview")
    check(proof["captures"] == 253 and proof["exits_ok"] == 117, "overall totals")
    live = proof["public_reference"]
    check(bool(live["results"]), "public reference ran")
    for field, tag in (("metadata", "RESULTS"), ("decoded_front", "FRONT")):
        check(live[field] is any(s.startswith("M1_LIVE_" + tag + " ") for s in live["results"]), field)
    check(not live["decoded_front"] or live["metadata"], "front requires metadata")
    print("PASS 180 observations, two native file dialogs, 13 online frames and editor comparison")
    print(*live["results"], sep="\n")
    if path is None:
        return
    BASE["verify"](path, proof, (240, 13, 117))
    with zipfile.ZipFile(path) as archive:
        source = json.loads(archive.read("window/window-check.json"))
        check(digest(archive.read("window/" + name)) == proof["preview"], name)
    for test in (COVERS, EXTRA):
        test["verify"](source)
    check(condense(source) == retained, "stored observations")
    check(source["public_reference"] == live, "live service observation")
    print("PASS 164 previous observations, 50 unchanged rereads, 253 frames and 117 clean exits")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("zip", type=Path, nargs="?")
    cli.add_argument("--previous", type=Path, help="M1.59 proof ZIP")
    args = cli.parse_args()
    previous_run(args.previous)
    verify(json.loads((HERE / "windows.json").read_bytes()), args.zip)
