#!/usr/bin/env python3
"""Ordinary fixed/adaptive Game Assist choices, target binding and cancellation.

The exact product opens from Home and the library. Every app action uses its
real UIA controls. A temporary visible target is owned by this test process;
the diagnostic app refuses output before creating any helper or output lease.
This route is preparation evidence, never a physical-game performance claim.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import os
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from assist_owner_receipt import LEVELS, PANEL_CLASS, SPEEDS, MODES
from assist_owner_window import Proof as AssistProof
from attempt_review_receipt import fixture_bytes
from game_assist_receipt import (DAMAGED, LOCAL_PROFILE, PLACEHOLDER, SCHEMA,
    choice_contract, native_tree, preview_contract, source_binding, verify)
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply


class Proof(AssistProof):
    def __init__(self, exe, bank, output, commit):
        super().__init__(exe, bank, output, commit)
        self.local_profile = self.output / "shared-profile" / "assist-settings.v1"
        self.game_profile = self.output / "shared-profile" / "game-assist-settings.v1"
        self.local_profile.parent.mkdir()
        self.local_profile.write_bytes(LOCAL_PROFILE)
        self.target_hwnd = None
        self.target_label = f"alt:V Pianino owned UI proof · PID {os.getpid()}"
        known = {row["file"] for row in self.evidence["source_files"]}
        self.evidence["source_files"].extend(row for row in source_binding(commit) if row["file"] not in known)
        self.evidence.update(schema=SCHEMA, passed=False, game_output_started=False,
            adaptive_game_accepted=False, scope="ordinary fixed/adaptive 100% preparation and cancellation only",
            game_observations=[], guards={}, targets=[])

    def launch(self, label):
        super().launch(label, assist_profile=self.local_profile, game_assist_profile=self.game_profile)

    def native(self, step, level, target=PLACEHOLDER, *, adaptive=False, check=None):
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            response = self.call(f"{step}-snapshot-{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                rows = native_tree(response["result"], self.process.pid)
                try:
                    preview_contract(rows, level, target, adaptive=adaptive)
                    if check is None or check(rows):
                        break
                except ValueError:
                    pass
            time.sleep(.025)
        else:
            raise ValueError("Game Assist native state did not settle: " + step)
        quiet = dict(frame=self.metric(0), phase=self.metric(740), run_id=self.metric(741),
                     training=self.metric(981), audition=self.metric(43))
        require(all(value == 0 for value in quiet.values()), "Game Assist preparation started playback")
        panel = {str(key): self.ui.message(self.panel.hwnd, 0x81e4, key) for key in range(1, 16)}
        require(panel["1"] == 1 and panel["2"] == (5 if adaptive else level)
                and panel["3"] == level and panel["5"] == 1 and panel["6"] == 8
                and panel["10"] == 1 and panel["4"] == 100 and panel["13"] == 0
                and panel["14"] == panel["15"] == -1, "Game Assist preparation started a live owner")
        self.panel.geometry()
        self.evidence["game_observations"].append(dict(step=step, command=len(self.evidence["commands"]),
            pid=self.process.pid, hwnd=int(self.panel.hwnd), level=level, adaptive=adaptive,
            target=target, quiet=quiet, panel=panel))
        return rows

    def panel_capture(self, name):
        row = self.panel.capture(self.output / name)
        row["bytes"] = (self.output / name).stat().st_size
        self.evidence["captures"].append(row)

    def game_panel(self, label):
        self.ordinary(label)
        # ordinary() opens the Studio mapping. LOCAL_PROFILE intentionally
        # leaves that slot unset; adaptive Hard/70% belongs only to Virtual
        # Piano, which is checked again after returning from the game draft.
        self.choices(label + "-local-before-game", 2, 2, 3)
        if label == "fresh":
            # The same native selectors serve local and game preparation.
            # Observe both routes on this exact executable before starting
            # any take; all choices remain an unsaved draft.
            for level in range(5):
                self.choose(f"fresh-local-select-fixed-{level}", 1001, level)
                self.choices(f"fresh-local-fixed-{level}", level, level, 3)
                self.choose(f"fresh-local-select-fixed-to-adaptive-{level}", 1001, 5)
                self.choices(f"fresh-local-fixed-to-adaptive-{level}", 5, level, 3)
                self.choose(f"fresh-local-select-adaptive-to-fixed-{level}", 1001, level)
                self.choices(f"fresh-local-adaptive-to-fixed-{level}", level, level, 3)
            self.choose("fresh-local-restore-medium", 1001, 2)
            self.choices("fresh-local-restored-medium", 2, 2, 3)
        self.panel_close(label + "-leave-local", 1007)
        self.observe(label + "-studio-before-mapping", phase="Ready", check=lambda rows:
                     rows.get("studio.mapping", {}).get("enabled") is True)
        self.invoke(label + "-virtual", "studio.mapping")
        self.observe(label + "-virtual-ready", phase="Ready", check=lambda rows:
                     "Virtual Piano" in rows.get("studio.mapping", {}).get("name", ""))
        self.invoke(label + "-game-destination", "studio.place.game")
        self.observe(label + "-automatic-game-preparation", phase="Ready", check=lambda rows:
                     "p09.back" in rows)
        self.invoke(label + "-leave-vocal", "p09.back")
        self.observe(label + "-game-source-draft", phase="Ready", check=lambda rows: "game.back" in rows)
        self.invoke(label + "-leave-game-draft", "game.back")
        self.observe(label + "-game-idle", phase="Ready", check=lambda rows:
                     rows.get("studio.place.game", {}).get("selected") is True
                     and rows.get("studio.mode.assisted", {}).get("enabled") is True)
        self.invoke(label + "-ordinary-game-assist", "studio.mode.assisted")
        self.bind_panel(label + "-game-bind")
        self.kind = "game"
        self.native(label + "-game-initial", 2)

    def select_game(self, step, ident, index):
        response = self.call(step, "select-index", id=str(ident), text="", number=index)
        return choice_contract(response["result"], str(ident), index, self.process.pid)

    def create_target(self):
        create = self.ui.user.CreateWindowExW
        create.restype = W.HWND
        create.argtypes = (W.DWORD, W.LPCWSTR, W.LPCWSTR, W.DWORD, C.c_int, C.c_int,
                           C.c_int, C.c_int, W.HWND, W.HMENU, W.HINSTANCE, C.c_void_p)
        hwnd = create(0x08000000, "STATIC", "alt:V Pianino owned UI proof", 0x10cf0000,
                      24, 24, 270, 120, None, None, None, None)
        require(hwnd, "owned target creation failed")
        self.target_hwnd = hwnd
        pid = W.DWORD()
        thread = self.ui.pid(hwnd, C.byref(pid))
        require(thread and pid.value == os.getpid() and pid.value != self.process.pid,
                "owned target identity differs")
        self.evidence["targets"].append(dict(hwnd=int(hwnd), pid=pid.value, thread=thread,
                                             label=self.target_label, physical_game=False))

    def destroy_target(self):
        if self.target_hwnd is not None:
            destroy = self.ui.user.DestroyWindow
            destroy.restype, destroy.argtypes = W.BOOL, (W.HWND,)
            require(destroy(self.target_hwnd), "owned target destruction failed")
            self.target_hwnd = None

    def no_writes(self, damaged):
        require(self.local_profile.read_bytes() == LOCAL_PROFILE, "game draft changed local adaptive preferences")
        require((self.game_profile.read_bytes() == DAMAGED) if damaged else not self.game_profile.exists(),
                "preparation/cancellation wrote game preferences")
        require(list(self.game_profile.parent.glob("*.recovery*")) == [], "draft recovery wrote a backup")
        require(not (self.work / "Music" / "P09").exists(), "diagnostic preparation created an output lease")
        require(self.midi.read_bytes() == fixture_bytes(), "game preparation changed original notes")

    def selected_target(self, prefix, level, *, adaptive=False):
        self.create_target()
        self.invoke(prefix + "-game-refresh", "1010")
        self.native(prefix + "-game-unselected-target", level, adaptive=adaptive)
        items = self.select_game(prefix + "-game-list-placeholder", 1009, 0)
        require(items.count(self.target_label) == 1, "owned target missing or ambiguous")
        self.select_game(prefix + "-game-select-target", 1009, items.index(self.target_label))
        self.native(prefix + "-game-selected-target", level, self.target_label, adaptive=adaptive)

    def leave_and_local(self, prefix):
        self.panel_close(prefix + "-cancel-game", 1007)
        self.observe(prefix + "-cancelled-source", phase="Ready", check=lambda rows:
                     rows.get("studio.place.game", {}).get("selected") is True)
        self.invoke(prefix + "-return-local", "studio.place.computer")
        self.bind_panel(prefix + "-local-bind")
        self.observe(prefix + "-local-choice-preserved", phase="Ready", check=lambda rows:
                     rows.get("1001", {}).get("selection_names") == [MODES[5]]
                     and rows.get("1002", {}).get("selection_names") == [LEVELS[3]]
                     and rows.get("1003", {}).get("selection_names") == [SPEEDS[1]])
        self.panel_close(prefix + "-cancel-local", 1007)

    def run(self):
        self.retain(self.local_profile, "local-before.bin")
        self.game_panel("fresh")
        denied = self.call("fresh-no-target-denied", "invoke", id="1006", allow_error=True)
        require(denied.get("ok") is False and denied.get("error") ==
                "System.Windows.Automation.ElementNotEnabledException", "unselected target allowed preparation")
        for level in range(5):
            self.select_game(f"fresh-game-select-level-{level}", 1001, level)
            self.native(f"fresh-game-level-{level}", level)
            self.select_game(f"fresh-game-select-fixed-to-adaptive-{level}", 1001, 5)
            self.native(f"fresh-game-fixed-to-adaptive-{level}", level, adaptive=True)
            self.select_game(f"fresh-game-select-adaptive-to-fixed-{level}", 1001, level)
            self.native(f"fresh-game-adaptive-to-fixed-{level}", level)
        self.panel_capture("game-fixed.png")
        self.selected_target("fresh", 4)
        self.panel_capture("game-explicit-target.png")
        self.invoke("fresh-game-explicit-prepare", "1006")
        self.native("fresh-game-diagnostic-refusal", 4, self.target_label, check=lambda rows:
                    "В диагностическом режиме доступен расчёт партии; игровой ввод не запускается." in rows["1005"]["name"])
        self.no_writes(False)
        self.destroy_target()
        self.invoke("fresh-game-refresh-vanished", "1010")
        self.native("fresh-game-vanished-target-cleared", 4)
        self.select_game("fresh-game-select-adaptive", 1001, 5)
        self.native("fresh-game-adaptive-initial", 4, adaptive=True)
        for level in range(5):
            self.select_game(f"fresh-game-select-ceiling-{level}", 1002, level)
            self.native(f"fresh-game-adaptive-ceiling-{level}", level, adaptive=True)
        self.panel_capture("game-adaptive.png")
        self.selected_target("fresh-adaptive", 4, adaptive=True)
        self.invoke("fresh-adaptive-game-explicit-prepare", "1006")
        self.native("fresh-adaptive-game-diagnostic-refusal", 4, self.target_label, adaptive=True,
                    check=lambda rows: "В диагностическом режиме доступен расчёт партии; игровой ввод не запускается."
                    in rows["1005"]["name"])
        self.no_writes(False)
        self.destroy_target()
        self.invoke("fresh-adaptive-game-refresh-vanished", "1010")
        self.native("fresh-adaptive-game-vanished-target-cleared", 4, adaptive=True)
        self.leave_and_local("fresh")
        self.no_writes(False)
        self.retain(self.midi, "fresh-source.mid")
        self.close()

        self.game_profile.write_bytes(DAMAGED)
        self.retain(self.game_profile, "game-damaged-before.bin")
        self.game_panel("damaged")
        rows = self.native("damaged-game-recovery-offered", 2)
        require("повреждён" in rows["1005"]["name"] and rows.get("1008", {}).get("enabled") is True,
                "damaged Game Assist preference lacks explicit recovery")
        self.panel_capture("game-recovery.png")
        self.invoke("damaged-game-stage-recovery", "1008")
        self.native("damaged-game-recovery-is-draft", 2)
        self.no_writes(True)
        self.leave_and_local("damaged")
        self.no_writes(True)
        self.retain(self.midi, "damaged-source.mid")
        self.retain(self.game_profile, "game-damaged-after.bin")
        self.retain(self.local_profile, "local-after.bin")
        self.close()
        self.client.finish()
        self.evidence.update(execution_completed=True, passed=True, guards=dict(no_target_refused=True,
            adaptive_diagnostic_start_refused=True, adaptive_draft_no_write=True,
            diagnostic_start_refused=True, vanished_target_cleared=True, cancellation_no_write=True,
            recovery_no_write=True, local_choice_preserved=True, original_source_preserved=True,
            no_output_lease_created=True))

    def cleanup(self):
        try:
            self.destroy_target()
        except BaseException as error:
            self.evidence["cleanup_errors"].append(f"target: {type(error).__name__}: {error}")
        super().cleanup()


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
    print(verify(args.output))


if __name__ == "__main__":
    main()
