"""Run the real scanner and index against independent SMF0 files on Linux."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import platform
import runpy
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
SCANNER = runpy.run_path(str(HERE.parent / "folders/verify.py"))
COUNT = 10_000


def score(number):
    # PPQ 96, 120 BPM. The first five notes encode the number in base seven.
    # Every group of five repeats this motif transposed to a different octave.
    degrees = [60, 62, 64, 65, 67, 69, 71]
    motif = [degrees[(number // (7 ** i)) % 7] for i in range(5)]
    events = bytearray.fromhex("00ff510307a120")
    for i in range(128):
        pitch = motif[i % 5] + (i // 5 % 3 - 1) * 12
        events.extend((0, 144, pitch, 80, 96, 128, pitch, 0))
    events.extend(bytes.fromhex("00ff2f00"))
    return (bytes.fromhex("4d546864000000060000000100604d54726b")
            + len(events).to_bytes(4, "big") + events)


def run(work, exe):
    folder = work / "Ноты 🎹"
    folder.mkdir()
    expected = {}
    for n in range(COUNT + 1, 0, -1):
        name = f"Партия {n:05d}.mid"
        data = score(n)
        expected[name] = sha256(data).digest()
        (work / "extra.mid" if n > COUNT else folder / name).write_bytes(data)
    assert len(set(expected.values())) == COUNT + 1
    hashes = b"".join(expected[name] for name in sorted(expected))
    (work / "expected.bin").write_bytes(hashes)
    stdout = subprocess.check_output([exe], cwd=work, text=True)
    timings = {name: int(ns) for name, ns in (line.split() for line in stdout.splitlines())}
    assert set(timings) == {"bad_last", "scan", "commit", "reopen", "rescan", "repeat",
                            "bad_last_repeat", "overflow_folder", "overflow_index", "overflow_pair"}
    index = (work / "Индекс/music.pnlib").read_bytes()
    assert sha256(index[:-32]).digest() == index[-32:]
    assert {p.name: sha256(p.read_bytes()).digest() for p in folder.iterdir()} == expected
    return dict(files=COUNT, notes=COUNT * 128, source_bytes=COUNT * len(score(1)),
                hashes_sha256=sha256(hashes).hexdigest(), index_bytes=len(index),
                index_sha256=sha256(index).hexdigest(), distinct_after_overflow=len(expected),
                samples_ns=timings)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--data-root", type=Path, default=Path.cwd(),
                     help="parent of a new disposable data directory")
    cli.add_argument("--output", type=Path, help="create a new protocol, otherwise compare the corpus")
    args = cli.parse_args()
    if not __debug__:
        raise RuntimeError("Run without -O")
    with tempfile.TemporaryDirectory(prefix="pn-build-") as temp:
        build = Path(temp).resolve()
        exe = SCANNER["build"](build, scenario=HERE / "disk.rs")
        result = dict(rustc=subprocess.check_output(["rustc", "--version"], text=True).strip(),
                      kernel=platform.release(), arch=platform.machine(),
                      filesystem=subprocess.check_output(
                          ["stat", "-f", "-c", "%T", args.data_root], text=True).strip(),
                      sources={name: sha256((build / name).read_bytes()).hexdigest()
                               for name in ("scanner.rs", "library.rs", "folders.rs")}, runs=[])
        for n in range(2):
            with tempfile.TemporaryDirectory(prefix="pn-midi-", dir=args.data_root) as td:
                row = run(Path(td).resolve(), exe)
            result["runs"].append(row)
            print(f"PASS run {n+1}:", row, flush=True)
    keys = ("files", "notes", "source_bytes", "hashes_sha256", "distinct_after_overflow")
    for key in keys:
        assert result["runs"][0][key] == result["runs"][1][key], key
    if args.output:
        with args.output.open("x", encoding="utf8") as out:
            json.dump(result, out, indent=2)
            out.write("\n")
    else:
        ref = json.loads((HERE / "results.json").read_bytes())["runs"][0]
        for key in keys:
            assert result["runs"][0][key] == ref[key], key


if __name__ == "__main__":
    main()
