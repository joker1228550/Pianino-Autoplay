#!/usr/bin/env python3
"""Exercise ordinary settings search and native diagnostics through real UIA.

All inputs are synthetic. The real companion creates/cancels/retries queued
jobs; no model, inference, physical input, or network request is involved.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import re
import struct
import subprocess
import time

from accessibility_receipt import require
from accessibility_window import Client
from browser_window import Win32
import recognition_window as native
from diagnostic_export_receipt import (
    BASE, CI, CLASS, FLAGS, IDENTITY, IDS, ROOT, SCHEMA, SIZE, SUBDIR,
    archive_bytes, digest, inventory, row, sources, verify,
)

get_window = native.api("GetWindow", W.HWND, W.HWND, W.UINT)
get_id = native.api("GetDlgCtrlID", C.c_int, W.HWND)
get_style = native.api("GetWindowLongW", C.c_long, W.HWND, C.c_int)


class Panel(native.Window):
    def __init__(self, proof, hwnd):
        self.proof, self.hwnd, self.process = proof, hwnd, proof.host.process
        self.layout_dpi, self.clicks = None, 0

    def geometry(self):
        self.proof.owned()
        client, point = W.RECT(), W.POINT()
        require(native.get_client(self.hwnd, C.byref(client)) and native.client_to_screen(self.hwnd, C.byref(point))
                and native.get_dpi(self.hwnd) == 96 and (client.right, client.bottom) == SIZE,
                "diagnostics actual client/DPI differs")
        boxes = []
        for ident in IDS:
            rect = W.RECT()
            require(native.get_rect(self.control(ident), C.byref(rect)), "diagnostics native child disappeared")
            x, y, r, b = rect.left - point.x, rect.top - point.y, rect.right - point.x, rect.bottom - point.y
            require(0 <= x < r <= SIZE[0] and 0 <= y < b <= SIZE[1], "diagnostics native control outside client")
            for a, c, d, e in boxes:
                require(max(x, a) >= min(r, d) or max(y, c) >= min(b, e), "diagnostics native control overlap")
            boxes.append((x, y, r, b))
        return dict(client=list(SIZE), dpi=96)

    def metric(self, key):
        return self.message(self.hwnd, CI, key)


class Proof:
    def __init__(self, exe, bank, output, commit):
        self.exe, self.bank = (Path(p).resolve(strict=True) for p in (exe, bank))
        self.worker = self.exe.with_name("pianino-profile.exe")
        self.output = Path(output).resolve(strict=True) / SUBDIR
        self.output.mkdir()
        (self.output / "cli").mkdir()
        self.ui, self.host, self.panel, self.client = Win32(), None, None, None
        self.handle, self.started = None, time.monotonic()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "diagnostics exact commit required")
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, cleanup_errors=[],
            **dict.fromkeys(FLAGS, False), exe_sha256=digest(self.exe.read_bytes()),
            worker_sha256=digest(self.worker.read_bytes()), bank_sha256=digest(self.bank.read_bytes()),
            source_files=[], cli_runs=[], observations=[], captures=[], commands=[], archives={})
        names = sources()
        stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=ROOT, timeout=25,
            input="".join(f"{commit}:{name}\n" for name in names).encode())
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor)
            header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "diagnostics uncommitted source: " + name)
            size, cursor = int(header[2]), end + 1
            raw = stream[cursor:cursor + size]
            cursor += size + 1
            require(raw == (ROOT / name).read_bytes(), "diagnostics source changed: " + name)
            self.evidence["source_files"].append(row(name, raw))
        require(cursor == len(stream), "diagnostics source stream bound")
        self.profile, self.queue = self.output / "source-profile", self.output / "source-recognition"
        (self.profile / "Music").mkdir(parents=True)
        (self.profile / "Diagnostics/runtime").mkdir(parents=True)
        (self.profile / "logs").mkdir()
        (self.profile / "logs/PN_PRIVATE_LOG.txt").write_bytes(b"cookie=PN_PRIVATE_TOKEN https://private.invalid/song\n")
        self.wav = self.output / "PN_PRIVATE_SOURCE.wav"
        wav = b"RIFF" + struct.pack("<I", 40) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, 22050, 44100, 2, 16)
        wav += b"data" + struct.pack("<I", 4) + bytes(4)
        self.wav.write_bytes(wav)
        self.evidence["private_paths"] = list(map(str, (self.output, self.profile, self.queue, self.wav)))
        self.evidence["profile_before"] = inventory(self.profile)

    def file_row(self, path):
        return row(path.relative_to(self.output).as_posix(), path.read_bytes())

    def bounded(self):
        require(time.monotonic() - self.started < 180, "diagnostics proof exceeded three-minute bound")

    def cli(self, label, args, success=True):
        self.bounded()
        started = time.monotonic()
        result = subprocess.run([str(self.worker), *map(str, args)], capture_output=True, timeout=20)
        require(len(result.stdout) <= 128 * 1024 and len(result.stderr) <= 256 * 1024, "diagnostics CLI output bound")
        base = self.output / "cli" / f"{len(self.evidence['cli_runs']) + 1:02}-{label}"
        out, error = base.with_suffix(".stdout"), base.with_suffix(".stderr")
        out.write_bytes(result.stdout); error.write_bytes(result.stderr)
        self.evidence["cli_runs"].append(dict(label=label, args=list(map(str, args)), exit_code=result.returncode,
            duration_ms=int((time.monotonic() - started) * 1000), stdout=self.file_row(out), stderr=self.file_row(error)))
        require(result.returncode == (0 if success else 3), "diagnostics CLI " + label + ": " + result.stderr.decode("utf-8", "replace"))
        return result.stdout.decode("utf-8")

    def selected_args(self, recognition):
        return [self.profile, "system,queue,runtime,p09,storage" + (",recognition" if recognition else ""),
                "-", self.queue if recognition else "-"]

    def archive(self, name, recognition, cancelled=0):
        folder = self.output / name
        raw, marker = (folder / "diagnostics.zip").read_bytes(), (folder / "diagnostics.manifest").read_bytes()
        require(sorted(p.name for p in folder.iterdir()) == ["diagnostics.manifest", "diagnostics.zip"], "diagnostics output exact files")
        archive_bytes(raw, marker, recognition, cancelled)
        self.evidence["archives"][name] = dict(archive=self.file_row(folder / "diagnostics.zip"), marker=self.file_row(folder / "diagnostics.manifest"))

    def prepare(self):
        self.cli("init", ["--recognition-init", self.queue])
        self.cli("add", ["--recognition-add", self.queue, IDENTITY, self.wav, digest(self.wav.read_bytes())])
        self.cli("cancel", ["--recognition-cancel", self.queue, IDENTITY, "1"])
        self.cli("retry", ["--recognition-retry", self.queue, IDENTITY, "1"])
        for name, selected in (("plain", False), ("selected", True)):
            args = self.selected_args(selected)
            plan = self.cli(name + "_plan", ["--plan-diagnostics", *args])
            matches = re.findall(r"^plan.sha256=([0-9a-f]{64})$", plan, re.M)
            require(len(matches) == 1, "diagnostics typed plan fingerprint")
            if selected:
                self.cli("stale", ["--export-diagnostics", *args, "0" * 64, self.output / "cli-stale"], False)
                self.cli("nested", ["--export-diagnostics", *args, matches[0], self.queue / "nested"], False)
                require(not (self.output / "cli-stale").exists() and not (self.queue / "nested").exists(), "rejected diagnostic export wrote output")
            result = self.cli(name + "_export", ["--export-diagnostics", *args, matches[0], self.output / ("cli-" + name)])
            receipt = digest((self.output / ("cli-" + name) / "diagnostics.manifest").read_bytes())
            require(result == f"Отчёт SHA-256: {receipt}\nОтчёт сохранён локально; отправки не было.\n", "diagnostics actual published receipt")
            self.cli(name + "_check", ["--check-diagnostics", self.output / ("cli-" + name), receipt])
            self.archive("cli-" + name, selected, int(selected))

    def owned(self):
        self.bounded()
        require(self.host is not None, "diagnostics original Studio absent")
        state = dict(pid=self.host.process.pid, exit_code=self.host.process.poll(),
                     retained_pid=int(self.ui.process_id(self.handle) or 0),
                     owner_hwnd=int(self.host.main),
                     owner_exists=bool(self.ui.is_window(self.host.main)))
        if state["exit_code"] is not None or state["retained_pid"] != state["pid"] or not state["owner_exists"]:
            self.evidence["owner_failure"] = state
            raise ValueError("diagnostics original Studio process lost: " + json.dumps(state, sort_keys=True))

    def wait(self, test, label, seconds=15):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            self.owned()
            if test(): return
            time.sleep(.025)
        detail = self.panel.text(116) if self.panel else ""
        raise ValueError("diagnostics native timeout: " + label + ": " + detail)

    def call(self, label, operation, **args):
        self.owned()
        return self.client.call(label, operation, **args)

    def action(self, label, ident, value=None, toggle=False):
        require(self.panel.enabled(ident), "diagnostics disabled action: " + str(ident))
        return self.call(label, "toggle" if toggle else "set-value" if value is not None else "invoke",
                         id=str(ident), **({"text": str(value)} if value is not None else {}))

    def launch(self):
        self.journal_root = self.output / "owned-runtime"
        self.journal_root.mkdir()
        self.host = native.HostedWindow(self.exe, self.bank, self.output / "running-studio-profile",
                                        open_queue=False, diagnostics_dir=self.journal_root,
                                        uia_host_cache=getattr(self, 'uia_host_cache', False))
        self.handle = self.ui.open_process(0x00101000, False, self.host.process.pid)
        require(self.handle, "diagnostics owned process handle absent")
        image, count = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(self.ui.process_image(self.handle, 0, image, C.byref(count))
                and Path(image.value).resolve(strict=True) == self.exe, "diagnostics launched image differs")
        self.evidence["process"] = dict(pid=self.host.process.pid, hwnd=int(self.host.main), ci=True,
            image_sha256=digest(Path(image.value).read_bytes()))
        self.client = Client(self.output, self.evidence, startup_timeout=45,
                             command_limit=getattr(self, "command_limit", 256))
        self.call("home_bind", "bind", hwnd=int(self.host.main), pid=self.host.process.pid)
        self.call("home_controls", "invoke", id="home.controls")
        self.wait(lambda: self.host.metric(120) == 1, "ordinary settings")
        self.call("search", "invoke", id="controls.find")
        self.call("query", "set-value", id="controls.find", text="диагностика отчёт")
        self.wait(lambda: self.host.metric(135) == 1 and self.host.metric(137) == 8, "unique diagnostics search result")
        self.call("search_snapshot", "snapshot")
        self.call("open", "invoke", id="controls.open-diagnostics")
        def locate():
            windows = self.ui.find(self.host.process, CLASS)
            if len(windows) == 1:
                self.panel = Panel(self, windows[0])
                return all(native.child(windows[0], ident) for ident in IDS)
            return False
        self.wait(locate, "ordinary diagnostics dialog")
        self.call("diagnostics_bind", "bind-native-settings", hwnd=int(self.panel.hwnd), pid=self.host.process.pid)

    def observe(self, step, stage):
        self.wait(lambda: self.panel.metric(1) == stage and self.panel.metric(2) == 0, step)
        geo = self.panel.geometry()
        ids, hwnd = [], get_window(self.panel.hwnd, 5)
        while hwnd:
            require(len(ids) < 32, "diagnostics child inventory bound")
            ids.append(get_id(hwnd)); hwnd = get_window(hwnd, 2)
        require(sorted(ids) == sorted(IDS), "diagnostics actual native child set")
        point = W.POINT()
        require(native.client_to_screen(self.panel.hwnd, C.byref(point)), "diagnostics client origin")
        controls = {}
        for ident in IDS:
            hwnd, pid, rect, klass = self.panel.control(ident), W.DWORD(), W.RECT(), C.create_unicode_buffer(128)
            require(self.ui.pid(hwnd, C.byref(pid)) and self.ui.get_rect(hwnd, C.byref(rect))
                    and self.ui.class_name(hwnd, klass, len(klass)), "diagnostics control observation")
            controls[str(ident)] = dict(hwnd=int(hwnd), pid=pid.value, **{"class": klass.value},
                visible=bool(self.ui.visible(hwnd)), enabled=bool(self.ui.enabled(hwnd)), text=self.panel.text(ident),
                rect=[rect.left - point.x, rect.top - point.y, rect.right - point.x, rect.bottom - point.y])
            if ident == 115: controls[str(ident)]["read_only"] = bool(get_style(hwnd, -16) & 0x800)
        self.call(step + "_snapshot", "snapshot")
        self.evidence["observations"].append(dict(step=step, stage=stage, pid=self.host.process.pid,
            hwnd=int(self.panel.hwnd), **{"class": CLASS}, owner_hwnd=int(get_window(self.panel.hwnd, 4)),
            owner_enabled=bool(self.ui.enabled(self.host.main)), ids=sorted(ids), pending=self.panel.metric(2),
            **geo, controls=controls, command=len(self.evidence["commands"]), frame=self.host.metric(0), audition=self.host.metric(43)))
        if step in ("reviewed_recognition", "exported"):
            path = self.output / (step + ".png")
            self.panel.capture(path)
            self.evidence["captures"].append(dict(step=step, image=self.file_row(path)))

    def native(self):
        self.launch()
        self.wait(lambda: "Ручная запись не идёт" in self.panel.text(203), "journal ready")
        before = self.panel.text(203)
        self.action("invalid_routes", 120, "T43.99")
        self.action("invalid_start", 118)
        self.wait(lambda: self.panel.metric(1) == 6 and "подмаршрут" in self.panel.text(116), "invalid manual route refused")
        self.action("manual_routes", 120, "T18, T43.05")
        self.action("manual_start", 118)
        self.wait(lambda: "Ручная запись идёт" in self.panel.text(203)
                  and "00:00:00" not in self.panel.text(203), "durable manual start and monotonic duration")
        active = self.panel.text(203)
        # Keep the real native journal active for at least one periodic
        # sample. Do not fake elapsed time or inject test resource counters.
        self.wait(lambda: "Ручная запись идёт" in self.panel.text(203)
                  and re.search(r"00:00:(?:0[6-9]|1[0-5])", self.panel.text(203)) is not None,
                  "periodic owned-process resource sample")
        require(not self.panel.enabled(120), "active manual route must be immutable")
        self.action("manual_note", 121, "PN_PRIVATE_MANUAL_COMMENT")
        self.action("manual_mark", 117)
        self.wait(lambda: self.panel.text(121) == "", "local note accepted once")
        self.action("manual_pass", 122)
        self.action("manual_blocked", 123)
        self.action("manual_unverified", 124)
        self.action("manual_stop", 119)
        self.wait(lambda: "Ручная запись не идёт" in self.panel.text(203), "durable manual stop")
        after = self.panel.text(203)
        self.evidence["journal_status"] = dict(before=before, active=active, after=after)
        self.action("profile", 101, self.profile)
        self.action("destination", 109, self.output / "ui-stale")
        self.observe("empty", 0)
        require(not self.panel.enabled(104) and not self.panel.enabled(107) and not self.panel.enabled(112), "diagnostics explicit opt-in defaults")
        self.action("plain_preview", 111)
        self.observe("reviewed_plain", 2)
        require("Очередь распознавания и попытки" not in self.panel.text(115), "unselected recognition included")
        self.action("include_recognition", 103, toggle=True)
        self.action("recognition_source", 104, self.queue)
        self.observe("selection_changed", 0)
        self.action("recognition_preview", 111)
        self.observe("reviewed_recognition", 2)
        self.cli("second_cancel", ["--recognition-cancel", self.queue, IDENTITY, "2"])
        self.cli("second_retry", ["--recognition-retry", self.queue, IDENTITY, "2"])
        self.action("stale_export", 112)
        self.observe("stale_refused", 6)
        self.evidence["stale_created"] = (self.output / "ui-stale").exists()
        require(not self.evidence["stale_created"], "stale native confirmation created output")
        self.action("new_destination", 109, self.output / "ui-export")
        self.action("fresh_preview", 111)
        self.observe("reviewed_fresh", 2)
        self.evidence["queue_before_export"] = inventory(self.queue)
        self.action("export", 112)
        self.observe("exported", 5)
        self.archive("ui-export", True, 2)
        self.evidence["queue_after_export"] = inventory(self.queue)
        marker = self.queue / "jobs" / IDENTITY / "attempts/00000003/queued.manifest"
        before = marker.read_bytes()
        marker.write_bytes(b"corrupt typed metadata\n")
        try:
            self.action("corrupt_preview", 111)
            self.observe("corrupt_refused", 6)
        finally:
            marker.write_bytes(before)
        panel = self.panel.hwnd
        self.evidence["before_close"] = dict(pid=self.host.process.pid, owner=int(self.host.main),
            panel=int(panel), owner_enabled=bool(self.ui.enabled(self.host.main)),
            owner_exists=bool(self.ui.is_window(self.host.main)), panel_exists=bool(self.ui.is_window(panel)))
        self.action("close", 114)
        self.evidence["after_invoke_close"] = dict(exit_code=self.host.process.poll(),
            owner_exists=bool(self.ui.is_window(self.host.main)), panel_exists=bool(self.ui.is_window(panel)))
        self.wait(lambda: not self.ui.is_window(panel), "clean native diagnostics close")
        self.evidence["owner_reenabled"] = bool(self.ui.enabled(self.host.main))
        self.client.finish(); self.client = None
        self.host.close()
        self.evidence["process_exit"] = self.host.process.returncode
        logs = list(self.journal_root.glob("*.pndiag"))
        require(len(logs) == 1, "one exact owned diagnostics journal")
        self.evidence["journal"] = self.file_row(logs[0])
        comments = list(self.journal_root.glob("*.pncomment.txt"))
        require(len(comments) == 1, "one explicit private comment sidecar")
        self.evidence["local_comment"] = self.file_row(comments[0])
        resource = list(self.journal_root.glob("*.pnresource"))
        require(len(resource) == 1, "exact owned process resource sidecar missing")
        self.evidence["resource"] = self.file_row(resource[0])
        # Read the exact completed session with the real companion, not a
        # synthetic reconstruction. Private notes must remain excluded.
        manual = self.output / "manual-readback-profile"
        runtime = manual / "Diagnostics/runtime"
        runtime.mkdir(parents=True)
        (manual / "Music").mkdir()
        for source in (logs[0], comments[0], resource[0]):
            (runtime / source.name).write_bytes(source.read_bytes())
        args = [manual, "system,queue,runtime,p09,storage", "-", "-"]
        plan = self.cli("manual_plan", ["--plan-diagnostics", *args])
        found = re.findall(r"^plan.sha256=([0-9a-f]{64})$", plan, re.M)
        require(len(found) == 1, "manual journal export plan")
        target = self.output / "manual-export"
        self.cli("manual_export", ["--export-diagnostics", *args, found[0], target])
        receipt = digest((target / "diagnostics.manifest").read_bytes())
        self.cli("manual_check", ["--check-diagnostics", target, receipt])
        self.archive("manual-export", False)

    def run(self):
        try:
            self.prepare()
            self.native()
            self.evidence["profile_after"] = inventory(self.profile)
            self.evidence["passed"] = True
            (self.output / "check.json").write_text(json.dumps(self.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            result = verify(self.output, self.exe, self.worker, self.bank, self.evidence["commit"])
        except BaseException as error:
            self.evidence["passed"] = False
            self.evidence["error"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            if self.client: self.client.cleanup()
            if self.host:
                self.evidence["studio_exit_before_cleanup"] = self.host.process.poll()
                self.host.abort()
            if self.handle: self.ui.close_handle(self.handle)
            (self.output / "check.json").write_text(json.dumps(self.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"): parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(Proof(args.exe, args.bank, args.output, args.commit).run(), sort_keys=True))
