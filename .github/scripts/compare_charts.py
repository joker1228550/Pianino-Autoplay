"""Compare original 3.18.7 and the real Windows program on immutable shared files."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from portable_practice import Studio, check
from portable_ranked import read

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "Release3187"))
from portable_check import stage, digest


class Attempt(Studio):
    def __init__(self, exe, profile, path, speed):
        self.hwnd = None
        self.process = subprocess.Popen(
            [exe, "--ci", "--extended-keys", "--layout", "virtual", "--part", "easy",
             "--speed", str(speed), "--fixed", path], cwd=exe.parent,
            env=dict(os.environ, LOCALAPPDATA=str(profile), APPDATA=str(profile),
                     PIANINO_PRACTICE_DIR=str(profile / "takes")))


def midi(ppq, gap):
    # A white dyad, a black-key attack and a repeated dyad. No prepared roles.
    def delta(value):
        if value < 128:
            return bytes([value])
        return bytes([128 | (value >> 7), value & 127])

    track = bytearray()
    for tick, events in [
            (ppq, [144,48,70,0,144,60,82]),
            (ppq//5, [128,48,0]), (ppq//5,[128,60,0]),
            (gap,[144,61,90]), (ppq//4,[128,61,0]),
            (gap,[144,48,68,0,144,60,92]),
            (ppq//5,[128,48,0,0,128,60,0]), (ppq//4,[255,47,0])]:
        track.extend(delta(tick))
        track.extend(events)
    return (bytes.fromhex("4d546864000000060000000100") + bytes([ppq]) + b"MTrk"
            + len(track).to_bytes(4,"big") + track)


def exercise(work, legacy):
    paths = [Path("rust/progress/M1-legacy31/fixtures/timed.autoplay").resolve(),
             Path("rust/fixtures/t05-dusk.autoplay").resolve()]
    for ppq, gap in [(100, 190), (96, 143), (64, 95)]:
        path = work / f"chords-{ppq}.mid"
        path.write_bytes(midi(ppq, gap))
        paths.append(path)
    repeated = work / "repeated.mid"
    track = bytes([0,255,88,4,4,2,24,8])
    for delta in (bytes([100]), bytes([129,52])):
        track += delta + bytes([144,48,70,0,144,60,85,20,128,48,0,0,128,60,0])
    track += bytes([80,255,47,0])
    repeated.write_bytes(bytes.fromhex("4d546864000000060000000100644d54726b")
                         + len(track).to_bytes(4, "big") + track)
    paths.append(repeated)
    original = {p: digest(p.read_bytes()) for p in paths}
    rows = subprocess.check_output([legacy, *paths], timeout=45, cwd=work).decode("ascii")
    print(rows, flush=True)
    expected = {}
    for line in rows.splitlines():
        if line.startswith("REF_CHART "):
            _, name, speed, identity, count, users = line.split()
            check(0 < int(users) < int(count), "two owners required")
            expected[name, int(speed)] = (identity, int(count), int(users))
    check(len(expected) == 4 * len(paths), "incomplete matrix")
    check(all(digest(p.read_bytes()) == original[p] for p in paths), "source changed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Path(tmp), Path(sys.argv[1]).resolve())
