"""Interleave two versions of the score editor without modifying either checkout."""
import argparse
import csv
import io
import os
from pathlib import Path
import shutil
import statistics
import subprocess
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent


def build(root, target):
    source = root / "crates/neon/src/notes"
    target.mkdir()
    shutil.copyfile(HERE / "bench.rs", target / "bench.rs")
    shutil.copyfile(source / "pad.rs", target / "pad.rs")
    shutil.copytree(source / "pad", target / "pad")
    exe = target / ("bench.exe" if os.name == "nt" else "bench")
    subprocess.run(["rustc", "--edition", "2024", "-O", "-C", "overflow-checks=yes",
                    target / "bench.rs", "-o", exe], check=True)
    return exe


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("before", type=Path, help="rust/ from the earlier version")
    cli.add_argument("--labels", nargs=2, default=("M1.29", "M1.30"), metavar=("BEFORE", "AFTER"))
    cli.add_argument("--output", type=Path, help="New CSV for the individual timings")
    args = cli.parse_args()
    raw, groups, reference = [], {}, None
    with TemporaryDirectory() as folder:
        builds = [build(src, Path(folder) / tag) for src, tag in
                  ((args.before, "before"), (HERE.parent.parent, "after"))]
        for run in range(4):
            for side in ([0, 1] if run % 2 == 0 else [1, 0]):
                tag = args.labels[side]
                report = subprocess.check_output([builds[side]], text=True)
                data = list(csv.reader(io.StringIO(report)))
                shape = [r[:-1] for r in data]
                if reference is None:
                    reference = shape
                if shape != reference or len(shape) != 357:
                    raise RuntimeError("Cursor, text layout or match count changed")
                for row in data:
                    groups.setdefault(row[0], [[], []])[side].append(int(row[-1]))
                    raw.append([run + 1, tag, *row])
                print(run + 1, tag, len(data), "samples", flush=True)
    if args.output:
        with args.output.open("x", newline="", encoding="utf-8") as f:
            out = csv.writer(f, lineterminator="\n")
            out.writerow("pair,build,case,bytes,step,at,units,rows,first_byte,matches,ns".split(","))
            out.writerows(raw)
    for case, (old, new) in groups.items():
        stats = [round(x / 1_000_000, 3) for values in (old, new)
                 for x in (statistics.median(values), sorted(values)[193], max(values))]
        print(case, stats, round(statistics.median(old) / statistics.median(new), 2))


if __name__ == "__main__":
    main()
