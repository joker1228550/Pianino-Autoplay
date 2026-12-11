"""Use only a verified reference piano for the Rust offline Windows comparison."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import tempfile

from compare_render import BANK, CASES, check_one, digest, require

STOCK = "14304bdf2a67f2f00caf27379988076df5b05b5d60930e2689b51ad516866a76"
SAMPLE_PATH = "Tower Unite Instrument Autoplayer/Core/Assets/PianoSamples315.bin.gz"
ROOT = Path(__file__).resolve().parents[2]


def verify(source, exe, dest):
    sample = source / SAMPLE_PATH
    require(digest(sample) == STOCK, "stock asset hash differs")
    raw = gzip.decompress(sample.read_bytes())
    require(hashlib.sha256(raw).hexdigest() == BANK, "expanded PCM hash differs")
    expected = json.loads((ROOT / "progress/M1-render.json").read_bytes())["identical_outputs"]
    dest.mkdir(exist_ok=False)
    results = {"schema": "pianino.m1.reference.v1", "commit": os.environ.get("GITHUB_SHA"),
               "os": platform.system(), "arch": platform.machine(), "executable_sha256": digest(exe),
               "bank_sha256": BANK, "render": {}}
    with tempfile.TemporaryDirectory() as folder:
        tmp = Path(folder)
        bank = tmp / "stock.bin"
        bank.write_bytes(raw)
        for name in CASES:
            target = (dest if name == "neon-etude" else tmp) / (name + ".wav")
            check = check_one(exe, bank, name, target)
            check["matches_linux_reference"] = check == expected[name]
            results["render"][name] = check
            print(name, json.dumps(check))
    (dest / "receipt.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    require(all(r["matches_linux_reference"] for r in results["render"].values()), "WAV difference")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("executable", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    verify(args.source, args.executable.resolve(), args.output)
