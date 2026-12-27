#!/usr/bin/env python3
"""Exercise I01 through owned UIA actions and real native file choosers.

Only the existing synthetic nine-note exercise variants and corrupt local
fixture are selected. The driver never sends global input, scans external
folders or starts catalog/network/model work.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import time
import traceback

from accessibility_receipt import require
from assist_owner_window import window_owner
from recognition_window import is_enabled
from r2_personal_assist_window import Proof as PersonalProof
from r2_settings_receipt import EDITORS, editor_ready
from r2_import_receipt import (CAPTURES, DIALOGS, LIBRARY_METRICS, NATIVE_NAMES, PROFILE_DIRECTORY, PROFILE_NAME, SCHEMA,
    digest, hub, preserved, source_binding)
from r2_personal_assist_inputs import fixture_bytes


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit),
            native_dialogs=[], native_panels=[], system_closes=[], interrupted_scrubs=[], scan_closes=[])
        directory = self.output / PROFILE_DIRECTORY
        directory.mkdir(parents=True, exist_ok=True)
        self.midi_settings = directory / PROFILE_NAME
        self.scan_source = self.music / NATIVE_NAMES["scan.mid"]
        self.scan_source.write_bytes(fixture_bytes(changed=True))
        self.retain(self.scan_source, "scan.mid")
        self.import_environment = dict(PIANINO_LIBRARY_NATIVE_PICKER=str(self.music),
            PIANINO_MIDI_IMPORT_PROFILE=str(self.midi_settings), PIANINO_PAUSE_SCAN=self.scan_source.name)
        self.library = self.music / "music.pnlib"

    def environment(self):
        env = super().environment()
        env.update(self.import_environment)
        return env

    def launch(self, label):
        try:
            super().launch(label)
        finally:
            if self.evidence["launch_attempts"] and self.evidence["launch_attempts"][-1]["label"] == label:
                self.evidence["launch_attempts"][-1]["import_environment"] = self.import_environment

    def observe(self, step, **kwargs):
        nodes = super().observe(step, **kwargs)
        self.evidence["observations"][-1].update(
            project_sha256=b"".join((self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff).to_bytes(4, "little")
                for key in range(48, 56)).hex(),
            document_metrics={str(key): self.ui.message(self.hwnd, 0x816a, key) for key in (18, 19)},
            transfer_metrics=[self.metric(key) for key in (250, 251, 258, 259, 260)],
            library_metrics={str(key): self.metric(key) for key in LIBRARY_METRICS})
        return nodes

    def hub(self, step, *, assist=False):
        def ready(nodes):
            try:
                hub(nodes, assist=assist)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready)

    def press(self, step, key):
        self.owned()
        self.key(key)
        self.evidence["owned_keys"].append(dict(step=step, key=key, physical=False))

    def shot(self, name):
        step, size = CAPTURES[name]
        require(self.kind == "studio" and self.size == size
                and self.evidence["observations"][-1]["step"] == step, "Import capture state/size")
        self.owned()
        self.capture(name)
        path = self.output / name
        self.evidence["captures"][-1].update(bytes=path.stat().st_size, sha256=digest(path.read_bytes()),
            step=step, command=len(self.evidence["commands"]), process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def native_api(self, name, result, *args):
        function = getattr(self.ui.user, name)
        function.restype, function.argtypes = result, args
        return function

    def class_of(self, hwnd):
        name = C.create_unicode_buffer(128)
        require(self.ui.class_name(hwnd, name, len(name)), "Import native class unavailable")
        return name.value

    def pid_of(self, hwnd):
        pid = W.DWORD()
        require(hwnd and self.ui.pid(hwnd, C.byref(pid)), "Import native handle unavailable")
        return pid.value

    def filename(self, dialog):
        enum = self.native_api("EnumChildWindows", W.BOOL, W.HWND, self.ui.ENUM, W.LPARAM)
        parent = self.native_api("GetParent", W.HWND, W.HWND)
        is_child = self.native_api("IsChild", W.BOOL, W.HWND, W.HWND)
        control_id = self.native_api("GetDlgCtrlID", C.c_int, W.HWND)
        known, alternatives = [], []

        @self.ui.ENUM
        def inspect(hwnd, _):
            pid, name = W.DWORD(), C.create_unicode_buffer(128)
            self.ui.pid(hwnd, C.byref(pid))
            self.ui.class_name(hwnd, name, len(name))
            if pid.value != self.process.pid or not self.ui.visible(hwnd) or not self.ui.enabled(hwnd) or name.value != "Edit":
                return True
            exact = control_id(hwnd) == 0x480
            combo, ancestor = False, parent(hwnd)
            for _ in range(16):
                if not ancestor or ancestor == dialog or not is_child(dialog, ancestor):
                    break
                name = C.create_unicode_buffer(128)
                self.ui.class_name(ancestor, name, len(name))
                exact |= control_id(ancestor) == 0x47c
                combo |= name.value.startswith("ComboBox")
                ancestor = parent(ancestor)
            if exact:
                known.append(hwnd)
            elif combo:
                alternatives.append(hwnd)
            return True

        enum(dialog, inspect, 0)
        candidates = known if known else alternatives
        return candidates[0] if len(candidates) == 1 else None

    def child_ancestors(self, dialog, child):
        parent = self.native_api("GetParent", W.HWND, W.HWND)
        is_child = self.native_api("IsChild", W.BOOL, W.HWND, W.HWND)
        require(self.pid_of(child) == self.process.pid and is_child(dialog, child)
                and self.ui.visible(child) and self.ui.enabled(child), "Import native child ownership changed")
        ancestors, current = [], child
        for _ in range(16):
            current = parent(current)
            require(current and current not in ancestors and current != child
                    and self.pid_of(current) == self.process.pid, "Import native ancestor ownership changed")
            ancestors.append(int(current))
            if current == dialog:
                return ancestors
        raise ValueError("Import native child escaped its bounded dialog ancestry")

    def choose(self, step):
        label, ident, title, selected = DIALOGS[step]
        self.invoke(label, ident)
        command = len(self.evidence["commands"])
        state = {}

        def ready():
            for hwnd in self.ui.find(self.process, "#32770"):
                if window_owner(hwnd, 4) != self.hwnd or self.ui.text(hwnd) != title:
                    continue
                if not self.ui.enabled(hwnd) or self.ui.enabled(self.hwnd):
                    continue
                edit = self.filename(hwnd) if selected else None
                if selected and not edit:
                    continue
                state.update(hwnd=hwnd, edit=edit)
                return True
            return False

        self.wait(ready, "owned native Import chooser: " + step, 20)
        hwnd = state["hwnd"]
        # Match the existing native chooser driver's population boundary.
        time.sleep(.18)
        self.owned()
        require(self.pid_of(hwnd) == self.process.pid and window_owner(hwnd, 4) == self.hwnd
                and self.class_of(hwnd) == "#32770" and self.ui.text(hwnd) == title
                and self.ui.visible(hwnd) and self.ui.enabled(hwnd) and not self.ui.enabled(self.hwnd),
                "Import chooser ownership changed")
        row = dict(step=step, command=command, **{"class": "#32770"}, title=title,
            pid=self.process.pid, hwnd=int(hwnd), owner=int(self.hwnd), parent_enabled=False,
            visible=True, enabled=True, physical=False, message=0x111, choice=1 if selected else 2,
            selection=None, filename=None)
        self.evidence["native_dialogs"].append(row)
        if selected:
            path = {"original.mid": self.midi, "corrupt.mid": self.corrupt, "scan.mid": self.scan_source}[selected]
            require(path.parent == self.music and path.is_file(), "Import fixture path escaped its owned directory")
            edit = state["edit"]
            ancestors = self.child_ancestors(hwnd, edit)
            require(self.class_of(edit) == "Edit", "Import filename class changed")
            self.ui.set_text(edit, str(path))
            actual = self.ui.text(edit)
            require(actual == str(path), "Import filename readback differs")
            row.update(selection=dict(file=selected, path=str(path), sha256=digest(path.read_bytes())),
                filename=dict(hwnd=int(edit), pid=self.process.pid, dialog=int(hwnd), parent=ancestors[0],
                    ancestors=ancestors, descendant=True, visible=True, enabled=True,
                    **{"class": "Edit"}, readback=actual))
        button = self.ui.child(hwnd, row["choice"])
        ancestors = self.child_ancestors(hwnd, button)
        row.update(button=int(button or 0), button_pid=self.pid_of(button), button_class=self.class_of(button),
            button_descendant=True, button_visible=True, button_enabled=True, button_ancestors=ancestors)
        require(row["button_class"] == "Button", "Import chooser button unavailable")
        require(self.ui.post(hwnd, 0x111, row["choice"], int(button)), "Import chooser command was not posted")
        self.wait(lambda: not self.ui.is_window(hwnd) and bool(self.ui.enabled(self.hwnd)),
                  "Import chooser returned: " + step, 20)
        row.update(closed=True, parent_enabled_after=True)

    def midi_editor(self, step, *, assist=False):
        self.invoke(step+"-open", "import.midi-settings")
        command = len(self.evidence["commands"])
        klass = "Pianino.Neon.Midi.Import.Settings"
        self.wait(lambda: len(self.ui.find(self.process, klass)) == 1, "Import MIDI editor", 20)
        hwnd = self.ui.find(self.process, klass)[0]
        require(self.pid_of(hwnd) == self.process.pid and window_owner(hwnd, 4) == self.hwnd
                and self.ui.enabled(self.hwnd), "Import MIDI editor owner/modal state")
        message, saved, error, controls = EDITORS["midi-import"]
        row = dict(step=step, command=command, **{"class": klass}, pid=self.process.pid,
            hwnd=int(hwnd), owner=int(self.hwnd), parent_enabled=True, close_message=0x10)
        self.evidence["native_panels"].append(row)
        actual = []
        for ident in controls:
            child = self.ui.child(hwnd, ident)
            actual.append(dict(id=ident, hwnd=int(child or 0), pid=self.pid_of(child), enabled=bool(is_enabled(child))))
        row["editor"] = dict(message=message,
            values={str(key): self.ui.message(hwnd, message, key) for key in (1, 2, saved, error)}, controls=actual)
        editor_ready(row, "midi-import")
        self.ui.message(hwnd, 0x10)
        self.wait(lambda: not self.ui.find(self.process, klass) and bool(self.ui.enabled(self.hwnd)), "Import MIDI Cancel returned", 20)
        row.update(closed=True, parent_enabled_after=True)
        require(not list(self.midi_settings.parent.glob(PROFILE_NAME+"*")), "Import MIDI Cancel wrote a profile")
        self.hub(step+"-returned", assist=assist)

    def legacy(self, prefix, *, assist=False):
        self.invoke(prefix+"-open-legacy", "import.legacy")
        self.observe(prefix+"-legacy", check=lambda nodes:
            "import.profile" in nodes and "import.back" in nodes and "import.open-file" not in nodes)
        if assist:
            self.shot("import-legacy-assist-880x520.png")
        self.invoke(prefix+"-legacy-back", "import.back")
        self.hub(prefix+"-legacy-returned", assist=assist)

    def interrupt_scrub_with_import(self, nodes):
        bounds, root = nodes["studio.seek"]["bounds"], nodes["pianino.studio"]["bounds"]
        x = int(bounds[0] - root[0] + bounds[2]/2)
        y = int(bounds[1] - root[1] + bounds[3]/2)
        require(0 <= x < self.size[0] and 0 <= y < self.size[1], "Import scrub point escaped the owned client")
        packed = x | (y << 16)
        row = dict(step="loaded-import-scrub-blocked", process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), source_command=self.evidence["observations"][-1]["command"],
            point=[x, y], down=[0x201, 1, packed], up=[0x202, 0, packed], physical=False)
        self.evidence["interrupted_scrubs"].append(row)
        self.owned()
        self.ui.message(self.hwnd, *row["down"])
        self.observe("loaded-scrub-preview", check=lambda n: n.get("studio.seek", {}).get("range", [0])[0] > 0)
        row["preview_command"] = self.evidence["observations"][-1]["command"]
        self.invoke("loaded-open-import", "navigation.import")
        row["navigation_command"] = len(self.evidence["commands"])
        self.hub("loaded-import-before-release")
        row["entered_command"] = self.evidence["observations"][-1]["command"]
        self.owned()
        self.ui.message(self.hwnd, *row["up"])
        self.hub("loaded-import-scrub-blocked")
        row["released_command"] = self.evidence["observations"][-1]["command"]

    def close_import(self):
        self.launch("close-import")
        self.observe("close-import-home", check=lambda nodes: "home.music" in nodes)
        self.invoke("close-import-open", "navigation.import")
        self.hub("close-import-page")
        self.owned()
        row = dict(step="close-import-page", process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            message=0x104, key=0x73, lparam=1 | (1 << 29), physical=False)
        self.ui.message(self.hwnd, row["message"], row["key"], row["lparam"])
        code = self.process.wait(timeout=10)
        require(code == 0, "Import Alt+F4 did not close cleanly")
        row["code"] = code
        self.evidence["system_closes"].append(row)
        self.evidence["process_exits"].append(dict(label=self.label, pid=self.process.pid, code=code))
        self.evidence["clean_exits"] += 1
        self.process, self.hwnd = None, None

    def close_library_scan(self):
        self.launch("close-library-scan")
        self.observe("scan-home", check=lambda nodes: "home.music" in nodes)
        self.invoke("scan-open-import", "navigation.import")
        self.hub("scan-import")
        stamp = self.library.stat().st_mtime_ns
        self.choose("scan-add-files")
        self.observe("scan-reading", check=lambda nodes:
            "library.action.back" in nodes and self.metric(198) == 1
            and self.metric(288) == self.metric(289) == 1 and self.metric(191) == 3)
        self.retain(self.library, "library-scanning.bin")
        self.owned()
        row = dict(process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]), message=0x10, wparam=0, lparam=0, physical=False,
            before_mtime_ns=stamp)
        self.evidence["scan_closes"].append(row)
        started = time.monotonic()
        # Ordinary WM_CLOSE is sent while the actual file reader is held at
        # its existing CI file boundary. No completion/cancel result is injected.
        self.close()
        row.update(code=0, elapsed_ms=round((time.monotonic()-started)*1000),
            closed_mtime_ns=self.library.stat().st_mtime_ns)
        self.retain(self.library, "library-scan-closed.bin")
        self.retain(self.scan_source, "scan-after.mid")
        require(not Path(str(self.library)+".writing").exists(), "Scan close left an unfinished index")

        self.launch("reopen-library-scan")
        self.observe("scan-reopen-home", check=lambda nodes: "home.music" in nodes)
        self.invoke("scan-reopen-library", "home.music")
        self.observe("scan-reopened", check=lambda nodes:
            "library.action.back" in nodes and self.metric(198) == 0 and self.metric(191) == 3)
        row["reopened_mtime_ns"] = self.library.stat().st_mtime_ns
        self.retain(self.library, "library-scan-reopened.bin")
        require(not Path(str(self.library)+".writing").exists(), "Scan restart left an unfinished index")
        self.close()

    def run(self):
        self.retain(self.library, "library-before.bin")
        self.launch("import")
        self.observe("home-ready", check=lambda nodes: "home.music" in nodes)
        self.invoke("home-open-import", "navigation.import")
        self.hub("home-import")
        self.shot("import-home-880x520.png")
        self.choose("home-open-cancel")
        self.hub("home-open-cancelled")
        self.midi_editor("home-midi")
        for category in ("files", "folder"):
            self.choose("home-"+category+"-cancel")
            self.observe("home-"+category+"-music", check=lambda nodes: "library.action.back" in nodes)
            self.invoke("home-"+category+"-back", "library.action.back")
            self.hub("home-"+category+"-returned")
        self.invoke("home-open-archive", "import.archive")
        self.observe("home-archive", check=lambda nodes: self.metric(250) == 1 and self.metric(251) == 0)
        self.press("archive-escape", 27)
        self.observe("home-archive-music", check=lambda nodes: "library.action.back" in nodes)
        self.invoke("home-archive-back", "library.action.back")
        self.hub("home-archive-returned")
        self.legacy("home")
        self.press("home-escape", 27)
        self.observe("home-returned", check=lambda nodes: "home.music" in nodes)
        self.invoke("home-import-reopen", "navigation.import")
        self.hub("home-import-again")
        self.choose("open-original")
        self.wait(lambda: self.metric(692) == 1 and self.metric(690) == self.metric(691) == 0, "chosen original installation", 20)
        original_nodes = self.observe("original-opened", phase="Ready", check=lambda nodes:
            "studio.mode.semi" in nodes and "import.open-file" not in nodes and self.metric(70) == 9)
        original = self.evidence["observations"][-1]
        self.interrupt_scrub_with_import(original_nodes)
        self.resize(1366, 768)
        self.hub("loaded-import")
        self.shot("import-loaded-1366x768.png")
        self.choose("loaded-open-cancel")
        self.hub("loaded-open-cancelled")
        failed = self.metric(694)
        self.choose("loaded-corrupt")
        self.wait(lambda: self.metric(694) == failed+1 and self.metric(690) == self.metric(691) == 0,
                  "corrupt chosen file refused", 20)
        self.hub("loaded-corrupt-refused")
        preserved(original, self.evidence["observations"][-1])
        self.invoke("loaded-new", "import.new")
        self.observe("loaded-new", check=lambda nodes: "source.text.back" in nodes)
        self.invoke("loaded-new-cancel", "source.text.back")
        self.hub("loaded-new-returned")
        self.legacy("loaded")
        self.invoke("loaded-return-studio", "import.back")
        self.observe("loaded-studio-returned", phase="Ready", check=lambda nodes: "studio.play" in nodes)
        preserved(original, self.evidence["observations"][-1])
        self.resize()
        self.open_assist("import-assist")
        self.invoke("assist-select-profile", "1009")
        self.choices("assist-preview", 2, 2, 3, True, True)
        self.prepare("assist", "assist-prepared")
        self.observe("assist-playing", phase="Playing")
        self.invoke("assist-stop", "studio.stop")
        self.observe("assist-before-import", phase="Stopped")
        before = self.evidence["observations"][-1]
        self.check_preferences("assist-before-import", dict(level=2, fixed=True, speed=100), "assist-before.bin")
        self.call("keep-assist-play", "keep", id="studio.play", key="hidden-play")
        self.invoke("assist-open-import", "navigation.import")
        self.hub("assist-import", assist=True)
        self.shot("import-assist-880x520.png")
        refusal = self.call("hidden-play-refused", "retained-invoke", key="hidden-play", allow_error=True)
        require(refusal.get("ok") is False and refusal.get("error") in (
            "System.Windows.Automation.ElementNotAvailableException", "System.Windows.Automation.ElementNotEnabledException"),
            "Import allowed the hidden Play action")
        self.hub("hidden-play-unchanged", assist=True)
        self.press("hidden-start", 0x71)
        self.press("hidden-note", 0x41)
        self.hub("hidden-keys-unchanged", assist=True)
        self.midi_editor("assist-midi", assist=True)
        self.legacy("assist", assist=True)
        self.invoke("assist-return-studio", "import.back")
        self.observe("assist-after-import", phase="Stopped", check=lambda nodes: "studio.play" in nodes)
        preserved(before, self.evidence["observations"][-1], assist=True)
        self.check_preferences("assist-after-import", dict(level=2, fixed=True, speed=100), "assist-after.bin")
        for source, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"), (self.library, "library-after.bin")):
            self.retain(source, name)
        self.close()
        self.close_import()
        self.close_library_scan()
        self.client.finish()
        self.evidence["native_file_dialog_verified"] = True
        self.evidence["execution_completed"] = True

    def cleanup(self):
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                for hwnd in self.ui.find(self.process, "#32770"):
                    if window_owner(hwnd, 4) == self.hwnd:
                        self.ui.post(hwnd, 0x111, 2, int(self.ui.child(hwnd, 2) or 0))
            except BaseException as error:
                self.evidence["cleanup_errors"].append("Import dialog cleanup: "+str(error))
        super().cleanup()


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
