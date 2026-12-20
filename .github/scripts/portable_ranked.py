"""Exercise real fixed-play mode changes, durable v1 snapshots and CSV from the ZIP."""
import csv
import hashlib
import json
import os
from pathlib import Path
import sys

from portable_practice import C, W, Studio, check, get_client, get_dpi


def switch(app, keyboard=False):
    fixed = app.metric(29)
    app.tap(0x42)
    app.wait(lambda: app.metric(12) in (1, 2), "lesson or review")
    if keyboard:
        app.lesson_action(0x703)
    else:
        rect = W.RECT()
        check(get_client(app.hwnd, C.byref(rect)) and get_dpi(app.hwnd) == 96, "DPI")
        y = (64 + (138 if rect.bottom < 568 else 159)) // 2 - 11
        point = (y << 16) | (rect.right - 180)
        app.message(app.hwnd, 0x201, 1, point)
        app.message(app.hwnd, 0x202, 0, point)
    app.wait(lambda: not app.metric(12) and app.metric(29) == 1-fixed, "switch whole song")


def read(path):
    raw = path.read_bytes()
    envelope = json.loads(raw)
    check(envelope["Version"] == 1 and hashlib.sha256(envelope["Snapshot"].encode()).hexdigest()
          == envelope["Sha256"], "invalid fixed digest")
    return raw, json.loads(envelope["Snapshot"])


class Virtual(Studio):
    def __init__(self, exe, local, speed):
        import os
        import subprocess
        self.hwnd = None
        self.process = subprocess.Popen(
            [exe, "--ci", "--extended-keys", "--layout", "virtual", "--part", "easy",
             "--speed", str(speed), "--fixed", local / "Повтор.mid"], cwd=exe.parent,
            env=dict(os.environ, LOCALAPPDATA=str(local), PIANINO_PRACTICE_DIR=str(local/"virtual")))


def virtual_keys(exe, local):
    # Independently serialize the four prepared notes. They are not recovered
    # by parsing the app's record. PPQ=100, tempo=500000, 20 ticks per hold.
    import struct
    main = local/"virtual/Records/neon-performance-results3187.json"
    for count,speed in enumerate((100,85,70,50),1):
        with Virtual(exe, local, speed) as app:
            app.wait(app.locate, "Virtual Piano")
            app.message(app.hwnd, 7)
            check(app.metric(29)==1 and app.metric(8)==(1 if speed==100 else 2),
                  "virtual assignment")
            app.tap(0x71)
            app.wait(lambda: app.phase()=="Finished", "virtual completion")
        _, history = read(main)
        scale = 100.0/speed
        domain = b"PianinoStudio.NeonAssist.FixedLocal.v1"
        data = bytes([len(domain)]) + domain + struct.pack("<idi",1,0.0,4)
        for i in range(4):
            pitch, key, pos, owner = (60,"T",14,0) if i%2 else (48,"8",7,1)
            start = 500 if i < 2 else 1500
            if speed == 100 and i == 3:
                owner = 1  # Both attacks fall in one conservative 1012 ms window.
            data += struct.pack("<qiiiiddi?",i+1,pitch,ord(key),0,pos,start*scale,100*scale,owner,True)
        expected = hashlib.sha256(data).hexdigest()
        record = history["Recent"][0]
        print("VIRTUAL_KEY",speed,expected,record["Chart"],flush=True)
        check(record["Chart"]==expected and len(history["Records"])==count, "virtual identity")


def stage_ranked(package, local, *, historical=None):
    if historical is None:
        from portable_stock import stage_portable
        stage_portable(package, local, os.environ.get("GITHUB_SHA"))
        return
    # Immutable historical callers must supply both external bindings. Never
    # infer the old six-file schema from an archive or from the current CI SHA.
    check(type(historical) is tuple and len(historical) == 2
          and all(type(value) is str for value in historical), "Historical Portable requires SHA/source pins")
    sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "Release3187"))
    from portable_check import PACKAGE, stage
    check(package.name == PACKAGE, "Unexpected historical Portable filename")
    stage(package.parent, local, *historical)


def verify(package, local, *, historical=None):
    stage_ranked(package, local, historical=historical)
    exe = local / "Pianino_Studio.exe"
    # Two C3+C4 pairs. Same PPQ, metre, velocity and assignment as T27.
    track = bytes([0,255,88,4,4,2,24,8])
    for delta in (bytes([100]), bytes([129,52])):
        track += delta + bytes([144,48,70,0,144,60,85,20,128,48,0,0,128,60,0])
    track += bytes([80,255,47,0])
    midi = bytes.fromhex("4d546864000000060000000100644d54726b") + len(track).to_bytes(4, "big") + track
    path = local / "Повтор.mid"
    path.write_bytes(midi)
    series = local / "series"
    folder = series / "Records"
    main = folder / "neon-performance-results3187.json"
    bak = main.with_suffix(".json.bak")
    snapshots = []
    for index, speed in enumerate((100, 100, 85, 70, 50, 100)):
        with Studio(exe, local, speed) as app:
            app.wait(app.locate, "ranked window")
            app.message(app.hwnd, 7)
            check(app.metric(29) == 0, "unexpected default ranking")
            switch(app, keyboard=index % 2 == 1)
            check(app.metric(5) == speed and app.metric(8) == 2, "preflight changed")
            app.tap(0x71)
            app.wait(lambda: app.phase() == "Playing", "start fixed")
            if not index:
                app.tap(0x73)
                app.wait(lambda: app.phase() == "Stopped", "cancel fixed")
                continue
            app.wait(lambda: app.phase() == "Finished", "finish fixed")
            check(app.metric(7) == 2 and app.metric(3) == 0, "score")
            app.wait(lambda: main.exists() and (not snapshots or main.read_bytes() != snapshots[-1]),
                     "persist fixed")
            if index == 5:
                app.export()
                app.wait(lambda: any(folder.glob("records-*.csv")), "ranked CSV")
                app.tap(27)
                switch(app, keyboard=True)
        raw, history = read(main)
        recent, best = history["Recent"], history["Records"]
        check(len(recent) == index and len(best) == min(index, 4), "wrong history lengths")
        check(all(e["Miss"] == e["ExpectedAttacks"] == 2 and not e["Score"] for e in recent),
              "incorrect ranking")
        if snapshots:
            check(bak.read_bytes() == snapshots[-1], "wrong prior snapshot")
        else:
            check(not bak.exists(), "cancel created a result")
        snapshots.append(raw)
    check(recent[0]["Chart"] == recent[-1]["Chart"] and recent[0]["Id"] != recent[-1]["Id"]
          and recent[-1] in best and recent[0] not in best, "tie or identity error")
    exported, = folder.glob("records-*.csv")
    with exported.open(encoding="utf-8-sig", newline="") as stream:
        rows = list(csv.DictReader(stream, delimiter=";"))
    for row, entry in zip(rows, recent+best, strict=True):
        check(row["ID"] == "id-"+entry["Id"] and row["Партия SHA256"] == entry["Chart"]
              and int(row["Пропуски"]) == 2 and row["Композиция"] == entry["Song"], "CSV row")
    check(not (series/"practice.pnh").exists() and path.read_bytes() == midi, "mixed histories")
    print("PORTABLE_RANKED_PASS 4 speeds, stop, tie, switch, backup and 9 exported rows")


if __name__ == "__main__":
    package, local = (Path(p).resolve() for p in sys.argv[1:])
    verify(package, local)
    virtual_keys(local/"Pianino_Studio.exe", local)
