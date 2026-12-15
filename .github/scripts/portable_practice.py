"""Drive a packaged Windows binary across clean restarts and verify its actual CSV."""
import csv
import hashlib
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "rust/baseline/tools"))
from recognition_window import (
    C, W, ENUM, Window, check, class_name, enum_windows, get_client,
    get_dpi, is_visible, window_pid,
)


class Studio(Window):
    def __init__(self, exe, root, speed):
        self.hwnd = None
        self.process = subprocess.Popen(
            [exe, "--ci", "--extended-keys", "--layout", "studio", "--part", "easy",
             "--speed", str(speed), root / "Повтор.mid"], cwd=exe.parent,
            env=dict(os.environ, LOCALAPPDATA=str(root), PIANINO_PRACTICE_DIR=str(root / "series")))

    def locate(self):
        @ENUM
        def inspect(hwnd, _):
            pid = W.DWORD()
            window_pid(hwnd, C.byref(pid))
            if pid.value == self.process.pid and is_visible(hwnd):
                name = C.create_unicode_buffer(128)
                class_name(hwnd, name, len(name))
                if name.value == "Pianino.Neon.Preview.M1":
                    self.hwnd = hwnd
            return True
        enum_windows(inspect, 0)
        return self.hwnd is not None

    def tap(self, key):
        self.message(self.hwnd, 0x100, key, 1)
        self.message(self.hwnd, 0x101, key, 0xC0000001)

    def phase(self):
        buf = C.create_unicode_buffer(256)
        self.message(self.hwnd, 13, len(buf), C.addressof(buf))
        return buf.value.split(" | ")[-1].strip()

    def metric(self, key):
        return self.message(self.hwnd, 0x8152, key)

    def export(self):
        self.tap(0x42)
        self.wait(lambda: self.metric(12) == 1, "review")
        rect = W.RECT()
        check(get_client(self.hwnd, C.byref(rect)) and get_dpi(self.hwnd) == 96, "client DPI")
        point = ((rect.bottom - 49) << 16) | 235
        self.message(self.hwnd, 0x201, 1, point)
        self.message(self.hwnd, 0x202, 0, point)


