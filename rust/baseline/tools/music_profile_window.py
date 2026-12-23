#!/usr/bin/env python3
"""Ordinary native import controls create two actual music-only profiles."""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from accessibility_receipt import require, tree
from accessibility_window import Client
from browser_window import MAIN_CLASS
from draft_profile_window import Proof as ProfileProof, Child
from music_profile_fixture import create, digest, PROFILE
from music_profile_receipt import (SCHEMA, SUBDIR, METRICS, FRAMES, sources, preview,
    parent_files, inventory, package, selection_state, verify, negative_controls)


class Proof(ProfileProof):
    def __init__(self, exe, bank, midi, output, commit):
        super().__init__(exe, bank, midi, output, commit, subdir=SUBDIR, schema=SCHEMA, source_names=sources())
        self.evidence["selection_barriers"] = []

    def fixture_command(self, label, *args):
        stdout, stderr = self.output/(label + ".stdout.txt"), self.output/(label + ".stderr.txt")
        with stdout.open("xb") as out, stderr.open("xb") as err:
            child = subprocess.Popen([str(self.worker), *map(str, args)], cwd=self.worker.parent,
                stdin=subprocess.DEVNULL, stdout=out, stderr=err)
            try: code = child.wait(timeout=45)
            except BaseException:
                child.kill(); child.wait(timeout=5); raise
        descriptors = []
        for path in (stdout, stderr):
            raw = path.read_bytes()
            row = dict(file=path.name, bytes=len(raw), sha256=digest(raw))
            self.evidence["files"].append(row); descriptors.append(row)
        self.evidence["fixture_commands"].append(dict(mode=args[0], argv=[str(self.worker), *map(str, args)], pid=child.pid, exit=code,
            worker_sha256=self.evidence["worker_sha256"], stdout=descriptors[0], stderr=descriptors[1]))
        require(code == 0 and stderr.read_bytes() == b"", "production music fixture command refused")
        return stdout.read_bytes()

    def launch_parent(self, work, label, fixture=None, saved=None):
        self.work, self.label = work, label
        work.mkdir(parents=True)
        local = work / "Local"
        for name, raw in parent_files().items():
            path = local/name; path.parent.mkdir(parents=True, exist_ok=True); path.write_bytes(raw)
        env = {key:value for key,value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(local), APPDATA=str(work/"Roaming"),
            PIANINO_LIBRARY_DIR=str(local/PROFILE/"Music"), PIANINO_RECOVERY_DIR=str(local/PROFILE/"Versions"),
            PIANINO_DESKTOP_PROFILE=str(local/PROFILE/"desktop-settings.v1"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_IMPORT_BANK=str(self.bank), PIANINO_MUSIC_DESTINATION=str(self.destination))
        if fixture:
            env.update(PIANINO_MUSIC_LEGACY=str(fixture/"App"), PIANINO_MUSIC_LOCAL=str(fixture/"Local"),
                       PIANINO_MUSIC_SOURCE=str(fixture/"Package"))
        if saved:
            env["PIANINO_MUSIC_SAVED"] = str(saved)
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank)],
            cwd=self.exe.parent, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "music parent window", 25)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous music parent")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(315) == 1, "music parent empty start", 25)
        self.resize(); self.ui.foreground(self.hwnd); self.owned()
        handle = self.ui.open_process(0x1000, False, self.process.pid)
        require(handle, "music parent process image handle")
        try:
            name, size = C.create_unicode_buffer(32768), W.DWORD(32768)
            require(self.ui.process_image(handle, 0, name, C.byref(size))
                    and Path(name.value).resolve(strict=True) == self.exe, "music parent executable identity")
        finally:
            self.ui.close_handle(handle)
        self.evidence["processes"].append(dict(label=label, pid=self.process.pid, hwnd=int(self.hwnd)))
        if self.client is None:
            self.client = Client(self.output, self.evidence)
        self.call(label + "_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def selection(self, label, identity, next_id, paths=None):
        # Invoke is asynchronous. Wait for the real panel owner revision
        # and a fresh next-action provider; never replay an accepted Invoke.
        before = self.metric(857)
        self.invoke(label, identity)
        self.wait(lambda: self.metric(857) == before + 1 and self.metric(850) == 1
                  and self.metric(852) == 0, "music selection " + label, 15)
        for attempt in range(12):
            reply = self.call(f"{label}_barrier_{attempt}", "snapshot")
            try:
                nodes = tree(reply["result"], self.process.pid)
                selection_state(nodes, next_id, paths or {})
                break
            except (ValueError, KeyError):
                if attempt == 11: raise
                time.sleep(.025)
        require(self.metric(857) == before + 1, "music owner changed during selection observation")
        self.evidence["selection_barriers"].append(dict(action=label, before=before,
            after=before+1, command=len(self.evidence["commands"]), process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd)))

    def observe(self, step, expected=None, check=None):
        if expected:
            self.wait(lambda: all(self.metric(key) == value for key,value in expected.items()), step, 30, expected)
        self.owned()
        for attempt in range(30):
            reply = self.call(step + "_snapshot_" + str(attempt), "snapshot")
            nodes = tree(reply["result"], self.process.pid)
            if check is None or check(nodes):
                break
            time.sleep(.025)
        else:
            raise ValueError("music UIA snapshot did not settle: " + step)
        values = {str(key): self.metric(key) for key in METRICS}
        require(values["0"] == values["43"] == values["70"] == 0, "music import started playback or opened document")
        self.evidence["observations"].append(dict(step=step, process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), command=len(self.evidence["commands"]), values=values))
        for name, stage in FRAMES.items():
            if stage == step:
                self.frame(name)
        return nodes

    def frame(self, name):
        # UIA publication can precede the first compositor paint. Retry only
        # an actually blank owned frame, preserving all other capture errors.
        for attempt in range(12):
            try:
                return super().frame(name)
            except ValueError as error:
                if str(error) != "blank profile client frame" or attempt == 11:
                    raise
                self.repaint()
                time.sleep(.025)

    def open_child(self, label, action):
        parent_pid = self.process.pid
        self.invoke(action, "import.open")
        self.wait(lambda: self.metric(895) > 0, "actual music child PID", 30)
        child = Child(self.ui, self.metric(895), parent_pid, self.exe)
        self.children.append(child)
        self.parent = (self.process, self.hwnd, self.work, self.label, self.size)
        self.process, self.label = child, label
        self.wait(lambda: bool(self.ui.find(child, MAIN_CLASS)), "actual music child window", 30)
        windows = self.ui.find(child, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous music child")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(315) == 1, "music child empty Home", 25)
        self.resize(); self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=label, pid=child.pid, hwnd=int(self.hwnd), parent_pid=parent_pid))
        self.call(label + "_bind", "bind", pid=child.pid, hwnd=int(self.hwnd))

    def close_child(self, step):
        self.close()
        self.process, self.hwnd, self.work, self.label, self.size = self.parent
        self.parent = None
        self.call(step + "_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.observe(step, {852: 0, 855: 0, 895: 0, 894: 1},
                     lambda nodes: nodes.get("import.open", {}).get("enabled", False))

    def lock_error(self, package):
        kernel = C.WinDLL("kernel32", use_last_error=True)
        create_file = kernel.CreateFileW
        create_file.argtypes = [W.LPCWSTR, W.DWORD, W.DWORD, C.c_void_p, W.DWORD, W.DWORD, W.HANDLE]
        create_file.restype = W.HANDLE
        C.set_last_error(0)
        handle = create_file(str(package/"session.lock"), 0xC0000000, 0, None, 3, 0x00200000, None)
        if handle == C.c_void_p(-1).value:
            return C.get_last_error()
        require(handle, "music lease probe handle")
        self.ui.close_handle(handle)
        return 0

    def run(self, work):
        fixture = work/"sources"
        app, local = create(fixture)
        first = preview(self.fixture_command("preview", "--preview-legacy-music", app, local))
        preview(self.fixture_command("export", "--export-legacy-music", app, local,
            first["manifest_sha256"], fixture/"Package"), True)
        self.evidence["fixture_before"] = inventory(fixture)
        shutil.copytree(fixture, self.output/"fixture")
        self.destination = work/"destination"; self.destination.mkdir()
        self.launch_parent(work/"parent", "parent", fixture=fixture)
        shutil.copytree(self.work/"Local", self.output/"parents/before")
        self.observe("home", {315: 1})
        self.selection("open_import", "home.import", "import.stock")
        self.selection("stock", "import.stock", "import.music")
        self.selection("music", "import.music", "import.source",
                       {"import.source": None, "import.music.local": None, "import.destination": None})
        self.selection("source", "import.source", "import.music.local", {"import.source": app})
        self.selection("local", "import.music.local", "import.destination",
                       {"import.source": app, "import.music.local": local})
        self.selection("destination", "import.destination", "import.proceed",
                       {"import.source": app, "import.music.local": local, "import.destination": self.destination})
        self.observe("selected", {892: 1, 852: 0, 893: 0})
        self.invoke("preview_cancel", "import.proceed")
        self.observe("preview_cancel", {852: 0, 893: 1}, lambda nodes: nodes.get("import.proceed", {}).get("name") == "Создать копию")
        self.evidence["destination_before_create"] = inventory(self.destination)
        self.call("keep_create", "keep", id="import.proceed", key="music-create")
        self.invoke("cancel_preview", "import.back")
        self.observe("cancelled", {852: 0, 893: 0})
        reply = self.call("stale_create", "retained", key="music-create", allow_error=True)
        require(reply.get("ok") is False, "cancelled music action remained valid")
        self.evidence["destination_after_cancel"] = inventory(self.destination)
        self.invoke("preview_stale", "import.proceed")
        self.observe("preview_stale", {852: 0, 893: 1}, lambda nodes: nodes.get("import.proceed", {}).get("name") == "Создать копию")
        source_index = app/"UserData/playlist/library.json"
        before = source_index.read_bytes()
        source_index.write_bytes(before + b" ")
        self.invoke("create_stale", "import.proceed")
        self.observe("stale_refused", {852: 0, 893: 0, 855: 1})
        self.evidence["destination_after_stale"] = inventory(self.destination)
        source_index.write_bytes(before)
        self.invoke("preview_create", "import.proceed")
        self.observe("preview_create", {852: 0, 893: 1}, lambda nodes: nodes.get("import.proceed", {}).get("name") == "Создать копию")
        self.invoke("create_legacy", "import.proceed")
        self.observe("legacy_created", {852: 0, 855: 0, 894: 1}, lambda nodes: nodes.get("import.open", {}).get("enabled", False))
        candidates = list(self.destination.iterdir())
        require(len(candidates) == 1, "music GUI published unexpected folders")
        legacy = candidates[0]
        package(legacy, "legacy-library", False)
        self.package_snapshot(legacy, "legacy_initial")
        self.open_child("legacy-child", "open_legacy")
        self.observe("legacy_empty", {315: 1})
        self.evidence["lease"] = dict(child_pid=self.process.pid, while_open_error=self.lock_error(legacy))
        require(self.evidence["lease"]["while_open_error"] == 32, "music child did not retain exclusive lease")
        self.invoke("legacy_library", "home.music")
        self.observe("legacy_library", {190: 1, 191: 1, 195: 0, 198: 0}, lambda nodes: "library.song.1" in nodes)
        self.call("select_song", "select", id="library.song.1")
        self.invoke("favorite", "library.action.favorite")
        self.observe("legacy_favorite", {195: 1, 198: 0}, lambda nodes: "Избранное" in nodes.get("library.song.1", {}).get("help", ""))
        self.close_child("legacy_return")
        self.evidence["lease"]["after_close_error"] = self.lock_error(legacy)
        self.package_snapshot(legacy, "legacy_edited")
        moved = work/"музыкальная-копия-Ω"
        legacy.rename(moved)
        self.evidence["package_relocated"] = True
        self.selection("package_mode", "import.music.package", "import.source",
                       {"import.source": None, "import.destination": self.destination})
        self.selection("package_source", "import.source", "import.proceed",
                       {"import.source": fixture/"Package", "import.destination": self.destination})
        self.observe("package_selected", {892: 1, 893: 0, 894: 0})
        self.invoke("package_preview", "import.proceed")
        self.observe("package_preview", {852: 0, 893: 1}, lambda nodes: nodes.get("import.proceed", {}).get("name") == "Создать копию")
        self.invoke("create_package", "import.proceed")
        self.observe("package_created", {852: 0, 855: 0, 894: 1}, lambda nodes: nodes.get("import.open", {}).get("enabled", False))
        target = list(self.destination.iterdir())
        require(len(target) == 1, "music package GUI target")
        package(target[0], "music-package", False)
        self.package_snapshot(target[0], "package_initial")
        self.open_child("package-child", "open_package")
        self.observe("package_empty", {315: 1})
        self.invoke("package_library", "home.music")
        self.observe("package_library", {190: 1, 191: 1, 195: 0, 198: 0}, lambda nodes: "library.song.1" in nodes)
        self.close_child("package_return")
        shutil.copytree(self.work/"Local", self.output/"parents/after")
        self.close()
        self.evidence["fixture_after"] = inventory(fixture)
        require(self.evidence["fixture_before"] == self.evidence["fixture_after"], "music original sources changed")
        shutil.rmtree(fixture)
        self.evidence["sources_unavailable"] = not fixture.exists()
        self.launch_parent(work/"restart", "restart", saved=moved)
        self.selection("restart_import", "home.import", "import.stock")
        self.selection("restart_stock", "import.stock", "import.music")
        self.selection("restart_music", "import.music", "import.open",
                       {"import.source": None, "import.music.local": None, "import.destination": None})
        self.invoke("inspect_saved", "import.open")
        self.observe("restart_ready", {852: 0, 855: 0, 894: 1}, lambda nodes: nodes.get("import.open", {}).get("enabled", False))
        self.open_child("restart-child", "open_restart")
        self.observe("restart_empty", {315: 1})
        self.invoke("restart_library", "home.music")
        self.observe("restart_library", {190: 1, 191: 1, 195: 1, 198: 0}, lambda nodes: "Избранное" in nodes.get("library.song.1", {}).get("help", ""))
        self.close_child("restart_return")
        self.close()
        self.package_snapshot(moved, "reopened")
        package(moved, "legacy-library", True)


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    temporary = tempfile.TemporaryDirectory(prefix="pianino-music-profile-")
    try:
        proof.run(Path(temporary.name).resolve())
        proof.client.finish()
        proof.evidence["passed"] = True
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            step=proof.waiting_for, expected=proof.expected)
        raise
    finally:
        errors = proof.cleanup()
        try: temporary.cleanup()
        except Exception as error: errors.append(dict(operation="temporary-directory", error=str(error)))
        proof.evidence["cleanup_errors"] = errors
        if errors: proof.evidence["passed"] = False
        proof.evidence["elapsed_seconds"] = round(time.monotonic() - proof.started, 3)
        (proof.output/"check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    path = proof.output/"check.json"
    result = verify(path, proof.exe, proof.worker, args.commit)
    result["negative_controls_refused"] = negative_controls(path, proof.exe, proof.worker, args.commit)
    (proof.output/"independent-readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
