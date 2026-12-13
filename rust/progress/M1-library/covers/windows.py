"""Recheck M1.55 evidence, with optional full validation of the Actions ZIP."""
import argparse
import json
from pathlib import Path
import runpy
import zipfile

HERE = Path(__file__).resolve().parent
BASE = runpy.run_path(str(HERE.parent / "relocation/windows.py"))
EXTRA = runpy.run_path(str(HERE / "verify_window.py"))
check, digest = BASE["check"], BASE["digest"]
COMPARE = ("library-import.png", "library-wide.png")


def verify(proof, path=None):
    retained = proof["editor"]
    EXTRA["verify"](retained)
    for frame in retained["captures"]:
        check(digest((HERE / frame["file"]).read_bytes()) == frame["sha256"], frame["file"])
    previous = json.loads((HERE.parent / "relocation/windows.json").read_bytes())
    for name in COMPARE:
        check(digest((HERE / name).read_bytes()) == proof["images"][name], name)
        check(digest((HERE / ("before-" + name)).read_bytes()) ==
              previous["images"][name] != proof["images"][name], "baseline " + name)
    check(proof["captures"] == 240 and proof["exits_ok"] == 114, "overall totals")
    print("PASS M1.55: 164 observations, 50 rereads, 14 cover screenshots and two paired sizes")
    if path is None:
        return
    BASE["verify"](path, proof, (227, 13, 114))
    with zipfile.ZipFile(path) as archive:
        source = json.loads(archive.read("window/window-check.json"))
    EXTRA["verify"](source)
    check(condense(source) == retained, "stored observations")
    print("PASS M1.55: full receipt, 240 pictures, 114 clean exits, resize and regression set")


def condense(source):
    fields = ("passed", "closed_cleanly", "physical_input", "physical_sound", "covers")
    data = {k: source[k] for k in fields}
    data["captures"] = EXTRA["captures"](source)
    data["notation"] = {"checks": [c for c in source["notation"]["checks"] if c["step"].startswith("Covers ")]}
    return data


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("zip", type=Path, nargs="?")
    verify(json.loads((HERE / "windows.json").read_bytes()), cli.parse_args().zip)
