#!/usr/bin/env python3
"""Real owned-window WM_CLOSE/worker-join proof; synthetic preview, cable, vocal and MIDI worker ownership only.

The special executable is built with native-close-proof and is not shipped.
The ordinary executable must refuse the fixture even under --ci.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import time

COMMAND = 0x8199
CASES = (("preview-clean", 1, True), ("preview-uncertain", 2, False),
         ("cable-clean", 3, True), ("cable-uncertain", 4, False),
         ("vocal-worker-clean", 5, True), ("vocal-worker-uncertain", 6, False),
         ("midi-worker-clean", 7, True), ("midi-worker-uncertain", 8, False))
MARKER = "active-session.p09"
SCHEMA = "pianino.p09-native-close.v2"


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def verify(folder, commit, ordinary, fixture, midi):
    folder = Path(folder)
    report = json.loads((folder / "close-receipt.json").read_text(encoding="utf-8"))
    require(re.fullmatch(r"[0-9a-f]{40}", commit) and report["commit"] == commit,
            "wrong exact source")
    require(report["schema"] == SCHEMA and report["scope"] == "synthetic-owned-workers"
            and report["physical_audio"] is False and report["physical_game"] is False
            and report["physical_keyboard"] is False and report["full_T43_accepted"] is False,
            "overstated evidence scope")
    require(report["ordinary_sha256"] == sha(ordinary) and
            report["fixture_sha256"] == sha(fixture) and
            report["ordinary_sha256"] != report["fixture_sha256"] and
            report["source_sha256"] == sha(midi), "wrong binary or source")
    normal = report["ordinary"]
    require(normal["fixture_refused"] is True and normal["marker_absent"] is True
            and normal["busy"] == 0 and normal["live"] == 0 and normal["exit"] == 0,
            "fixture was available in an ordinary build")
    require(len(report["cases"]) == len(CASES), "incomplete close cases")
    pids = [normal["pid"]]
    for row, (name, mode, clean) in zip(report["cases"], CASES):
        pids.append(row["pid"])
        require(row["name"] == name and row["mode"] == mode
                and row["clean_expected"] is clean and row["hwnd"] > 0
                and row["ready_flags"] == (25 if mode >= 5 else 9)
                and row["pending_flags"] == (27 if mode >= 5 else 11)
                and row["retained_before_release"] is True
                and row["repeat_close_flags"] == row["pending_flags"]
                and row["late_start_refused"] is True
                and row["late_back_flags"] == row["pending_flags"] and row["release"] == 1
                and row["exit"] == 0 and row["source_unchanged"] is True,
                "wrong or incomplete window-close witness")
        marker = folder / name / MARKER
        require(marker.is_file() and not marker.is_symlink() and
                marker.read_bytes() == (b"PNP09S01C" if clean else b"PNP09S01A")
                and row["marker_sha256"] == sha(marker),
                "durable final marker is not exact")
        require(row["automatic_exit"] is clean and
                row["after_failed_cleanup_flags"] == (None if clean else 12)
                and row["explicit_exit_after_failure"] is (not clean),
                "unconfirmed cleanup permitted automatic exit or update")
    require(all(type(pid) is int and pid > 0 for pid in pids) and
            len(set(pids)) == len(pids), "reused process")
    return dict(schema=SCHEMA, commit=commit, native_cases=len(CASES),
                ordinary_fixture_refused=True, automatic_clean_exits=4,
                uncertain_exits_required_explicit_close=4,
                actual_hardware_accepted=False, full_T43_accepted=False)


def run(folder, commit, ordinary, fixture, bank, midi):
    import recognition_window as native

    class Studio(native.HostedWindow):
        def __init__(self, exe, profile):
            require(native.set_dpi(native.C.c_void_p(-4)), "physical DPI context")
            self.layout_dpi = None
            self.main = None
            self.hwnd = None
            self.clicks = 0
            self.library = profile / "Music"
            self.library.mkdir(parents=True)
            env = {k: v for k, v in os.environ.items() if not k.startswith("PIANINO_")}
            env.update(LOCALAPPDATA=str(profile), PIANINO_OFFLINE_METADATA="1",
                       PIANINO_LIBRARY_DIR=str(self.library),
                       PIANINO_RECOVERY_DIR=str(profile / "Versions"))
            self.process = subprocess.Popen(
                [str(exe), "--ci", "--extended-keys", str(bank), str(midi)],
                cwd=exe.parent, env=env)
            try:
                self.wait(self.locate_main, "native Studio window", 20)
                self.wait(lambda: self.metric(70) > 0, "actual loaded score", 20)
                self.tap(0x78)
                self.wait(lambda: self.pmetric(100) == 1, "ordinary preparation open")
                self.wait(lambda: self.pmetric(101) == 1, "review ready")
                self.click_main(370, 32)
                self.wait(lambda: self.pmetric(129) == 0, "ordinary P09 panel")
            except BaseException:
                self.abort()
                raise

        def pmetric(self, key):
            return self.message(self.main, 0x8153, key)

        def proof(self, command):
            return self.message(self.main, COMMAND, command, 0)

        def request_close(self):
            require(native.post(self.main, 0x10, 0, 0), "cannot post real WM_CLOSE")

        def exit(self):
            require(self.process.wait(timeout=10) == 0, "native process failed to close")

        def marker(self):
            return self.library / "P09" / MARKER

    folder.mkdir(parents=True, exist_ok=False)
    before = sha(midi)
    report = dict(schema=SCHEMA, commit=commit, scope="synthetic-owned-workers",
                  ordinary_sha256=sha(ordinary), fixture_sha256=sha(fixture),
                  source_sha256=before, physical_audio=False, physical_game=False,
                  physical_keyboard=False, full_T43_accepted=False, cases=[])
    normal = Studio(ordinary, folder / "ordinary" / "profile")
    try:
        for _, mode, _ in CASES:
            normal.proof(mode)
        time.sleep(.12)
        refused = normal.pmetric(140) == 0 and normal.pmetric(141) == 0
        require(refused and not normal.marker().exists(), "ordinary binary admitted fixture")
        report["ordinary"] = dict(pid=normal.process.pid, fixture_refused=refused,
                                  busy=normal.pmetric(140), live=normal.pmetric(141),
                                  marker_absent=True)
        normal.request_close()
        normal.exit()
        report["ordinary"]["exit"] = normal.process.returncode
    finally:
        normal.abort()
    for name, mode, clean in CASES:
        owner = Studio(fixture, folder / name / "profile")
        try:
            require(owner.proof(mode) == 1, "fixture owner admission")
            owner.wait(lambda: owner.proof(10) == 1, "real lease and worker ready")
            row = dict(name=name, mode=mode, clean_expected=clean,
                       pid=owner.process.pid, hwnd=int(owner.main),
                       ready_flags=owner.proof(12))
            expected_ready, expected_pending = (25, 27) if mode >= 5 else (9, 11)
            require(row["ready_flags"] == expected_ready and owner.marker().is_file(),
                    "fixture did not own its durable marker")
            owner.request_close()
            owner.wait(lambda: owner.proof(10) == 2 and owner.proof(12) == expected_pending,
                       "WM_CLOSE signaled Stop and retained worker")
            row["pending_flags"] = owner.proof(12)
            owner.request_close()
            time.sleep(.18)
            row["retained_before_release"] = owner.process.poll() is None and bool(native.is_visible(owner.main))
            row["repeat_close_flags"] = owner.proof(12)
            row["late_start_refused"] = owner.proof(mode) == -1
            owner.tap(27)
            row["late_back_flags"] = owner.proof(12)
            require(row["retained_before_release"] and row["repeat_close_flags"] == expected_pending
                    and row["late_start_refused"] and row["late_back_flags"] == expected_pending,
                    "late/repeated command bypassed owned close")
            row["release"] = owner.proof(11)
            require(row["release"] == 1, "worker cleanup gate not released")
            if clean:
                # No second close after release: only the original window
                # intent can finish this actual native process.
                owner.exit()
                row.update(automatic_exit=True, after_failed_cleanup_flags=None,
                           explicit_exit_after_failure=False)
            else:
                owner.wait(lambda: owner.proof(12) == 12, "joined unconfirmed terminal owner")
                time.sleep(.25)
                require(owner.process.poll() is None and native.is_visible(owner.main)
                        and owner.pmetric(142) == 1 and owner.proof(mode) == -1,
                        "uncertain cleanup failed to block restart or automatic exit")
                row.update(automatic_exit=False, after_failed_cleanup_flags=owner.proof(12),
                           explicit_exit_after_failure=True)
                owner.request_close()
                owner.exit()
            marker = owner.marker().read_bytes()
            require(marker == (b"PNP09S01C" if clean else b"PNP09S01A"),
                    "durable marker contradicted cleanup result")
            retained = folder / name / MARKER
            retained.write_bytes(marker)
            row.update(exit=owner.process.returncode, source_unchanged=sha(midi) == before,
                       marker_sha256=sha(retained))
            report["cases"].append(row)
            (folder / "close-receipt.json").write_text(
                json.dumps(report, indent=2, ensure_ascii=False)+"\n", encoding="utf-8")
        finally:
            owner.abort()
    print(json.dumps(verify(folder, commit, ordinary, fixture, midi), sort_keys=True))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=("run", "readback"))
    for name in ("folder", "commit", "ordinary", "fixture", "bank", "midi"):
        p.add_argument(name, type=str if name == "commit" else Path)
    args = p.parse_args()
    folder = args.folder.resolve()
    ordinary, fixture, bank, midi = [v.resolve(strict=True) for v in
                                    (args.ordinary, args.fixture, args.bank, args.midi)]
    if args.action == "run":
        run(folder, args.commit, ordinary, fixture, bank, midi)
    else:
        print(json.dumps(verify(folder, args.commit, ordinary, fixture, midi), sort_keys=True))


if __name__ == "__main__":
    main()
