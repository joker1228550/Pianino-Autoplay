#!/usr/bin/env python3
"""Small real native route: two saved archives -> independent mutable profile.

Only explicitly owned synthetic processes/windows are controlled. Fixture
creation calls the companion to prepare the old archives; the new package
itself is created only by the production UI and its normal worker route.
"""
import argparse
from collections import Counter
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import time

from accessibility_window import Client
from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_bytes
from browser_window import MAIN_CLASS, Win32
from draft_profile_fixture import create_inputs
from draft_profile_receipt import inspect_package
from draft_profile_snapshots import retain as retain_parent_snapshot
from draft_profile_native_receipt import (FLAGS, FRAMES, METRICS, NAMED_VERSION,
                                          ROOT, SCHEMA, SUBDIR, inventory, resized_geometry,
                                          sources, verify, wide_render_extent)
from draft_transfer_window import Proof as DraftProof
from import_ui_barrier import after_invoke, expected_state, transient_snapshot


class Child:
    """An actual child spawned by the production launcher, held by OS handle."""
    def __init__(self, ui, pid, parent_pid, exe):
        self.ui, self.pid = ui, pid
        class Entry(C.Structure):
            _fields_ = [("size", W.DWORD), ("usage", W.DWORD), ("pid", W.DWORD),
                        ("heap", C.c_size_t), ("module", W.DWORD), ("threads", W.DWORD),
                        ("parent", W.DWORD), ("priority", W.LONG), ("flags", W.DWORD),
                        ("exe", W.WCHAR * 260)]
        snapshot = ui.kernel.CreateToolhelp32Snapshot
        snapshot.argtypes, snapshot.restype = [W.DWORD, W.DWORD], W.HANDLE
        first, following = ui.kernel.Process32FirstW, ui.kernel.Process32NextW
        for fn in (first, following):
            fn.argtypes, fn.restype = [W.HANDLE, C.POINTER(Entry)], W.BOOL
        handle = snapshot(2, 0)
        require(handle not in (None, C.c_void_p(-1).value), "cannot inspect spawned process ownership")
        found = False
        try:
            row = Entry(); row.size = C.sizeof(row)
            ok = first(handle, C.byref(row))
            while ok:
                if row.pid == pid:
                    require(row.parent == parent_pid, "profile window belongs to another parent")
                    found = True
                    break
                ok = following(handle, C.byref(row))
        finally:
            ui.close_handle(handle)
        require(found, "production profile child is absent")
        self.handle = ui.open_process(0x00100000 | 0x1000 | 0x0001, False, pid)
        require(self.handle, "cannot retain owned child process handle")
        name, size = C.create_unicode_buffer(32768), W.DWORD(32768)
        try:
            require(ui.process_image(self.handle, 0, name, C.byref(size))
                    and Path(name.value).resolve() == exe, "profile child executable differs")
        except BaseException:
            ui.close_handle(self.handle)
            self.handle = None
            raise
        self.exit_code = ui.kernel.GetExitCodeProcess
        self.exit_code.argtypes, self.exit_code.restype = [W.HANDLE, C.POINTER(W.DWORD)], W.BOOL

    def poll(self):
        value = W.DWORD()
        require(self.exit_code(self.handle, C.byref(value)), "owned profile child exit query")
        return None if value.value == 259 else value.value

    def wait(self, timeout=10):
        require(self.ui.wait_process(self.handle, int(timeout * 1000)) == 0,
                "owned profile child did not exit")
        return self.poll()

    def kill(self):
        if self.poll() is None:
            self.ui.terminate_process(self.handle, 1)

    def dispose(self):
        if self.handle:
            self.ui.close_handle(self.handle)
            self.handle = None


