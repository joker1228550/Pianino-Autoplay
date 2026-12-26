#!/usr/bin/env python3
"""Exercise R2 Settings in a real Windows owner with local synthetic inputs.

Only explicit category entries, draft cancellation, owned key messages and
owned-window close messages are used. The existing nine-note exercise is local;
no catalog, model, playlist, game, physical audio or real user's profile is used.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import traceback

from accessibility_receipt import require
from assist_owner_window import window_owner
from recognition_window import is_enabled
from r2_personal_assist_window import Proof as PersonalProof
from r2_settings_receipt import (APPEARANCE_NAME, CAPTURES, EDITORS, PANELS, PROFILE_DIRECTORY, PROFILES,
    SCHEMA, appearance_file, digest, editor_ready, navigation_editor, navigation_surface,
    preserved, profiles_absent, settings, settings_drawer, settings_surface, source_binding)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), native_panels=[],
            system_closes=[], settings_profile_checks=[], owned_pointer=[], appearance_checks=[])
        directory = self.output / PROFILE_DIRECTORY
        directory.mkdir(parents=True, exist_ok=True)
        self.settings_profiles = {key: str(directory / name) for key, name in PROFILES.items()}

    def environment(self):
        env = super().environment()
        env.update(self.settings_profiles)
        return env

    def launch(self, label):
        try:
            super().launch(label)
        finally:
            if self.evidence["launch_attempts"] and self.evidence["launch_attempts"][-1]["label"] == label:
                self.evidence["launch_attempts"][-1]["settings_profiles"] = self.settings_profiles

    def check_profiles(self, step):
        self.evidence["settings_profile_checks"].append(dict(step=step, absent=profiles_absent(self.output)))

    def observe(self, step, **kwargs):
        nodes = super().observe(step, **kwargs)
        self.evidence["observations"][-1]["data_metrics"] = [self.ui.message(self.hwnd, 0x8166, key) for key in range(4)]
        self.evidence["observations"][-1]["appearance_metrics"] = {
            str(key): self.ui.message(self.hwnd, 0x8168, key) for key in (31, 34, 35, 37, 38)}
        return nodes

    def check_appearance(self, step, saved, retain=None):
        self.evidence["appearance_checks"].append(dict(step=step,
            command=len(self.evidence["commands"]), process=self.label, pid=self.process.pid if self.process else None,
            **appearance_file(self.output, saved=saved)))
        if retain:
            self.retain(self.output / PROFILE_DIRECTORY / APPEARANCE_NAME, retain)

    def appearance(self, step, scale, compact, applied_scale, applied_compact):
        def ready(nodes):
            try:
                navigation_editor(nodes, scale, compact, applied_scale, applied_compact)
                return True
            except ValueError:
                return False
        nodes = self.observe(step, check=ready)
        require(self.evidence["observations"][-1]["appearance_metrics"] ==
                navigation_editor(nodes, scale, compact, applied_scale, applied_compact),
                "Appearance draft changed live settings before Save")

    def navigation_state(self, step, *, compact, library=False):
        def ready(nodes):
            try:
                navigation_surface(nodes, compact=compact, library=library)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready)

    def navigation_choice(self):
        self.resize(1366, 768)
        self.navigation_state("navigation-labelled", compact=False, library=True)
        before = self.evidence["observations"][-1]
        self.check_appearance("navigation-labelled", False)
        self.invoke("navigation-open-settings", "navigation.settings")
        self.hub("navigation-settings")
        self.invoke("navigation-open-draft", "settings.appearance")
        self.appearance("navigation-draft-original", 100, False, 100, False)
        self.invoke("navigation-draft-choice", "appearance.navigation.compact")
        self.invoke("navigation-draft-scale", "appearance.scale.125")
        self.appearance("navigation-draft-compact", 125, True, 100, False)
        self.shot("settings-navigation-draft-1366x768.png")
        self.check_appearance("navigation-draft-compact", False)
        self.invoke("navigation-draft-cancel", "appearance.cancel")
        self.hub("navigation-cancelled-settings")
        self.check_appearance("navigation-cancelled-settings", False)
        self.invoke("navigation-cancel-return", "navigation.studio")
        self.navigation_state("navigation-cancelled-studio", compact=False, library=True)
        preserved(before, self.evidence["observations"][-1])

        self.invoke("navigation-save-settings", "navigation.settings")
        self.hub("navigation-save-settings")
        self.invoke("navigation-save-editor", "settings.appearance")
        self.appearance("navigation-save-original", 100, False, 100, False)
        self.invoke("navigation-save-choice", "appearance.navigation.compact")
        self.invoke("navigation-save-scale", "appearance.scale.125")
        self.appearance("navigation-save-draft", 125, True, 100, False)
        self.invoke("navigation-save", "appearance.save")
        nodes = self.hub("navigation-saved-settings")
        navigation_surface(nodes, compact=True)
        self.check_appearance("navigation-saved-settings", True, "navigation-saved.bin")
        self.invoke("navigation-save-return", "navigation.studio")
        self.navigation_state("navigation-saved-studio", compact=True, library=True)
        preserved(before, self.evidence["observations"][-1])
        self.shot("settings-navigation-compact-1366x768.png")
        self.resize()
        self.navigation_state("navigation-small", compact=True)
        preserved(before, self.evidence["observations"][-1])
        self.resize(1366, 768)
        self.navigation_state("navigation-wide-restored", compact=True, library=True)
        preserved(before, self.evidence["observations"][-1])

    def hub(self, step, *, home=False, execution=False):
        def ready(nodes):
            try:
                settings(nodes, home=home, execution=execution)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready)

    def press(self, step, key):
        self.owned()
        self.key(key)
        self.evidence["owned_keys"].append(dict(step=step, key=key, physical=False))

    def pointer(self, step, x, y):
        self.owned()
        require(0 <= x < self.size[0] and 0 <= y < self.size[1], "owned Settings pointer outside client")
        point = int(x) | (int(y) << 16)
        for message, keys in ((0x200, 0), (0x201, 1), (0x202, 0)):
            self.ui.message(self.hwnd, message, keys, point)
        self.evidence["owned_pointer"].append(dict(step=step, pid=self.process.pid, hwnd=int(self.hwnd),
            size=list(self.size), point=[int(x), int(y)], messages=[0x200, 0x201, 0x202], physical=False))

    def shot(self, name):
        step, size = CAPTURES[name]
        require(self.kind == "studio" and self.size == size
                and self.evidence["observations"][-1]["step"] == step, "Settings capture state/size")
        self.owned()
        self.capture(name)
        path = self.output / name
        self.evidence["captures"][-1].update(bytes=path.stat().st_size, sha256=digest(path.read_bytes()),
            step=step, command=len(self.evidence["commands"]), process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def category(self, step, entry, cancel, *, home=False):
        self.invoke(step + "-open", entry)
        self.observe(step, check=lambda n: cancel in n and n[cancel]["enabled"])
        if step == "home-appearance":
            self.invoke("appearance-drawer-open", "navigation.menu")
            nodes = self.observe("appearance-drawer", check=lambda n: "navigation.learning" in n)
            settings_drawer(nodes)
            self.press("appearance-drawer-escape", 27)
            self.observe("appearance-drawer-returned", check=lambda n:
                n.get("appearance.cancel", {}).get("enabled") is True)
        self.invoke(step + "-cancel", cancel)
        self.hub(step + "-returned", home=home)

    def native_category(self, step, *, home=False, execution=False):
        klass, modal = PANELS[step]
        self.invoke(step + "-open", "settings." + step.split("-", 1)[1])
        command = len(self.evidence["commands"])
        self.wait(lambda: len(self.ui.find(self.process, klass)) == 1, "owned Settings category: " + step, 20)
        hwnd = self.ui.find(self.process, klass)[0]
        pid = W.DWORD()
        require(self.ui.pid(hwnd, C.byref(pid)) and pid.value == self.process.pid
                and window_owner(hwnd, 4) == self.hwnd
                and bool(is_enabled(self.hwnd)) == (not modal), "Settings native category owner/modal state")
        row = dict(step=step, command=command, **{"class": klass}, pid=pid.value,
            hwnd=int(hwnd), owner=int(self.hwnd), parent_enabled=bool(is_enabled(self.hwnd)), close_message=0x10)
        self.evidence["native_panels"].append(row)
        category = step.split("-", 1)[1]
        if category in EDITORS:
            message, saved, error, controls = EDITORS[category]
            actual = []
            for ident in controls:
                child = self.ui.child(hwnd, ident)
                child_pid = W.DWORD()
                require(child and self.ui.pid(child, C.byref(child_pid)), "Settings editor control missing")
                actual.append(dict(id=ident, hwnd=int(child), pid=child_pid.value, enabled=bool(is_enabled(child))))
            row["editor"] = dict(message=message,
                values={str(key): self.ui.message(hwnd, message, key) for key in (1, 2, saved, error)}, controls=actual)
            editor_ready(row, category)
        self.ui.message(hwnd, 0x10)
        self.wait(lambda: not self.ui.find(self.process, klass) and bool(is_enabled(self.hwnd)),
                  "Settings native category closed: " + step, 20)
        row.update(closed=True, parent_enabled_after=bool(is_enabled(self.hwnd)))
        self.hub(step + "-returned", home=home, execution=execution)

    def system_close(self, section):
        label = "close-" + section
        self.launch(label)
        self.observe(label + "-home", check=lambda n: "home.music" in n)
        if section == "settings":
            self.resize(1366, 768)
            self.navigation_state("close-settings-compact-wide", compact=True)
            self.check_appearance("close-settings-compact-wide", True, "navigation-restarted.bin")
        self.invoke(label + "-open", "navigation." + section)
        step = label + "-page"
        if section == "settings":
            self.hub("close-settings-before-appearance", home=True)
            self.invoke("close-settings-open-appearance", "settings.appearance")
            self.appearance("close-settings-appearance", 125, True, 125, True)
            self.invoke("close-settings-draft-labelled", "appearance.navigation.labelled")
            self.invoke("close-settings-draft-normal", "appearance.scale.100")
            self.appearance("close-settings-draft", 100, False, 125, True)
            self.check_appearance("close-settings-draft", True)
            self.invoke("close-settings-cancel-draft", "appearance.cancel")
            self.hub(step, home=True)
            self.check_appearance(step, True)
        else:
            self.observe(step, check=lambda n: n.get("learning.assess", {}).get("enabled") is True)
        self.owned()
        row = dict(step=step, process=label, pid=self.process.pid, hwnd=int(self.hwnd),
            message=0x104, key=0x73, lparam=1 | (1 << 29), physical=False)
        self.ui.message(self.hwnd, row["message"], row["key"], row["lparam"])
        code = self.process.wait(timeout=10)
        require(code == 0, "owned section Alt+F4 did not close cleanly")
        row["code"] = code
        self.evidence["system_closes"].append(row)
        self.evidence["process_exits"].append(dict(label=label, pid=self.process.pid, code=code))
        self.evidence["clean_exits"] += 1
        self.process, self.hwnd = None, None

    def run(self):
        self.check_profiles("before-settings")
        self.launch("settings")
        self.observe("home-ready", check=lambda n: "home.music" in n)
        self.invoke("home-open-settings", "navigation.settings")
        self.hub("home-settings", home=True)
        self.shot("settings-home-880x520.png")
        self.call("keep-settings-shortcuts", "keep", id="settings.shortcuts", key="hidden-settings")
        self.invoke("settings-drawer-open", "navigation.menu")
        nodes = self.observe("settings-drawer", check=lambda n: "navigation.learning" in n)
        settings_drawer(nodes)
        refused = self.call("drawer-settings-refused", "retained-invoke", key="hidden-settings", allow_error=True)
        require(refused.get("ok") is False and refused.get("error") in (
            "System.Windows.Automation.ElementNotAvailableException", "System.Windows.Automation.ElementNotEnabledException"),
            "compact drawer accepted a covered Settings command")
        self.call("settings-drawer-focus", "focus", id="navigation.learning")
        self.press("settings-drawer-tab", 9)
        nodes = self.observe("settings-drawer-tab", check=lambda n:
            n.get("navigation.midi_catalog", {}).get("focused") is True)
        settings_drawer(nodes, focused="navigation.midi_catalog")
        self.press("settings-drawer-escape", 27)
        self.hub("drawer-settings-restored", home=True)
        self.invoke("outside-drawer-open", "navigation.menu")
        self.call("outside-drawer-focus", "focus", id="navigation.midi_catalog")
        nodes = self.observe("settings-outside-drawer", check=lambda n: "navigation.midi_catalog" in n)
        settings_drawer(nodes, focused="navigation.midi_catalog")
        self.pointer("settings-drawer-outside", 860, 510)
        self.hub("outside-settings-restored", home=True)
        self.press("outside-hidden-enter", 13)
        self.hub("outside-enter-keeps-settings", home=True)

        self.invoke("resize-drawer-open", "navigation.menu")
        self.call("resize-drawer-focus", "focus", id="navigation.menu")
        nodes = self.observe("settings-resize-drawer", check=lambda n: "navigation.learning" in n)
        settings_drawer(nodes, focused="navigation.menu")
        self.call("keep-drawer-menu", "keep", id="navigation.menu", key="hidden-menu")
        self.resize(1366, 768)
        nodes = self.hub("settings-resize-wide", home=True)
        settings_surface(nodes, wide=True)
        refused = self.call("resize-menu-refused", "retained-invoke", key="hidden-menu", allow_error=True)
        require(refused.get("ok") is False and refused.get("error") in (
            "System.Windows.Automation.ElementNotAvailableException", "System.Windows.Automation.ElementNotEnabledException"),
            "wide Settings accepted the former compact menu")
        x, y, width, height = nodes["settings.shortcuts"]["bounds"]
        origin = nodes["pianino.studio"]["bounds"]
        self.pointer("resize-first-click-shortcuts", int(x + width / 2 - origin[0]), int(y + height / 2 - origin[1]))
        self.observe("resize-shortcuts", check=lambda n: "controls.cancel" in n)
        self.press("resize-shortcuts-escape", 27)
        self.hub("settings-wide-restored", home=True)
        self.resize()
        nodes = self.hub("settings-resize-compact", home=True)
        settings_surface(nodes, wide=False)
        self.category("home-shortcuts", "settings.shortcuts", "controls.cancel", home=True)
        self.category("home-appearance", "settings.appearance", "appearance.cancel", home=True)
        self.invoke("home-data-open", "settings.data")
        self.observe("home-data", check=lambda n: self.ui.message(self.hwnd, 0x8166, 0) == 1)
        self.press("home-data-back", 27)
        self.hub("home-data-returned", home=True)
        self.native_category("home-updates", home=True)
        self.native_category("home-notifications", home=True)
        self.invoke("home-open-execution", "settings.execution")
        self.hub("home-execution", execution=True)
        self.shot("settings-execution-880x520.png")
        for name in ("preparation", "midi-import", "keyboard-timing", "playback"):
            self.native_category("home-" + name, execution=True)
        self.press("execution-escape", 27)
        self.hub("home-root-restored", home=True)
        self.press("home-escape", 27)
        self.observe("home-restored", check=lambda n: "home.music" in n)

        self.load_library()
        self.call("keep-loaded-play", "keep", id="studio.play", key="hidden-play")
        self.invoke("loaded-open-settings", "navigation.settings")
        self.resize(1366, 768)
        self.hub("loaded-settings-wide")
        self.shot("settings-studio-1366x768.png")
        refusal = self.call("hidden-play-refused", "retained-invoke", key="hidden-play", allow_error=True)
        require(refusal.get("ok") is False and refusal.get("error") in (
            "System.Windows.Automation.ElementNotAvailableException", "System.Windows.Automation.ElementNotEnabledException"),
            "Settings allowed the retained hidden Play action")
        self.hub("hidden-play-unchanged")
        self.press("hidden-start", 0x71)
        self.press("hidden-note", 0x41)
        self.hub("hidden-keys-unchanged")
        self.category("loaded-sound", "settings.sound", "sound.cancel")
        self.call("keyboard-focus-shortcuts", "focus", id="settings.shortcuts")
        self.press("keyboard-tab", 9)
        self.observe("keyboard-tab", check=lambda n: n.get("settings.appearance", {}).get("focused") is True)
        self.press("keyboard-enter", 13)
        self.observe("keyboard-appearance", check=lambda n: "appearance.cancel" in n)
        self.press("keyboard-escape", 27)
        self.hub("keyboard-settings-returned")
        self.invoke("loaded-return-studio", "navigation.studio")
        self.observe("loaded-studio-returned", phase="Ready", check=lambda n: "studio.play" in n)

        self.open_assist("settings-assist")
        self.invoke("settings-assist-select-profile", "1009")
        self.choices("assist-preview", 2, 2, 3, True, True)
        self.prepare("settings-assist", "assist-prepared")
        self.observe("assist-playing", phase="Playing")
        self.invoke("settings-assist-stop", "studio.stop")
        self.observe("assist-before-settings", phase="Stopped")
        before = self.evidence["observations"][-1]
        self.check_preferences("assist-before-settings", dict(level=2, fixed=True, speed=100), "assist-before.bin")
        self.invoke("assist-open-settings", "navigation.settings")
        self.resize()
        self.hub("assist-settings")
        self.shot("settings-assist-880x520.png")
        self.invoke("assist-open-execution", "settings.execution")
        self.hub("assist-execution", execution=True)
        self.native_category("assist-keyboard-timing", execution=True)
        self.invoke("assist-return-root", "settings.back")
        self.hub("assist-root-returned")
        self.invoke("assist-return-studio", "navigation.studio")
        self.observe("assist-after-settings", phase="Stopped", check=lambda n: "studio.play" in n)
        preserved(before, self.evidence["observations"][-1])
        self.check_preferences("assist-after-settings", dict(level=2, fixed=True, speed=100), "assist-after.bin")
        self.navigation_choice()
        self.retain(self.midi, "source-after.mid")
        self.retain(self.profile, "skill-after.json")
        self.close()
        self.system_close("settings")
        self.system_close("learning")
        self.check_profiles("after-settings")
        self.check_appearance("after-settings", True, "navigation-after.bin")
        self.client.finish()
        self.evidence["execution_completed"] = True


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("commit")
    parser.add_argument("inputs", type=Path)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, args.inputs)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            waiting_for=proof.waiting_for, traceback=traceback.format_exc(),
            child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally:
        proof.cleanup()
