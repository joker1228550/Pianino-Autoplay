"""Build the exact two Neon modules in isolation and time a synthetic library."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def run(work):
    target = work / "target"
    subprocess.run(["cargo", "build", "--release", "--frozen", "-p", "pianino-midi",
                    "--target-dir", target], cwd=ROOT, check=True)
    hashes = {}
    for source in [HERE / "scale.rs", *(ROOT / "crates/neon/src" / name
                                      for name in ["library.rs", "collection.rs"])]:
        dest = work / source.name
        shutil.copyfile(source, dest)
        hashes[source.name] = sha256(dest.read_bytes()).hexdigest()
    lib = target / "release/libpianino_midi.rlib"
    subprocess.run(["rustc", "--edition=2024", "-O", "-C", "overflow-checks=yes",
                    "--extern", f"pianino_midi={lib}", "scale.rs"], cwd=work, check=True)
    lines = subprocess.check_output([work / "scale"], cwd=work, text=True).splitlines()
    samples = {k: json.loads(v) for k, v in (line.split(" ", 1) for line in lines)}
    raw = (work / "index/music.pnlib").read_bytes()
    if sha256(raw[:-32]).digest() != raw[-32:]:
        raise ValueError("Bad index checksum")
    return dict(rustc=subprocess.check_output(["rustc", "--version"], text=True).strip(),
                kernel=platform.release(), filesystem=subprocess.check_output(
                    ["stat", "-f", "-c", "%T", work], text=True).strip(),
                sources=hashes, index_bytes=len(raw), index_sha256=sha256(raw).hexdigest(),
                samples_ns=samples)


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--output", type=Path)
    path = args.parse_args().output
    with tempfile.TemporaryDirectory() as work:
        result = run(Path(work))
    if path:
        with path.open("x", encoding="utf8") as out:
            json.dump(result, out, separators=(",", ":"))
            out.write("\n")
    else:
        ref = json.loads((HERE / "results.json").read_text(encoding="utf8"))
        if ref["index_sha256"] != result["index_sha256"]:
            raise ValueError("Final library differs from the reference")
    print(result["sources"], result["index_bytes"], result["index_sha256"])
    print("Action   N   median   p95   p99   max (ms)")
    for name, series in result["samples_ns"].items():
        values = sorted(series)
        n = len(values)
        stats = (statistics.median(values), values[(95*n-1)//100],
                 values[(99*n-1)//100], max(values))
        print(name, n, *(f"{ns/1e6:.4f}" for ns in stats))