def exercise(root):
    exe = root / "Студия B/Pianino_Studio.exe"
    local = root / "Урок"
    local.mkdir()
    # Two C3+C4 pairs. Same PPQ, metre, velocity and assignment as T27.
    track = bytes([0,255,88,4,4,2,24,8])
    for delta in (bytes([100]), bytes([129,52])):
        track += delta + bytes([144,48,70,0,144,60,85,20,128,48,0,0,128,60,0])
    track += bytes([80,255,47,0])
    midi = bytes.fromhex("4d546864000000060000000100644d54726b") + len(track).to_bytes(4, "big") + track
    path = local / "Повтор.mid"
    path.write_bytes(midi)
    series = local / "series"
    for index, speed in enumerate([100, 85, 70, 50, 100]):
        with Studio(exe, local, speed) as app:
            app.wait(app.locate, "owned studio")
            app.message(app.hwnd, 7)
            check(app.metric(5) == speed and app.metric(8) == 2, "wrong assignment or speed")
            app.tap(0x71)
            app.wait(lambda: app.phase() == "Playing", "F2 start")
            if index == 0:
                app.tap(0x73)
                app.wait(lambda: app.phase() == "Stopped", "F4 interruption")
            else:
                app.wait(lambda: app.phase() == "Finished", "finish without input")
                check(app.metric(7) == 2 and app.metric(3) == 0, "miss count")
                if index == 4:
                    app.export()
                    app.wait(lambda: any(series.glob("practice-*.csv")), "CSV publication")
                    app.tap(27)
        data = (series / "practice.pnh").read_bytes()
        check(data[:8] == b"PNLEARN1" and hashlib.sha256(data[:-32]).digest() == data[-32:],
              "bad durable checksum")
        check(path.read_bytes() == midi, "modified source")
    target, = series.glob("practice-*.csv")
    with target.open(encoding="utf-8-sig", newline="") as f:
        rows = list(csv.DictReader(f, delimiter=";"))
    check([r["Скорость %"] for r in rows] == ["100","50","70","85","100"], "CSV ordering")
    check(len({r["ID"] for r in rows}) == 5 and len({r["План SHA256"] for r in rows}) == 4,
          "plan or attempt identity")
    check(rows[-1]["Статус"] == "Прервано" and not rows[-1]["Ранг"], "interruption ranked")
    check(all(r["Статус"] == "Завершено" and r["Пропуски"] == "2"
              and r["Очки"] == "0" for r in rows[:-1]), "wrong score")
    print("PORTABLE_PRACTICE_PASS 5 starts, 4 speeds, interrupt, repeated plan, CSV, SHA-256")
    current = series / "practice.pnh"
    backup = series / "practice.bak"
    prior = backup.read_bytes()
    current.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))
    with Studio(exe, local, 85) as app:
        app.wait(app.locate, "restart with corrupt main history")
        app.message(app.hwnd, 7)
        app.tap(0x71)
        app.wait(lambda: app.phase() == "Finished", "new finished practice")
        app.export()
        app.wait(lambda: len(list(series.glob("practice-*.csv"))) == 2, "recovered CSV")
        app.tap(27)
    restored, = [f for f in series.glob("practice-*.csv") if f != target]
    with restored.open(encoding="utf-8-sig", newline="") as f:
        after = list(csv.DictReader(f, delimiter=";"))
    check(after[1:] == rows[1:] and after[0]["ID"] not in {r["ID"] for r in rows}
          and after[0]["План SHA256"] == rows[3]["План SHA256"], "wrong backup recovery")
    check(backup.read_bytes() == prior, "damaged primary replaced the good backup")
    current.write_bytes(b"corrupt")
    backup.write_bytes(b"bad")
    with Studio(exe, local, 70) as app:
        app.wait(app.locate, "restart with two bad checksums")
        app.message(app.hwnd, 7)
        app.tap(0x71)
        app.wait(lambda: app.phase() == "Finished", "finish despite bad history")
        app.export()
        app.tap(27)
    check(current.read_bytes() == b"corrupt" and backup.read_bytes() == b"bad"
          and len(list(series.glob("practice-*.csv"))) == 2, "corruption hidden or overwritten")
    print("PORTABLE_HISTORY_RECOVERY_PASS previous snapshot restored, both corrupt refused")
    # Build the full boundary from one real row in a separate test series.
    # The 500 seed IDs are deliberately synthetic and never counted as plays.
    first = data[8 + 16:-32]
    pos = 0
    for _ in range(23):
        pos += 2 + int.from_bytes(first[pos:pos+2], "little")
    seed = b"PNLEARN1" + b"".join(i.to_bytes(16, "little") + first[:pos] for i in range(1, 501))
    full = root / "Предел"
    full.mkdir()
    (full / "Повтор.mid").write_bytes(midi)
    previous = full / "series"
    previous.mkdir()
    initial = seed + hashlib.sha256(seed).digest()
    (previous / "practice.pnh").write_bytes(initial)
    with Studio(exe, full, 100) as app:
        app.wait(app.locate, "full practice series")
        app.message(app.hwnd, 7)
        app.tap(0x71)
        app.wait(lambda: app.phase() == "Finished", "501st append")
        app.export()
        app.wait(lambda: any(previous.glob("practice-*.csv")), "bounded CSV")
        app.tap(27)
    exported, = previous.glob("practice-*.csv")
    with exported.open(encoding="utf-8-sig", newline="") as f:
        limited = list(csv.DictReader(f, delimiter=";"))
    check(len(limited) == 500 and [r["ID"] for r in limited[1:]]
          == [f"id-{i:032x}" for i in range(500, 1, -1)], "wrong eviction or order")
    check((previous / "practice.bak").read_bytes() == initial and limited[0]["Статус"] == "Завершено"
          and int(limited[0]["ID"][3:], 16) > 500, "wrong snapshot or appended row")
    print("PORTABLE_HISTORY_LIMIT_PASS 500 synthetic seeds, 1 real append, preserved backup")


if __name__ == "__main__":
    exercise(Path(sys.argv[1]).resolve())
