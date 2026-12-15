"""Two unacknowledged exits and a fallback with the real unsigned A/B ZIPs.

The probe consumes events from this test only. No signed channel, application
handshake or installed-version pointer is simulated as a successful release.
"""
import os
from pathlib import Path
import secrets
import subprocess
import sys

from portable_practice import Studio, check

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "Release3187"))
from portable_check import PACKAGE, digest, verify


class TrialWindow(Studio):
    def __init__(self, exe, profile):
        self.hwnd = None
        self.process = subprocess.Popen([exe, "--ci"], cwd=exe.parent,
                                        env=dict(os.environ, LOCALAPPDATA=str(profile),
                                                 APPDATA=str(profile)))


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

    def route(*args, reject=False, package=b_sha, folder=journal):
        done = subprocess.run([probe, folder, package, *map(str, args)],
                              capture_output=True, text=True, timeout=5)
        if reject:
            check(done.returncode == 1 and "InvalidData" in done.stderr, "unexpected refusal")
        else:
            check(done.returncode == 0, "journal failure " + done.stderr)
        return done.stdout.strip()

    check(route() == "Trial" and a_sha != b_sha, "initial state")
    for attempt, expected in enumerate(("RetryManually", "Previous")):
        # Only the operator can request trial two. No timeout implies a crash.
        child = TrialWindow(program("B"), profile)
        try:
            pid = child.process.pid
            nonce = secrets.token_hex(16)
            check(route("start", pid, nonce) == "Waiting", "start")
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
        check(child.process.poll() not in (0, None), "test did not interrupt candidate")
        check(route("exit", *stale) == expected and route() == expected, "lost failure")
        route("exit", *stale, reject=True)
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
    with TrialWindow(program("A" if route() == "Previous" else "B"), profile) as fallback:
        fallback.wait(fallback.locate, "fallback")
        check(fallback.metric(315) == 1 and fallback.metric(43) == 0, "wrong fallback state")
        check([fallback.message(fallback.hwnd, 0x8152, 122, i) for i in range(3)]
              == [117, 115, 114], "fallback bindings")
    check(keys.read_bytes() == original and route() == "Previous", "lost profile or block")
    print("PORTABLE_TRIAL_PASS two forced exits, stale token, wrong PID/package, torn log, fallback",
          digest(original), "unsigned, no product handshake")


if __name__ == "__main__":
    exercise(Path(sys.argv[1]), Path(sys.argv[2]), *sys.argv[3:])
