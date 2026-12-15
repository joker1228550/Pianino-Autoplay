"""Two unacknowledged exits and a fallback with the real unsigned A/B ZIPs.

A separate private pipe captures the real application acknowledgement on
a valid index. No signature or installed pointer is claimed by this test.
"""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import secrets
import subprocess
import sys

from portable_practice import C, W, Studio, check, get_client, get_dpi

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "Release3187"))
from portable_check import PACKAGE, digest, verify


class TrialWindow(Studio):
    def __init__(self, exe, profile, challenge=None):
        self.hwnd = None
        env = dict(os.environ, LOCALAPPDATA=str(profile), APPDATA=str(profile),
                   PIANINO_LIBRARY_DIR=str(profile / "PianinoStudio/NeonPreview/Music"))
        env.pop("PIANINO_TRIAL", None)
        if challenge:
            env["PIANINO_TRIAL"] = challenge
        self.process = subprocess.Popen([exe, "--ci"], cwd=exe.parent, env=env,
                                        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                        stderr=subprocess.DEVNULL)

    def library(self):
        rect = W.RECT()
        check(get_client(self.hwnd, C.byref(rect)) and get_dpi(self.hwnd) == 96, "DPI")
        point = ((rect.bottom // 2 + 90) << 16) | (rect.right // 2 - 240)
        self.message(self.hwnd, 0x201, 1, point)
        self.message(self.hwnd, 0x202, 0, point)


def exercise(root, probe, a_sha, a_source, b_sha, b_source):
    journal = root / "Журнал"
    journal.mkdir()
    profile = root / "Профиль"
    keys = profile / "PianinoStudio/NeonPreview/shortcuts.v1"
    original = keys.read_bytes()

    def program(slot):
        name, sha, source = {"A": ("previous", a_sha, a_source),
                             "B": ("candidate", b_sha, b_source)}[slot]
        raw = (root / name / PACKAGE).read_bytes()
        files = verify(raw, sha, source)
        folder = root / ("Студия " + slot)
        check(all((folder / k).read_bytes() == v for k, v in files.items()), "changed slot")
        return folder / "Pianino_Studio.exe"

    def route(*args, reject=False, package=b_sha, folder=journal, frame=""):
        done = subprocess.run([probe, folder, package, *map(str, args)],
                              input=frame.encode("ascii"), capture_output=True, timeout=5)
        done.stdout = done.stdout.decode("ascii")
        done.stderr = done.stderr.decode("utf-8", errors="replace")
        if reject:
            check(done.returncode == 1 and "InvalidData" in done.stderr, "unexpected refusal")
        else:
            check(done.returncode == 0, "journal failure " + done.stderr)
        return done.stdout.strip()

    check(route() == "Trial" and a_sha != b_sha, "initial state")
    check(route("select", a_sha) == "A", "missing initial selector")
    for attempt, expected in enumerate(("RetryManually", "Previous")):
        # Only the operator can request trial two. No timeout implies a crash.
        nonce = secrets.token_hex(16)
        child = TrialWindow(program("B"), profile, b_sha + ":" + nonce)
        try:
            pid = child.process.pid
            check(route("start", pid, nonce) == "Waiting", "start")
            check(route("select", a_sha) == "Waiting", "duplicate launch during trial")
            child.wait(child.locate, "candidate startup")
            check(child.metric(315) == 1 and child.metric(43) == 0, "wrong document")
            route("ready", pid, secrets.token_hex(16), reject=True)
            route("ready", pid+1, nonce, reject=True)
            route("ready", pid, nonce, package=a_sha, reject=True)
            if attempt:
                route("ready", *stale, reject=True)
            check(route() == "Waiting" and child.process.poll() is None, "false confirmation")
            stale = (pid, nonce)
        finally:
            child.abort()
        check(child.process.stdout.read() == b"", "Window alone acknowledged the update")
        check(child.process.poll() not in (0, None), "test did not interrupt candidate")
        check(route("exit", *stale) == expected and route() == expected, "lost failure")
        route("exit", *stale, reject=True)
        check(route("select", a_sha) == "A", "premature publication")
        check(keys.read_bytes() == original, "candidate changed shortcuts")
    route("start", pid, secrets.token_hex(16), reject=True)
    check(route() == "Previous" and route(package=a_sha) == "Trial", "wrong package blocked")
    torn = root / "Обрыв"
    torn.mkdir()
    (torn / (b_sha + ".0.trial")).write_bytes(b"PNTRIAL1 ")
    route(folder=torn, reject=True)
    hole = root / "Пропуск"
    hole.mkdir()
    (hole / (b_sha + ".1.trial")).write_bytes((journal / (b_sha + ".1.trial")).read_bytes())
    route(folder=hole, reject=True)
    with TrialWindow(program(route("select", a_sha)), profile) as fallback:
        fallback.wait(fallback.locate, "fallback")
        check(fallback.metric(315) == 1 and fallback.metric(43) == 0, "wrong fallback state")
        check([fallback.message(fallback.hwnd, 0x8152, 122, i) for i in range(3)]
              == [117, 115, 114], "fallback bindings")
    check(keys.read_bytes() == original and route() == "Previous", "lost profile or block")
    # A separate installation history, never clear the previous two-failure block.
    fresh = root / "Новая проверка"
    fresh.mkdir()
    check(route("select", a_sha, folder=fresh) == "A", "missing clean pointer")
    work, = (root / "Сбой переноса/Copies").glob("Studio-*/Working")
    prefs = work / "PianinoStudio/NeonPreview/shortcuts.v1"
    index = prefs.parent / "Music/music.pnlib"
    raw, bindings = index.read_bytes(), prefs.read_bytes()
    for item in (index, prefs):
        saved = item.read_bytes()
        item.write_bytes(saved[:-1])
        try:
            with TrialWindow(program("B"), work, b_sha + ":" + secrets.token_hex(16)) as app:
                app.wait(app.locate, "corrupt trial")
                app.library()
            check(app.process.stdout.read() == b"", "Damaged state was acknowledged")
        finally:
            item.write_bytes(saved)
    nonce = secrets.token_hex(16)
    with ThreadPoolExecutor(max_workers=1) as pool:
        with TrialWindow(program("B"), work, b_sha + ":" + nonce) as app:
            pid = app.process.pid
            check(route("start", pid, nonce, folder=fresh) == "Waiting", "fresh trial")
            app.wait(app.locate, "healthy trial")
            receive = pool.submit(app.process.stdout.readline, 161)
            check(app.metric(315) == 1 and not receive.done(), "premature receipt")
            app.library()
            app.wait(lambda: app.metric(190) == 1 and app.metric(191) == 1, "live index")
            frame = receive.result(timeout=5).decode("ascii")
            check(frame == f"PNREADY1 {b_sha} {pid} {nonce} profile index library-open\n",
                  "bad child acknowledgement")
            for wrong in ("", frame[:-1], frame + frame, frame.replace(nonce, "0"*32),
                          frame.replace(b_sha, a_sha), frame.replace(f" {pid} ", f" {pid+1} ")):
                route("ready", pid, nonce, folder=fresh, frame=wrong, reject=True)
            check(app.process.poll() is None and route(folder=fresh) == "Waiting", "lost attempt")
            check(route("ready", pid, nonce, folder=fresh, frame=frame) == "Accepted", "no receipt")
            route("ready", pid, nonce, folder=fresh, frame=frame, reject=True)
            app.tap(27)
            app.wait(lambda: app.metric(190) == 0, "close library")
            app.library()
            app.wait(lambda: app.metric(190) == 1, "repeat action")
        check(app.process.stdout.read() == b"", "duplicate response")
    check(route(folder=fresh) == "Accepted" and route() == "Previous", "crossed journals")
    check(route("select", a_sha, folder=fresh) == "B", "confirmed slot not published")
    moved = root / "После переноса журнала"
    fresh.rename(moved)
    check(route("select", a_sha, folder=moved) == "B", "journal bound to absolute path")
    check(route("rollback", a_sha, folder=moved) == "A", "rollback not published")
    with TrialWindow(program(route("select", a_sha, folder=moved)), work) as restored:
        restored.wait(restored.locate, "explicit rollback")
        restored.library()
        restored.wait(lambda: restored.metric(191) == 1, "old build opening the migrated index")
    check(route("select", a_sha, folder=moved) == "A", "reselected the rolled-back candidate")
    check(index.read_bytes() == raw and prefs.read_bytes() == bindings, "trial mutated data")
    print("SLOT_PASS authenticated A, pending, acknowledged B, relocation, rollback A, live index")
    print("PORTABLE_TRIAL_PASS two forced exits, wrong PID/package, torn log, fallback,",
          "live one-shot acknowledgement and damaged-state refusal", digest(original), "unsigned")


if __name__ == "__main__":
    exercise(Path(sys.argv[1]), Path(sys.argv[2]), *sys.argv[3:])