class Proof(DraftProof):
    def __init__(self, exe, bank, midi, output, commit, *, subdir=SUBDIR, schema=SCHEMA,
                 source_names=None):
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "draft profile exact source commit required")
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.worker = self.exe.with_name("pianino-profile.exe").resolve(strict=True)
        self.output = Path(output).resolve(strict=True) / subdir
        require(not self.output.exists(), "draft profile proof already exists")
        self.output.mkdir()
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.parent = None
        self.children = []
        self.waiting_for, self.expected, self.started = "initialization", {}, time.monotonic()
        self.evidence = dict(schema=schema, commit=commit, passed=False, clean_exits=0,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            worker_sha256=sha256(self.worker.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            source_files=[], commands=[], observations=[], captures=[], processes=[],
            process_exits=[], files=[], keyboard=[], packages=[], fixture_commands=[],
            **{key: False for key in FLAGS})
        raw = (self.output.parent.parent / "inputs.json").read_bytes()
        inputs = parse_json(raw)
        require(inputs.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
                and all(inputs.get(key) == self.evidence[key] for key in
                        ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256")),
                "draft profile pinned inputs differ")
        self.evidence["inputs_sha256"] = sha256(raw).hexdigest()
        names = sources() if source_names is None else source_names
        request = "".join(f"{commit}:{name}\n" for name in names).encode()
        stream = subprocess.check_output(["git", "cat-file", "--batch"], input=request, cwd=ROOT)
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor)
            header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "uncommitted profile source: " + name)
            size = int(header[2]); cursor = end + 1
            raw = stream[cursor:cursor + size]; cursor += size + 1
            require(raw == (ROOT / name).read_bytes(), "uncommitted profile source: " + name)
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(raw).hexdigest()))
        require(cursor == len(stream), "profile source stream bound")

    def launch_parent(self, work, label, fixture=None, saved=None):
        self.work, self.label = work, label
        work.mkdir(parents=True, exist_ok=True)
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "Local"), APPDATA=str(work / "Roaming"),
                   PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_RECOVERY_DIR=str(work / "Versions"),
                   PIANINO_OFFLINE_METADATA="1", PIANINO_IMPORT_BANK=str(self.bank))
        if fixture:
            env.update(PIANINO_BATCH_BASE=str(fixture["base"]), PIANINO_BATCH_DESTINATION=str(self.destination))
            for index, row in enumerate(fixture["archives"], 1):
                env[f"PIANINO_BATCH_ARCHIVE_{index}"] = str(row["path"])
        if saved:
            env["PIANINO_BATCH_SAVED"] = str(saved)
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank)],
            cwd=self.exe.parent, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "profile parent window", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous profile parent")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(315) == 1, "empty profile parent", 20)
        self.resize(); self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=label, pid=self.process.pid, hwnd=int(self.hwnd)))
        if self.client is None:
            self.client = Client(self.output, self.evidence)
        self.call(label + "_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def observe(self, step, expected=None, check=None):
        if expected:
            self.wait(lambda: all(self.metric(key) == value for key, value in expected.items()),
                      step, 25, expected)
        self.owned()
        for attempt in range(20):
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot", allow_error=True)
            if response.get("ok") is not True:
                require(attempt < 19 and transient_snapshot(response),
                        "unexpected profile snapshot error: " + step)
                self.owned()
                time.sleep(.025)
                continue
            nodes = tree(response["result"], self.process.pid)
            if check is None or check(nodes):
                break
            time.sleep(.025)
        else:
            raise ValueError("profile UI snapshot did not settle: " + step)
        values = {str(key): self.metric(key) for key in METRICS}
        require(values["0"] == values["43"] == 0, "profile route unexpectedly started music")
        self.evidence["observations"].append(dict(step=step, process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]), values=values))
        return nodes

    def frame(self, name):
        self.owned()
        width, height = self.size
        client = W.RECT()
        require(self.ui.get_client(self.hwnd, C.byref(client))
                and (client.right, client.bottom) == (width, height), "profile capture client size changed")
        header = C.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1,
                                                     32, 0, width * height * 4, 0, 0, 0, 0))
        dc, bits, bitmap, old = self.ui.create_dc(None), C.c_void_p(), None, None
        try:
            require(dc, "profile owned frame DC allocation")
            bitmap = self.ui.create_dib(dc, C.addressof(header), 0, C.byref(bits), None, 0)
            require(bitmap and bits.value, "profile owned frame bitmap allocation")
            old = self.ui.select_object(dc, bitmap)
            require(old not in (None, C.c_void_p(-1).value), "profile owned bitmap selection")
            for attempt in range(12):
                require(self.ui.print_window(self.hwnd, dc, 3), "profile owned client capture")
                raw = C.string_at(bits.value, width * height * 4)
                rgb = bytearray(width * height * 3)
                rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
                if name == FRAMES[2]:
                    try:
                        wide_render_extent(rgb, (width, height))
                    except ValueError:
                        if attempt == 11:
                            raise
                        self.repaint()
                        time.sleep(.025)
                        continue
                break
        finally:
            if old not in (None, C.c_void_p(-1).value):
                self.ui.select_object(dc, old)
            if bitmap:
                self.ui.delete_object(bitmap)
            if dc:
                self.ui.delete_dc(dc)
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(len(colors) >= 8 and sum(n for color, n in colors.items() if max(color) > 150) >= 100,
                "blank profile client frame")
        data = png_bytes(width, height, rgb)
        require(not (self.output / name).exists(), "duplicate profile frame")
        (self.output / name).write_bytes(data)
        self.evidence["captures"].append(dict(file=name, width=width, height=height, dpi=96,
            sha256=sha256(data).hexdigest(), colors=len(colors), capture="PrintWindow owned client",
            step=self.evidence["observations"][-1]["step"], pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"])))

    def repaint(self):
        self.owned()
        redraw = self.ui.user.RedrawWindow
        redraw.argtypes, redraw.restype = [W.HWND, C.c_void_p, W.HANDLE, W.UINT], W.BOOL
        # Invalidate only this owned window, then dispatch its real paint with
        # the existing bounded SendMessageTimeout wrapper.
        require(redraw(self.hwnd, None, None, 0x81), "profile owned repaint invalidation")
        self.ui.message(self.hwnd, 0x0F)

    def resize_settled(self, step, width=880, height=520):
        self.owned()
        self.resize(width, height)
        for attempt in range(20):
            self.repaint()
            response = self.call(step + "_snapshot_" + str(attempt), "snapshot")
            nodes = tree(response["result"], self.process.pid)
            try:
                resized_geometry(nodes, (width, height))
            except ValueError:
                if attempt == 19:
                    raise
                time.sleep(.025)
                continue
            self.evidence.setdefault("resize_observations", []).append(dict(step=step,
                pid=self.process.pid, hwnd=int(self.hwnd), width=width, height=height,
                command=len(self.evidence["commands"])))
            return

    def package_snapshot(self, package, stage):
        target = self.output / "packages" / stage
        require(not target.exists(), "duplicate package snapshot")
        shutil.copytree(package, target)
        self.evidence["packages"].append(dict(stage=stage, files=inventory(target)))

    def parent_snapshot(self, stage):
        target = self.output / "parents" / stage
        require(not target.exists(), "duplicate parent profile snapshot")
        observed = inventory(self.work)
        shutil.copytree(self.work, target)
        require(inventory(target) == observed, "running parent changed during snapshot")
        self.evidence["parent_" + stage] = observed
        self.evidence["parent_snapshot_" + stage] = retain_parent_snapshot(
            target, self.output / ("parent-" + stage + ".snapshot.zip"))

    def fixture_snapshot(self, fixture):
        target = self.output / "fixture"
        shutil.copytree(fixture["root"], target)
        require(inventory(target) == fixture["protected"], "retained profile fixture bytes differ")
        self.evidence["fixture"] = dict(directory="fixture", files=inventory(target),
            base=fixture["base"].relative_to(fixture["root"]).as_posix(),
            plan_sha256=fixture["plan_sha256"], base_revision=fixture["base_revision"],
            archives=[dict(label=row["label"], path=row["path"].relative_to(fixture["root"]).as_posix(),
                           sha256=row["sha256"], origin=row["origin"], members=row["members"])
                      for row in fixture["archives"]])

    def open_child(self, label, action):
        parent_pid = self.process.pid
        self.invoke(action, "import.batch.open")
        self.wait(lambda: self.metric(890) > 0, "production profile child PID", 30)
        pid = self.metric(890)
        child = Child(self.ui, pid, parent_pid, self.exe)
        self.children.append(child)
        self.parent = (self.process, self.hwnd, self.work, self.label, self.size)
        self.process, self.label = child, label
        self.wait(lambda: bool(self.ui.find(child, MAIN_CLASS)), "production profile child window", 30)
        windows = self.ui.find(child, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous production profile child window")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(315) == 1, "profile child empty start", 25)
        self.resize(); self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=label, pid=pid, hwnd=int(self.hwnd), parent_pid=parent_pid))
        self.call(label + "_bind", "bind", pid=pid, hwnd=int(self.hwnd))

    def close_child(self):
        child_pid = self.process.pid
        self.close()
        self.process, self.hwnd, self.work, self.label, self.size = self.parent
        self.parent = None
        self.call(self.label + "_return_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.wait(lambda: self.metric(890) == self.metric(886) == 0,
                  "profile child lease and parent job drain", 15, {890: 0, 886: 0, 887: 0})
        require(self.metric(887) == 0, "profile parent reported a failed child outcome")
        self.owned()
        for attempt in range(20):
            response = self.call(self.label + "_drained_snapshot_" + str(attempt), "snapshot")
            nodes = tree(response["result"], self.process.pid)
            if nodes.get("import.batch.open", {}).get("enabled", False):
                break
            time.sleep(.025)
        else:
            raise ValueError("profile parent did not expose its completed child outcome")
        values = {str(key): self.metric(key) for key in (886, 887, 890)}
        require(all(value == 0 for value in values.values()), "profile parent job did not stay drained")
        self.evidence.setdefault("drain_observations", []).append(dict(process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd), child_pid=child_pid,
            command=len(self.evidence["commands"]), values=values))

    def add_archive(self, label):
        after_invoke(self, label + "_choose", "import.batch.choose_archive",
                     "opens-field", "import.batch.source")
        self.wait(lambda: self.metric(881) == 1, "archive selection pane")
        after_invoke(self, label + "_source", "import.batch.source", "folder", label)
        self.invoke(label + "_inspect", "import.batch.inspect")
        self.observe(label + "_inspected", {886: 0, 887: 0},
            lambda nodes: nodes.get("import.batch.primary.editor", {}).get("enabled", False))
        if label == "first":
            self.frame(FRAMES[0])
        self.call(label + "_select", "toggle", id="import.batch.primary.editor")
        self.wait(lambda: self.metric(888) == 1, "explicit selected archive project")
        self.invoke(label + "_add", "import.batch.add")
        count = 1 if label == "first" else 2
        self.observe(label + "_added", {881: 0, 882: count, 883: count, 887: 0})

    def run(self, work):
        fixture_root = work / "sources"
        fixture = create_inputs(self.worker, fixture_root, self.evidence["fixture_commands"].append)
        self.fixture_snapshot(fixture)
        self.destination = work / "output"
        self.destination.mkdir()
        self.launch_parent(work / "parent", "parent", fixture=fixture)
        self.observe("empty", {315: 1})
        self.parent_snapshot("before")
        self.invoke("open_import", "home.import")
        self.call("batch_mode", "toggle", id="import.batch_mode")
        after_invoke(self, "pick_base", "import.batch.base", "folder", fixture["base"].name)
        self.call("destination_focus", "focus", id="import.batch.destination")
        before = self.metric(857)
        self.owned_key("destination_keyboard_enter", 13)
        self.wait(lambda: self.metric(857) > before and self.metric(852) == 0,
                  "profile keyboard destination revision", 25)
        self.observe("basket_paths", {880: 1, 882: 0},
                     lambda nodes: expected_state(nodes, "import.batch.base", "folder", fixture["base"].name)
                     and expected_state(nodes, "import.batch.destination", "folder", self.destination.name))
        self.add_archive("first")
        self.add_archive("second")
        self.invoke("plan", "import.batch.proceed")
        self.observe("planned", {884: 1, 885: 0, 886: 0, 887: 0})
        require(not list(self.destination.iterdir()), "UI plan created a profile")
        self.frame(FRAMES[1])
        self.resize_settled("planned_wide", 1024, 640)
        self.frame(FRAMES[2])
        self.resize_settled("planned_return")
        self.call("keep_create", "keep", id="import.batch.proceed", key="create-profile")
        self.owned_key("cancel_plan_escape", 27)
        self.observe("cancelled", {884: 0, 885: 0, 882: 2})
        response = self.call("stale_create", "retained", allow_error=True, key="create-profile")
        require(response.get("ok") is False, "stale create remained executable")
        require(not list(self.destination.iterdir()), "Cancel wrote a profile")
        self.evidence["cancel_wrote_nothing"] = True
        self.invoke("replan", "import.batch.proceed")
        self.observe("replanned", {884: 1, 885: 0, 886: 0, 887: 0})
        self.invoke("create", "import.batch.proceed")
        self.observe("created", {885: 1, 886: 0, 887: 0},
                     lambda nodes: nodes.get("import.batch.open", {}).get("enabled", False))
        output = list(self.destination.iterdir())
        require(len(output) == 1 and output[0].is_dir(), "unexpected native package publication")
        package = output[0]
        inspect_package(package, fixture, initial=True)
        self.package_snapshot(package, "initial")
        self.frame(FRAMES[3])
        self.open_child("child", "open_child")
        self.observe("child_empty", {315: 1})
        # The production child holds its own exclusive lease until exit.
        session_hash = sha256((package / "draft-profile.manifest").read_bytes()).hexdigest()
        run = subprocess.run([str(self.worker), "--resume-draft-profile", str(package), session_hash],
                             capture_output=True, timeout=20)
        require(run.returncode == 3, "second profile lease unexpectedly succeeded")
        self.retain_bytes(run.stdout, "duplicate-open.stdout.txt")
        self.evidence["duplicate_stdout"] = self.evidence["files"][-1]
        self.retain_bytes(run.stderr, "duplicate-open.stderr.txt")
        self.evidence["duplicate_stderr"] = self.evidence["files"][-1]
        self.evidence["duplicate_open"] = dict(exit=run.returncode, parent_pid=self.parent[0].pid,
                                              child_pid=self.process.pid, session_sha256=session_hash)
        self.evidence["duplicate_open_refused"] = True
        self.invoke("child_versions", "home.versions")
        nodes = self.observe("child_versions", {180: 1},
            lambda nodes: len([key for key in nodes if key.startswith("versions.item.")]) == 2)
        self.frame(FRAMES[4])
        chosen = next(key for key, node in nodes.items()
                      if key.startswith("versions.item.") and "1" * 32 in node["name"])
        self.call("choose_version", "select", id=chosen)
        self.evidence["restored_version"] = chosen
        self.invoke("restore_version", "versions.action.restore")
        restored = package / "Working/PianinoStudio/NeonPreview/Recovered.pianino"
        self.observe("child_restored", {180: 0, 690: 0}, lambda nodes: "source.text.save" in nodes)
        self.wait(lambda: restored.is_file(), "explicit recovered project publication")
        require(restored.read_bytes() == fixture["project_bytes"], "native restored different archive payload")
        self.retain(restored, "restored.pianino")
        self.evidence["restored_file"] = self.evidence["files"][-1]
        self.frame(FRAMES[5])
        self.invoke("save_restored", "source.text.save")
        # A backed legacy editor remains on the source screen after one Esc.
        # Its existing Versions action preserves the live editor and avoids
        # inferring that an unrelated Studio control is already visible.
        self.observe("child_saved", {690: 0}, lambda nodes:
                     nodes.get("source.text.versions", {}).get("enabled", False))
        self.retain(restored, "saved.pianino")
        self.evidence["saved_file"] = self.evidence["files"][-1]
        self.invoke("name_versions", "source.text.versions")
        self.observe("name_versions_ready", {180: 1, 183: 0},
                     lambda nodes: nodes.get("versions.action.name", {}).get("enabled") is True
                     and 10000 in nodes["versions.action.name"].get("patterns", []))
        self.invoke("new_name", "versions.action.name")
        self.observe("name_edit_ready", {180: 1, 183: 1},
                     lambda nodes: nodes.get("versions.name", {}).get("enabled") is True
                     and 10002 in nodes["versions.name"].get("patterns", []))
        self.call("type_name", "set-value", id="versions.name", text=NAMED_VERSION)
        self.invoke("save_name", "versions.action.save")
        self.observe("child_named", {180: 1}, lambda nodes:
            any(node["name"] == NAMED_VERSION for key, node in nodes.items() if key.startswith("versions.item.")))
        self.close_child()
        self.package_snapshot(package, "edited")
        self.parent_snapshot("after")
        require(self.evidence["parent_before"] == self.evidence["parent_after"], "parent profile changed")
        self.close()
        # Remove only this proof's sources; successful reopen must be detached.
        self.evidence["fixture_after"] = inventory(fixture_root)
        require(self.evidence["fixture_after"] == fixture["protected"], "native profile route edited its sources")
        shutil.rmtree(fixture_root)
        self.evidence["sources_unavailable"] = not fixture_root.exists()
        relocated = work / "relocated-profile-Ω"
        package.rename(relocated)
        self.evidence["package_relocated"] = True
        self.launch_parent(work / "restart", "restart", saved=relocated)
        self.invoke("restart_import", "home.import")
        self.call("restart_batch_mode", "toggle", id="import.batch_mode")
        self.invoke("inspect_saved_profile", "import.batch.saved")
        self.observe("restart_ready", {885: 1, 886: 0, 887: 0})
        self.open_child("restart-child", "open_restarted_child")
        self.observe("restart_child_empty", {315: 1})
        self.invoke("restart_versions", "home.versions")
        self.observe("restart_versions", {180: 1}, lambda nodes:
            any(node["name"] == NAMED_VERSION for key, node in nodes.items() if key.startswith("versions.item.")))
        self.frame(FRAMES[6])
        self.close_child()
        self.close()
        self.package_snapshot(relocated, "reopened")
        inspect_package(relocated, initial=False)

    def cleanup(self):
        errors, seen = [], set()
        # Dispose child leases before deleting their package directories. A
        # parent may be waiting for a child, so stop tracked children first.
        for proc in [*self.children, self.process, self.parent[0] if self.parent else None]:
            if proc is None or id(proc) in seen:
                continue
            seen.add(id(proc))
            try:
                if proc.poll() is None:
                    proc.kill(); proc.wait(timeout=10)
            except Exception as error:
                errors.append(dict(operation="process", pid=proc.pid, error=str(error)))
        if self.client is not None:
            try:
                self.client.cleanup()
            except Exception as error:
                errors.append(dict(operation="client", error=str(error)))
        for child in self.children:
            try:
                child.dispose()
            except Exception as error:
                errors.append(dict(operation="handle", pid=child.pid, error=str(error)))
        return errors


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    temporary = tempfile.TemporaryDirectory(prefix="pianino-draft-profile-")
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
        try:
            temporary.cleanup()
        except Exception as error:
            errors.append(dict(operation="temporary-directory", error=str(error)))
        proof.evidence["cleanup_errors"] = errors
        if errors:
            proof.evidence["passed"] = False
        proof.evidence["elapsed_seconds"] = round(time.monotonic() - proof.started, 3)
        (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n",
                                                 encoding="utf-8")
    result = verify(proof.output / "check.json", proof.exe, proof.worker, args.commit)
    (proof.output / "independent-readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n",
                                                           encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
