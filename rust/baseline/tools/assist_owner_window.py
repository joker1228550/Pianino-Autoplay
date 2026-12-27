#!/usr/bin/env python3
"""Ordinary Home/Library/Studio Assist choices and a short saved-review visit.

Usage: python -B assist_owner_window.py EXE BANK OUTPUTDIR PRODUCT_COMMIT
Only the existing original nine-note fixture is installed into an isolated
library. The executable starts at Home, without --part or a positional MIDI.
Every product action uses actual UIA patterns. The six owned keyboard messages
and --ci clock are software observations, never physical keyboard/audio proof.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import struct
import subprocess
import time
import traceback

from accessibility_receipt import require, tree
from accessibility_window import Client
from attempt_review_window import Proof as ReviewProof
from attempt_review_receipt import HIT_TIMES, fixture_bytes, ranking_bytes, saved_action_ready, summary
from browser_window import MAIN_CLASS, Win32
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from recognition_window import Window as NativePanel, api, get_client, get_dpi, is_enabled
from assist_owner_receipt import (CAPTURES, FALSE_FLAGS, METRICS, PANEL_CLASS, SCHEMA,
    geometry, native_tree, preview_contract, review_idle, source_binding)

window_owner = api("GetWindow", W.HWND, W.HWND, W.UINT)


class AssistPanel(NativePanel):
    def __init__(self, process, hwnd, owner):
        # Reuse the existing owned-HWND PrintWindow reader, without launching
        # its unrelated recognition window or creating any fake application UI.
        self.process, self.hwnd, self.owner, self.layout_dpi = process, hwnd, owner, None

    def geometry(self):
        client = W.RECT()
        require(get_client(self.hwnd, C.byref(client)) and 0 < client.right <= 1280
                and 0 < client.bottom <= 720 and get_dpi(self.hwnd) == 96,
                "Assist native panel client geometry")
        require(window_owner(self.hwnd, 4) == self.owner and not is_enabled(self.owner),
                "Assist dialog ownership changed")
        return dict(client=[client.right, client.bottom], dpi=96)


class Proof(ReviewProof):
    def __init__(self, exe, bank, output, commit):
        self.exe, self.bank = (Path(p).resolve(strict=True) for p in (exe, bank))
        self.output = Path(output).resolve()
        self.output.mkdir(parents=True, exist_ok=False)
        self.ui, self.process, self.hwnd, self.client, self.panel = Win32(), None, None, None, None
        self.kind, self.waiting_for, self.expected = "studio", "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit, execution_completed=False,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(), clean_exits=0,
            processes=[], process_exits=[], commands=[], observations=[], captures=[],
            source_files=source_binding(commit), files=[], strikes=[], cleanup_errors=[],
            fixture_clocked_output=True, **dict.fromkeys(FALSE_FLAGS, False))

    def launch(self, label, *, assist_profile=None, game_assist_profile=None):
        self.label, self.work = label, self.output / "work" / label
        self.practice = self.work / "Practice"
        music, records = self.work / "Music", self.practice / "Records"
        music.mkdir(parents=True)
        records.mkdir(parents=True)
        self.midi = music / "Original nine-note exercise.mid"
        self.midi.write_bytes(fixture_bytes())
        # Normal indexed library input, using the real PNMUSIC1 storage codec.
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 44, 1, 0))
        index.extend(struct.pack("<QB", 43, 0) + sha256(self.midi.read_bytes()).digest())
        for value in ("Original nine-note exercise", str(self.midi)):
            encoded = value.encode("utf-8")
            index.extend(struct.pack("<I", len(encoded)) + encoded)
        (music / "music.pnlib").write_bytes(index + sha256(index).digest())
        for name in ("neon-performance-results3187.json", "neon-performance-results3187.json.bak"):
            (records / name).write_bytes(ranking_bytes())
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(self.work / "Local"), APPDATA=str(self.work / "Roaming"),
            PIANINO_PRACTICE_DIR=str(self.practice), PIANINO_LIBRARY_DIR=str(music),
            PIANINO_RECOVERY_DIR=str(self.work / "Versions"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(self.work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(self.work / "submitted.bgra"))
        if assist_profile is not None:
            env["PIANINO_ASSIST_PROFILE"] = str(assist_profile)
        if game_assist_profile is not None:
            env["PIANINO_GAME_ASSIST_PROFILE"] = str(game_assist_profile)
        args = [str(self.exe), "--ci", "--extended-keys", "--layout", "studio", str(self.bank)]
        self.process = subprocess.Popen(args, cwd=self.exe.parent, env=env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "ordinary Assist window", 25)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous ordinary Studio window")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(315) == 1 and not self.metric(981), "ordinary empty Home", 25)
        self.resize()
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=label, pid=self.process.pid, hwnd=int(self.hwnd), args=args))
        if self.client is None:
            self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.call(label + "-bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.kind, self.panel = "studio", None

    def observe(self, step, *, page=None, check=None, phase=None):
        self.wait(lambda: review_idle(self.metric(981), self.review(0), self.review(1), page)
                  and (phase is None or self.phase() == phase), step, 20)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            response = self.call(f"{step}-snapshot-{attempt}", "snapshot", allow_error=True)
            read = native_tree if self.kind == "panel" else tree
            nodes = read(response["result"], self.process.pid) if snapshot_reply(response) else None
            if nodes is not None and (check is None or check(nodes)):
                geometry(nodes, self.size if self.kind == "studio" else None)
                break
            time.sleep(.025)
        else:
            raise ValueError("Assist visible state did not settle: " + step)
        item = dict(step=step, process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]), kind=self.kind, size=list(self.size), phase=self.phase(),
            values={str(key): self.metric(key) for key in METRICS},
            review={str(key): self.review(key) for key in range(20)})
        if self.kind == "panel":
            panel_geometry = self.panel.geometry()
            item.update(panel_hwnd=int(self.panel.hwnd), panel_owner=int(window_owner(self.panel.hwnd, 4)),
                        parent_enabled=bool(is_enabled(self.hwnd)), panel_size=panel_geometry["client"])
        self.evidence["observations"].append(item)
        return nodes

    def shot(self, name):
        require(name in CAPTURES, "unexpected Assist capture")
        if self.kind == "panel":
            self.evidence["captures"].append(self.panel.capture(self.output / name))
        else:
            self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=self.evidence["observations"][-1]["step"], command=len(self.evidence["commands"]),
            pid=self.process.pid, hwnd=int(self.hwnd), kind=self.kind)

    def bind_panel(self, step):
        self.wait(lambda: len(self.ui.find(self.process, PANEL_CLASS)) == 1, "Assist native choices", 20)
        hwnd = self.ui.find(self.process, PANEL_CLASS)[0]
        self.panel = AssistPanel(self.process, hwnd, self.hwnd)
        self.panel.geometry()
        self.call(step, "bind-native-settings", pid=self.process.pid, hwnd=int(hwnd))
        self.kind = "panel"

    def panel_close(self, step, button):
        self.invoke(step, str(button))
        self.wait(lambda: not self.ui.find(self.process, PANEL_CLASS) and bool(is_enabled(self.hwnd)),
                  "Assist panel closed and owner enabled", 20)
        self.panel, self.kind = None, "studio"
        self.call(step + "-rebind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def choose(self, label, control, index):
        self.call(label, "select-index", id=str(control), text="", number=index)

    def choices(self, step, mode, ceiling, speed):
        # Only retry fresh reads. A native selection/invocation is never replayed.
        def ready(nodes):
            try:
                preview_contract(nodes, mode, ceiling, speed)
                return True
            except ValueError:
                return False
        return self.observe(step, phase="Ready", check=ready)

    def ordinary(self, label):
        self.launch(label)
        self.observe(label + "-home", check=lambda n: "home.music" in n)
        self.invoke(label + "-open-library", "home.music")
        self.observe(label + "-library", check=lambda n: "library.song.43" in n)
        self.invoke(label + "-open-song", "library.song.43")
        self.observe(label + "-studio", phase="Ready", check=lambda n: "studio.assist" in n
                     and self.metric(286) == 43 and self.metric(70) == 9 and self.metric(981) == 0)
        if label == "guard":
            self.call("guard-keep-assist", "keep", id="studio.assist", key="guard-assist")
        self.invoke(label + "-open-assist", "studio.assist")
        self.bind_panel(label + "-panel-bind")

    def guard(self):
        self.ordinary("guard")
        self.retain(self.midi, "original.mid")
        self.choices("guard-default", 2, 2, 3)
        self.shot("choices-default.png")
        for index in range(5):
            self.choose(f"guard-select-fixed-{index}", 1001, index)
            self.choices(f"guard-fixed-{index}", index, 2, 3)
        self.choose("guard-select-adaptive", 1001, 5)
        for index in range(5):
            self.choose(f"guard-select-ceiling-{index}", 1002, index)
            self.choices(f"guard-adaptive-{index}", 5, index, 3)
        self.choose("guard-ceiling-easy", 1002, 1)
        for index in range(4):
            self.choose(f"guard-select-speed-{index}", 1003, index)
            self.choices(f"guard-speed-{index}", 5, 1, index)
        self.choose("guard-slow-for-refusal", 1003, 0)
        self.choices("guard-selected", 5, 1, 0)
        self.shot("choices-adaptive.png")
        self.panel_close("guard-start", 1006)
        self.observe("guard-playing", phase="Playing")
        self.shot("guard-playing-880.png")
        refusal = self.call("guard-active-change-denied", "retained-invoke", key="guard-assist", allow_error=True)
        require(refusal.get("ok") is False and refusal.get("error") in (
                "System.Windows.Automation.ElementNotEnabledException",
                "System.Windows.Automation.ElementNotAvailableException"), "active Assist setup was not refused")
        require(not self.ui.find(self.process, PANEL_CLASS), "active Assist created settings panel")
        self.observe("guard-after-refusal", phase="Playing")
        self.invoke("guard-stop", "studio.stop")
        self.observe("guard-stopped", phase="Stopped")
        self.invoke("guard-open-analysis", "studio.lesson")
        self.observe("guard-analysis", phase="Stopped", check=lambda n: "lesson.command.1795" in n)
        self.invoke("guard-open-settings", "lesson.command.1795")
        self.bind_panel("guard-settings-bind")
        self.choose("guard-change-unaccepted", 1001, 4)
        self.observe("guard-settings-unaccepted", phase="Stopped", check=lambda n:
                     n.get("1001", {}).get("selection_names") == ["Эксперт"])
        self.panel_close("guard-cancel-settings", 1007)
        self.observe("guard-settings-cancelled", phase="Stopped")
        self.retain(self.midi, "guard-source-after.mid")
        self.close()

    def performance(self):
        self.ordinary("review")
        self.retain(self.practice / "Records/neon-performance-results3187.json", "ranking-before.bin")
        self.choose("review-select-adaptive", 1001, 5)
        self.choose("review-select-easy", 1002, 1)
        self.choose("review-select-full-speed", 1003, 3)
        self.choices("review-selected", 5, 1, 3)
        self.panel_close("review-start", 1006)
        # Establish the owned main-window focus used by the existing short
        # review proof. The audio starts only through the native Start button.
        self.ui.message(self.hwnd, 7)
        self.wait(lambda: self.phase() == "Playing", "ordinary Assist starts selected take")
        for milliseconds in HIT_TIMES:
            self.strike(milliseconds)
        self.observe("review-finished", phase="Finished")
        self.shot("review-finished-880.png")
        self.resize(1280, 720)
        self.observe("review-finished-wide", phase="Finished")
        self.shot("review-finished-1280.png")
        self.resize()
        self.invoke("review-lesson", "studio.lesson")
        live = self.observe("review-live", page=0, phase="Finished", check=lambda n: "review.save" in n)
        self.invoke("save-review", "review.save")
        self.wait(lambda: self.review(1) == 0 and
                  len(list((self.practice / "AttemptReviews").glob("*.pnreview"))) == 1,
                  "ordinary Assist explicit detail saved", 20)
        self.observe("review-save-settled", page=0, phase="Finished", check=lambda n: saved_action_ready(n, live))
        self.retain(self.detail_path(), "saved-detail.pnreview")
        self.invoke("open-saved", "review.saved")
        self.observe("review-list", page=1, check=lambda n: "review.item.0" in n)
        self.invoke("open-detail", "review.open")
        self.observe("review-detail", page=2, check=lambda n: "review.context" in n)
        for index in range(1, 8):
            self.invoke(f"review-next-{index}", "review.event-next")
            self.observe(f"review-event-{index}", page=2,
                         check=lambda n, at=index: f"review.event.{at}" in n)
        self.observe("saved-detail", page=2, phase="Finished", check=lambda n: "review.event.7" in n)
        self.shot("review-saved-880.png")
        self.retain(self.practice / "practice.pnh", "summary-before.bin")
        self.invoke("prepare-exercise", "review.repeat")
        self.observe("exercise-ready", page=4, phase="Ready", check=lambda n: n.get("review.return", {}).get("enabled"))
        self.shot("exercise-ready-880.png")
        self.invoke("return-without-start", "review.return")
        self.observe("returned-without-start", page=2, phase="Finished", check=lambda n: "review.event.7" in n)
        self.retain(self.practice / "practice.pnh", "summary-after-preparation.bin")
        self.invoke("prepare-exercise-again", "review.repeat")
        self.observe("exercise-ready-again", page=4, phase="Ready")
        self.ui.message(self.hwnd, 7)
        self.invoke("start-exercise", "lesson.command.13")
        self.observe("exercise-finished", page=4, phase="Finished", check=lambda n: n.get("review.return", {}).get("enabled"))
        self.shot("exercise-finished-880.png")
        self.wait(lambda: len(summary((self.practice / "practice.pnh").read_bytes())) == 2,
                  "separate local exercise summary", 20)
        self.retain(self.practice / "practice.pnh", "summary-after-exercise.bin")
        self.invoke("return-after-exercise", "review.return")
        self.observe("returned", page=2, phase="Finished", check=lambda n: "review.event.7" in n)
        self.shot("returned-880.png")
        self.retain(self.detail_path(), "returned-detail.pnreview")
        self.retain(self.practice / "practice.pnh", "summary-after-return.bin")
        self.retain(self.practice / "Records/neon-performance-results3187.json", "ranking-after.bin")
        self.retain(self.practice / "Records/neon-performance-results3187.json.bak", "ranking-backup-after.bin")
        self.retain(self.midi, "review-source-after.mid")
        self.close()

    def run(self):
        self.guard()
        self.performance()
        self.client.finish()
        self.evidence["execution_completed"] = True

    def cleanup(self):
        # Retain the first failure and every observation. Cleanup never reruns
        # a failed interaction or substitutes a successful synthetic result.
        if "failure" in self.evidence and "failure_state" not in self.evidence:
            self.evidence["failure_state"] = self.failure_state()
            if self.process is not None and self.process.poll() is None and self.hwnd:
                try:
                    self.evidence["failure_state"]["review_owner"] = dict(home=self.metric(315),
                        training=self.metric(981), view=self.review(0), busy=self.review(1))
                    if self.client is not None:
                        self.call("failure-read-only-snapshot", "snapshot", allow_error=True)
                except Exception as error:
                    self.evidence["failure_state"]["snapshot_error"] = f"{type(error).__name__}: {error}"
        if self.process is not None and self.process.poll() is None:
            try:
                for hwnd in self.ui.find(self.process, PANEL_CLASS):
                    self.ui.message(hwnd, 0x10)
                if self.hwnd:
                    self.close()
            except BaseException as error:
                self.evidence["cleanup_errors"].append(f"{type(error).__name__}: {error}")
            if self.process is not None and self.process.poll() is None:
                self.process.kill()
                self.process.wait(timeout=10)
        if self.client is not None:
            try:
                self.client.cleanup()
            except BaseException as error:
                self.evidence["cleanup_errors"].append(f"{type(error).__name__}: {error}")
        self.evidence["elapsed_ms"] = round((time.monotonic() - self.started) * 1000)
        with (self.output / "check.json").open("x", encoding="utf-8", newline="\n") as stream:
            json.dump(self.evidence, stream, ensure_ascii=False, indent=2, allow_nan=False)
            stream.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("commit")
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            waiting_for=proof.waiting_for, traceback=traceback.format_exc())
        raise
    finally:
        proof.cleanup()


if __name__ == "__main__":
    main()
