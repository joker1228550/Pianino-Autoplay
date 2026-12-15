"""T35 starts in the actual Portable window on the built-in five-attack preset.

The earlier synthetic 3/s and 8/s planner tests have separate profile limits.
Their texture, speed and ceiling columns define coverage, not expected note
assignments for the application's distinct preset.
"""
import csv
import hashlib
from itertools import product
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import time

from portable_practice import Studio, check

LEVELS = ["beginner", "easy", "medium", "hard", "expert"]
TEXTURES = ["single", "chords", "repeats", "tempo", "legato"]
SPEEDS = [50, 70, 85, 100]
MATRIX = Path(__file__).resolve().parents[2] / "rust/progress/M1-hud/matrix.csv"


def vlq(value):
    check(0 <= value < 1 << 28, "invalid delta")
    data = [value & 127]
    while value >= 128:
        value >>= 7
        data.append(128 | (value & 127))
    return bytes(reversed(data))


def midi(texture):
    # Same six motifs and pitch ordering as assist/tests/matrix.rs.
    # PPQ 1000, actual tempo meta events at 120, 90 and 150 bpm.
    t = 0
    events = []
    count = {"chords": 12, "repeats": 80, "tempo": 36}.get(texture, 25)
    for _ in range(6):
        for i in range(count):
            pitch = [60, 64, 62, 67, 65][i % 5]
            pitches = [pitch]
            tempo = 500000
            if texture == "chords":
                pitches, step, hold = [60, 64, 67], 1400, 1280
            elif texture == "repeats":
                pitches, step, hold = [62], 200, 140
            elif texture == "tempo":
                tempo = [500000, 666666, 400000][i // 12]
                if i % 12 == 0:
                    events.append((t, 0, bytes([255, 81, 3]) + tempo.to_bytes(3, "big")))
                step, hold = 500, 500 - round(30000000 / tempo)
            else:
                step, hold = 500, 760 if texture == "legato" else 200
            for key in pitches:
                events.append((t, 2, bytes([144, key, 80])))
                events.append((t + hold, 1, bytes([128, key, 0])))
            t += step
        if texture != "legato":
            t += hold - step + round(5000000000 / tempo)
    track, now = bytearray(), 0
    for tick, _, data in sorted(events):
        track.extend(vlq(tick-now) + data)
        now = tick
    track.extend(bytes([0, 255, 47, 0]))
    return struct.pack(">4sIHHH4sI", b"MThd", 6, 0, 1, 1000, b"MTrk", len(track)) + track


class Lesson(Studio):
    def __init__(self, exe, root, source, level, speed):
        self.hwnd = None
        self.process = subprocess.Popen(
            [exe, "--ci", "--extended-keys", "--layout", "studio", "--part", level,
             "--speed", str(speed), source], cwd=exe.parent,
            env=dict(os.environ, LOCALAPPDATA=str(root), APPDATA=str(root),
                     PIANINO_PRACTICE_DIR=str(root / "series")))


def exercise(root, slot, destination):
    exe = root / ("Студия " + slot) / "Pianino_Studio.exe"
    local = root / ("Уроки " + slot)
    local.mkdir()
    with MATRIX.open(encoding="utf-8-sig", newline="") as f:
        plan = list(csv.DictReader(f))
    grid = [(r["texture"], int(r["tempo_percent"]), r["ceiling"].lower()) for r in plan]
    check(len(grid) == 100 and set(grid) == set(product(TEXTURES, SPEEDS, LEVELS)), "T35 coverage")
    rows = []
    for texture in TEXTURES:
        path = local / (texture + ".mid")
        original = midi(texture)
        path.write_bytes(original)
        for case, (style, speed, level) in zip(plan, grid, strict=True):
            if texture != style:
                continue
            print("T35", slot, style, speed, level, flush=True)
            expected = LEVELS.index(level)
            total = int(case["total_notes"])
            start = time.perf_counter()
            with Lesson(exe, local, path, level, speed) as app:
                app.wait(app.locate, "lesson window")
                app.message(app.hwnd, 7)
                check(app.metric(70) == total and app.metric(5) == speed, "MIDI count/speed")
                assigned = app.metric(8)
                check(0 < assigned < total and app.metric(11) == expected and
                      0 <= app.metric(9) <= expected, "initial plan or ceiling")
                check(app.metric(3) == 0 and app.metric(1) == 0, "unexpected initial score")
                ready = time.perf_counter()
                app.tap(0x71)
                app.wait(lambda: app.phase() == "Playing", "lesson start")
                check(app.metric(5) == speed and app.metric(11) == expected and
                      0 <= app.metric(9) <= expected and app.metric(8) == assigned, "plan drift")
                app.tap(0x73)
                app.wait(lambda: app.phase() == "Stopped", "lesson stop")
                check(app.metric(3) == app.metric(1) == 0 and app.metric(10) == -1,
                      "unearned score or level offer")
            check(path.read_bytes() == original, "MIDI changed")
            rows.append(dict(texture=style, speed=speed, level=level, notes=total, human=assigned,
                             source=hashlib.sha256(original).hexdigest(),
                             start_to_probe_ms=round((ready-start)*1000, 3)))
    receipt = dict(slot=slot, exe=hashlib.sha256(exe.read_bytes()).hexdigest(),
                   synthetic=True, physical_input=False, full_T35_accepted=False, cases=rows)
    with destination.open("x", encoding="utf-8") as stream:
        json.dump(receipt, stream, indent=2)
    print("PORTABLE_LESSONS_PASS", slot, len(rows), "starts and stops", receipt["exe"])


if __name__ == "__main__":
    exercise(Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3]))
