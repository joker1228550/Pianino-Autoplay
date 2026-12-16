"""Compare original 3.18.7 and the real Windows program on immutable shared files."""
import time
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from portable_practice import Studio, check
from portable_ranked import read
import compare_skills

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "Release3187"))
from portable_check import stage, digest


class Attempt(Studio):
    def __init__(self, exe, profile, path, speed, skill=None):
        self.hwnd = None
        self.process = subprocess.Popen(
            [exe, "--ci", "--extended-keys", "--layout", "virtual", "--part", "easy",
             "--speed", str(speed), "--fixed", *(["--skill-profile",skill] if skill else []), path], cwd=exe.parent,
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


def two_tracks(ppq, next_tempo):
    """SMF 1. A held bass crosses the tempo change on track 0, melody on channel 2."""
    def track(events):
        data = bytearray()
        previous = 0
        for tick, event in events:
            delta = tick - previous
            check(0 <= delta < 16384, "delta")
            if delta >= 128:
                data.append(128 | (delta >> 7))
            data.append(delta & 127)
            data.extend(event)
            previous = tick
        return b"MTrk" + len(data).to_bytes(4, "big") + data

    p = ppq
    tempo = [255, 81, 3]
    bass = [(0, tempo + list((500000).to_bytes(3, "big"))),
            (p, [144, 48, 76]), (p+p//3, tempo + list(next_tempo.to_bytes(3, "big"))),
            (p+p//2, [128, 48, 0]), (4*p, [144, 50, 74]), (4*p+p//5, [128, 50, 0]),
            (5*p, [255, 47, 0])]
    lead = [(p, [145, 60, 92]), (p+p//4, [129, 60, 0]),
            (4*p, [145, 62, 83]), (4*p+p//3, [129, 62, 0]), (5*p, [255, 47, 0])]
    return (bytes.fromhex("4d5468640000000600010002") + p.to_bytes(2, "big")
            + track(bass) + track(lead))


def play_shifted(app):
    """Hit T, Shift+T, T on the actual 100 PPQ chart. Release Shift first."""
    app.wait(lambda: app.phase() == "Playing", "input clock")
    for ms, black in [(500, False), (1650, True), (2725, False)]:
        deadline = time.monotonic() + 5
        while app.metric(0) < (ms - 4) * 441 // 10:
            check(time.monotonic() < deadline, "stalled position")
            time.sleep(.002)
        shift, base = (42 << 16) | 1, (20 << 16) | 1
        if black:
            app.message(app.hwnd, 0x100, 16, shift)
        app.message(app.hwnd, 0x100, 84, base)
        if black:
            app.message(app.hwnd, 0x101, 16, shift | 0xc0000000)
        app.message(app.hwnd, 0x101, 84, base | 0xc0000000)


def verify(exe, profile, path, expected):
    profile.mkdir()
    main = profile / "takes/Records/neon-performance-results3187.json"
    previous = None
    for i, speed in enumerate((100,85,70,50),1):
        key, count, users = expected[path.name, speed]
        play = speed == 100 and path.name == "chords-100.mid"
        with Attempt(exe, profile, path, speed) as app:
            app.wait(app.locate, "start "+path.name)
            app.message(app.hwnd, 7)
            check(app.metric(29)==1 and app.metric(5)==speed, "wrong mode or speed")
            print("CHART_OPEN", path.name, speed, app.metric(8), users, flush=True)
            check(app.metric(8)==users, "different owner counts")
            app.tap(0x71)
            if play:
                play_shifted(app)
            app.wait(lambda: app.phase()=="Finished", "complete "+path.name, seconds=40)
            app.wait(lambda: main.exists() and main.read_bytes()!=previous, "fixed snapshot")
        if previous is not None:
            check(main.with_suffix(".json.bak").read_bytes()==previous, "previous snapshot")
        previous, data = read(main)
        row = data["Recent"][0]
        print("CHART_ROW", path.name, speed, row["Chart"], row["UserNotes"],
              row["ProgramNotes"], row["Score"], row["Miss"], flush=True)
        check(row["Chart"]==key and row["UserNotes"]==users and row["ProgramNotes"]==count-users
              and row["ExpectedAttacks"]==users and row["Level"]==1, "chart mismatch")
        check(len(data["Records"])==len(data["Recent"])==i and row in data["Records"],
              "lost speed or record")
        if play:
            check(users==3 and row["Wrong"]==row["Miss"]==0 and row["Score"]>0,
                  "Shift press, early modifier release or duplicate scoring")
        else:
            check(row["Miss"]==users and row["Score"]==0, "unplayed attack miscounted")


def exercise(work, legacy, probe, package, sha, source):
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
    for ppq, tempo in [(120, 600000), (97, 428571)]:
        duet = work / f"duet-{ppq}.mid"
        duet.write_bytes(two_tracks(ppq, tempo))
        paths.append(duet)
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
    levels = [line for line in rows.splitlines() if line.startswith("LEVEL ")]
    actual = subprocess.check_output([probe, *paths], timeout=45, cwd=work).decode("ascii").splitlines()
    check(len(levels)==160 and len({tuple(v.split()[1:4]) for v in levels})==160,
          "reference combinations incomplete")
    matrix = compare_skills.compare(rows, actual)
    actual = [line for line in actual if line.startswith("LEVEL ")]
    differences = [(a,b) for a,b in zip(levels, actual, strict=True) if a != b]
    for a,b in differences[:8]:
        print("CHART_DIFF", a, b, flush=True)
    check(not differences, f"disagreements: {len(differences)}")
    print("LEVEL_MATRIX_PASS", len(actual), "full planners on five levels and four speeds", flush=True)
    folder = work / "Portable"
    stage(package, folder, sha, source)
    compare_skills.live(folder/"Pianino_Studio.exe", work, paths, matrix, Attempt)
    for path in paths:
        verify(folder/"Pianino_Studio.exe", work/path.stem, path, expected)
    print("CHART_MATRIX_PASS", len(paths), len(expected), "legacy sheets and MIDI formats 0 and 1, live Shift")
    check(all(digest(p.read_bytes()) == original[p] for p in paths), "source changed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Path(tmp), *(Path(x).resolve() for x in sys.argv[1:4]), *sys.argv[4:])
