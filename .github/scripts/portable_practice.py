"""Drive a packaged Windows binary across clean restarts and verify its actual CSV."""
import csv
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import time
import json

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "rust/baseline/tools"))
from recognition_window import (
    C, W, ENUM, Window, api, check, class_name, enum_windows, get_client,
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
        if self.hwnd is None:
            return False
        # An explicit score is now decoded after the native window appears.
        # Wait for the actual document instead of issuing lesson commands to
        # the temporary empty studio. Older binaries return -1 for unknown
        # metrics; only the explicit startup kind opts in to this protocol.
        if self.metric(695) == 3:
            if self.metric(690) or self.metric(691):
                return False
            check(self.metric(697) == 1, "explicit startup did not install its document")
        return True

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


def sampler(app):
    # The subprocess handle stays owned by Popen through these samples.
    system = C.WinDLL("kernel32", use_last_error=True)
    handles = api("GetProcessHandleCount", W.BOOL, W.HANDLE, C.POINTER(W.DWORD), dll=system)
    gui = api("GetGuiResources", W.DWORD, W.HANDLE, W.DWORD)
    memory = api("K32GetProcessMemoryInfo", W.BOOL, W.HANDLE, C.c_void_p, W.DWORD, dll=system)

    class ProcessMemory(C.Structure):
        _fields_ = [("cb", W.DWORD), ("faults", W.DWORD), ("counters", C.c_size_t * 9)]

    def sample():
        h = int(app.process._handle)
        data = ProcessMemory()
        data.cb = C.sizeof(data)
        n = W.DWORD()
        check(app.process.poll() is None and handles(h, C.byref(n))
              and memory(h, C.byref(data), data.cb), "cannot sample owned process")
        result = [n.value, gui(h, 0), gui(h, 1), data.counters[-1]]
        check(all(result), "incomplete UI counters")
        return result

    return sample


def pressure(app, label, count, enter, leave):
    sample = sampler(app)
    # Force WM_PAINT while this exact page is still on screen. A synchronous
    # keypress alone may switch pages before the first paint is dispatched.
    draw = api("UpdateWindow", W.BOOL, W.HWND)

    def measured(action):
        start = time.perf_counter_ns()
        action()
        check(draw(app.hwnd), "window paint")
        return time.perf_counter_ns() - start

    for _ in range(20):
        measured(enter)
        measured(leave)
    stats = [sample()]
    latency = [[], []]
    for i in range(count):
        latency[0].append(measured(enter))
        latency[1].append(measured(leave))
        if (i + 1) % 10 == 0:
            stats.append(sample())

    def distribution(values):
        ordered = sorted(values)
        n = len(ordered)
        check(n == count and ordered[0] > 0, "incomplete latency series")

        def at(percent):
            return ordered[(n * percent + 99) // 100 - 1]

        # Record every sample, including stalls. Indices are one-based.
        limit = at(75) + 1.5 * (at(75) - at(25))
        return dict(median=(ordered[(n-1)//2] + ordered[n//2]) / 2e6,
                    p95=at(95)/1e6, p99=at(99)/1e6, maximum=ordered[-1]/1e6,
                    upper_fence=limit/1e6,
                    outliers=[i for i,v in enumerate(values,1) if v > limit])

    report = dict(mode=label, cycles=count, counters=["handles","GDI","USER","private_bytes"],
                  samples=stats, warmup=20, latency_ms={
                      side: distribution(v) for side,v in zip(("open","close"),latency)},
                  dpi=get_dpi(app.hwnd))
    if folder := os.environ.get("PN_TIMING_DIR"):
        target = Path(folder) / (label+".json")
        raw = dict(report, open_ns=latency[0], close_ns=latency[1])
        with target.open("x", encoding="utf-8") as out:
            json.dump(raw, out, separators=(",",":"), allow_nan=False)
        check(json.loads(target.read_bytes()) == raw, "timing readback")
        for name,values in zip(("open","close"),latency):
            for i in range(0,count,100):
                print("TIMING_NS", label, name, i, json.dumps(values[i:i+100]), flush=True)
    print("PORTABLE_PRESSURE", json.dumps(report, separators=(",", ":")), flush=True)
    for k, tolerance in enumerate((8, 4, 4)):
        values = [row[k] for row in stats]
        check(values[-1] <= values[0]+tolerance and
              not all(x < y for x,y in zip(values, values[1:])), label+" resource growth")
    check(stats[-1][-1]*10 <= stats[0][-1]*11, label+" private memory above +10%")


class Home(Studio):
    def __init__(self, exe, root):
        self.hwnd = None
        self.process = subprocess.Popen([exe, "--ci", "--extended-keys"], cwd=exe.parent,
                                        env=dict(os.environ, LOCALAPPDATA=str(root)))


def cancel_imports(exe, root):
    root.mkdir()
    with Home(exe, root) as app:
        app.wait(app.locate, "clean profile window")
        check(app.metric(315) == 1, "home expected")
        for _ in range(7):
            app.tap(9)

        def enter():
            app.tap(13)
            check(app.metric(317) == 1 and app.metric(318) == 0, "idle import panel")

        def leave():
            app.tap(27)
            check(app.metric(317) == 0 and app.metric(315) == 1, "cancel import")

        pressure(app, "cancel_import", 100, enter, leave)


def review_cycles(app):
    sample = sampler(app)

    def toggle(symbol, page):
        start = time.perf_counter_ns()
        app.tap(symbol)
        check(app.metric(12) == page, "review transition")
        return round((time.perf_counter_ns() - start) / 1e6, 4)

    check(app.phase() == "Finished" and app.metric(12) == 0, "idle review precondition")
    stats = [sample()]
    opening, closing = [], []
    score = [app.metric(k) for k in (1, 2, 3, 7, 20)]
    for _ in range(50):
        opening.append(toggle(0x42, 1))
        closing.append(toggle(27, 0))
        check([app.metric(k) for k in (1, 2, 3, 7, 20)] == score, "review modified take")
        stats.append(sample())
    for i, tolerance in enumerate((8, 4, 4)):
        check(stats[-1][i] <= stats[0][i] + tolerance, "review resource growth")
    check(not all(x[-1] < y[-1] for x, y in zip(stats, stats[1:])), "monotonic private growth")
    report = dict(samples=stats, counters=["handles","GDI","USER","private_bytes"])
    for name, values in (("open", opening), ("close", closing)):
        report[name] = dict(ms=values, p95=sorted(values)[47], p99=max(values))
    print("PORTABLE_REVIEW_CYCLES", json.dumps(report, separators=(",", ":")))
    pressure(app, "review", 1000, lambda: toggle(0x42, 1), lambda: toggle(27, 0))
    check([app.metric(k) for k in (1, 2, 3, 7, 20)] == score, "stress changed score")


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
        review_cycles(app)
    exported, = previous.glob("practice-*.csv")
    with exported.open(encoding="utf-8-sig", newline="") as f:
        limited = list(csv.DictReader(f, delimiter=";"))
    check(len(limited) == 500 and [r["ID"] for r in limited[1:]]
          == [f"id-{i:032x}" for i in range(500, 1, -1)], "wrong eviction or order")
    check((previous / "practice.bak").read_bytes() == initial and limited[0]["Статус"] == "Завершено"
          and int(limited[0]["ID"][3:], 16) > 500, "wrong snapshot or appended row")
    print("PORTABLE_HISTORY_LIMIT_PASS 500 synthetic seeds, 1 real append, preserved backup")
    clear_history(exe, full, previous, exported)
    cancel_imports(exe, root / "Отмена переноса")


def clear_history(exe, root, series, exported):
    primary, backup = series / "practice.pnh", series / "practice.bak"
    current, prior = primary.read_bytes(), backup.read_bytes()
    record = series / "neon-performance-results3187.json"
    record.write_bytes(b"unrelated-fixed-record")
    kept = {p: p.read_bytes() for p in (record, exported, root / "Повтор.mid")}

    def choose(app):
        app.wait(app.locate, "history restart")
        app.message(app.hwnd, 7)
        app.tap(0x42)
        app.wait(lambda: app.metric(12) == 2, "practice panel")
        app.tap(9)
        app.tap(9)
        app.tap(13)
        app.wait(lambda: app.metric(28) == 1, "request clear")

    # Compare a fresh open before playing against a full practice series.
    # Cancel a pending clear via the default button in the second series.
    with Studio(exe, root, 100) as app:
        app.wait(app.locate, "practice with 500 entries")
        app.message(app.hwnd, 7)

        def open_panel():
            app.tap(0x42)
            check(app.metric(12) == 2 and app.metric(28) == 0, "practice panel did not open")

        def close_panel():
            app.tap(27)
            check(app.metric(12) == 0 and app.metric(28) == 0, "practice panel did not close")

        def request_clear():
            open_panel()
            app.tap(9)
            app.tap(9)
            app.tap(13)
            # The disk worker validates both generations before the UI
            # receives Confirm. Include that time in the opening sample.
            app.wait(lambda: app.metric(28) == 1, "clear confirmation did not open")

        def cancel_clear():
            app.tap(13)
            check(app.metric(12) == 2 and app.metric(28) == 0, "unexpected default clear")
            close_panel()

        pressure(app, "practice_500", 50, open_panel, close_panel)
        pressure(app, "cancel_clear_500", 50, request_clear, cancel_clear)
    check(primary.read_bytes() == current and backup.read_bytes() == prior and
          all(p.read_bytes() == data for p, data in kept.items()), "practice cycles altered files")
    with Studio(exe, root, 100) as app:
        choose(app)
        app.tap(13)  # Default is Cancel.
        check(app.metric(28) == 0 and app.metric(12) == 2, "default must cancel")
        app.tap(27)
    check(primary.read_bytes() == current and backup.read_bytes() == prior, "cancel wrote data")
    with Studio(exe, root, 100) as app:
        choose(app)
        backup.write_bytes(current)
        app.tap(9)
        app.tap(13)
        app.tap(27)
    check(primary.read_bytes() == backup.read_bytes() == current, "stale approval cleared data")
    backup.write_bytes(prior)
    with Studio(exe, root, 100) as app:
        choose(app)
        rect = W.RECT()
        check(get_client(app.hwnd, C.byref(rect)) and get_dpi(app.hwnd) == 96, "clear DPI")
        point = ((rect.bottom - 49) << 16) | (rect.right - 112)
        app.message(app.hwnd, 0x201, 1, point)
        app.message(app.hwnd, 0x202, 0, point)
        app.tap(27)
    empty = b"PNLEARN1" + hashlib.sha256(b"PNLEARN1").digest()
    check(primary.read_bytes() == backup.read_bytes() == empty, "incomplete clear")
    with Studio(exe, root, 100) as app:
        app.wait(app.locate, "restart after clear")
        app.message(app.hwnd, 7)
        app.tap(0x71)
        app.wait(lambda: app.phase() == "Finished", "post-clear attempt")
        app.export()
        app.wait(lambda: len(list(series.glob("practice-*.csv"))) == 2, "post-clear CSV")
        app.tap(27)
    fresh, = [p for p in series.glob("practice-*.csv") if p != exported]
    with fresh.open(encoding="utf-8-sig", newline="") as f:
        rows = list(csv.DictReader(f, delimiter=";"))
    check(len(rows) == 1 and backup.read_bytes() == empty, "cleared items returned")
    check(all(p.read_bytes() == data for p, data in kept.items()), "unrelated data altered")
    print("PORTABLE_CLEAR_PASS cancel, stale backup, click, 500 removed, restart with 1 attempt")


if __name__ == "__main__":
    exercise(Path(sys.argv[1]).resolve())
