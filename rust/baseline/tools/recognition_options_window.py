#!/usr/bin/env python3
"""Exercise options and ready-result actions through the production Win32 UI.

Called after the existing real P06 recognition gate. Its ready task is copied
byte for byte; one new synthetic Basic Pitch task is manually started and
cancelled. No synthetic Ready receipt, model substitution or UI state injection.
"""
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import shutil
import stat
import struct
import subprocess
import time
import wave
import zipfile

from accessibility_receipt import require
from accessibility_window import Client
from browser_window import Win32
from draft_profile_window import Child
from profile_plan import snapshot
import recognition_window as native
from recognition_options_receipt import BASIC_CUSTOM, BASIC_DEFAULT, parse_options
from recognition_options_native_receipt import (
    BUTTONS, CAPTURES, CLASS, FALSE_FLAGS, FRAMES, MAIN_CLASS, MODEL, OPTION_IDS,
    OPTIONS_CLASS, PANEL_IDS, RESULT, SCHEMA, STEPS, SUBDIR, digest, inventory,
    negative_controls, options_contract, row, sources, verify, whole,
)

get_window = native.api("GetWindow", W.HWND, W.HWND, W.UINT)
control_id = native.api("GetDlgCtrlID", C.c_int, W.HWND)
draw_text = native.api("DrawTextW", C.c_int, W.HDC, W.LPCWSTR, C.c_int,
                       C.POINTER(W.RECT), W.UINT)


def tree_bytes(root):
    result = {}
    for path in sorted(root.rglob("*")):
        require(not path.is_symlink(), "recognition proof may not follow a link")
        if path.is_file():
            result[path.relative_to(root).as_posix()] = path.read_bytes()
    return result


def retain(root, output):
    values = tree_bytes(root)
    with zipfile.ZipFile(output, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
        for name, raw in sorted(values.items()):
            item = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            item.create_system = 3
            item.external_attr = (stat.S_IFREG | 0o600) << 16
            item.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(item, raw)
    return inventory(values)


def children(hwnd):
    result, current = [], get_window(hwnd, 5)
    while current:
        require(len(result) < 64, "recognition native child count")
        result.append(control_id(current))
        current = get_window(current, 2)
    return sorted(result)


class OptionsWindow(native.Window):
    def __init__(self, host, hwnd):
        self.process, self.hwnd = host.process, hwnd
        self.layout_dpi, self.clicks = None, 0

    def geometry(self):
        client, point = W.RECT(), W.POINT()
        require(native.get_client(self.hwnd, C.byref(client))
                and native.client_to_screen(self.hwnd, C.byref(point)), "options native geometry")
        candidates = [dpi for dpi in range(48, 193)
                      if (client.right, client.bottom) == (700 * dpi // 96, 492 * dpi // 96)]
        require(len(candidates) == 1 and children(self.hwnd) == list(OPTION_IDS), "options actual children or scale")
        dpi, rectangles, fitted = candidates[0], [], 0
        for ident in OPTION_IDS:
            hwnd, rect = self.control(ident), W.RECT()
            require(native.get_rect(hwnd, C.byref(rect)), "options control rectangle")
            box = (rect.left - point.x, rect.top - point.y, rect.right - point.x, rect.bottom - point.y)
            require(0 <= box[0] < box[2] <= client.right and 0 <= box[1] < box[3] <= client.bottom,
                    "options control outside its actual client")
            for prior in rectangles:
                require(max(box[0], prior[0]) >= min(box[2], prior[2])
                        or max(box[1], prior[1]) >= min(box[3], prior[3]), "options control overlap")
            rectangles.append(box)
            font, data = self.message(hwnd, 0x31), C.create_string_buffer(92)
            require(font and native.get_object(font, 92, data) == 92
                    and struct.unpack_from("<i", data.raw)[0] == -(14 * dpi // 96),
                    "options actual font differs from its scale")
            if ident not in range(1001, 1007):
                local = native.create_font(data)
                require(local, "options native font recreation")
                dc, old = native.create_dc(None), None
                try:
                    require(dc, "options text measurement DC")
                    old = native.select_object(dc, local)
                    padding = 24 if ident in (1010, 1011, 1012) else 12 if ident in (1020, 1021, 1022) else 0
                    measured = W.RECT(0, 0, box[2] - box[0] - padding, 0)
                    text = self.text(ident)
                    require(old and text and draw_text(dc, text, len(text), C.byref(measured), 0xC10),
                            "options actual label measurement")
                    require(measured.right <= box[2] - box[0] - padding
                            and measured.bottom <= box[3] - box[1],
                            f"options label clipped {ident}: {text}")
                    fitted += 1
                finally:
                    if old:
                        native.select_object(dc, old)
                    if dc:
                        native.delete_dc(dc)
                    native.delete_object(local)
        return dict(layout_dpi=dpi, client=[client.right, client.bottom], controls=len(rectangles),
                    fonts_checked=len(rectangles), labels_fitted=fitted, overlaps=0)

    def read(self):
        geo, point = self.geometry(), W.POINT()
        require(native.client_to_screen(self.hwnd, C.byref(point)), "options actual origin")
        values = {}
        for ident in OPTION_IDS:
            hwnd, pid, rect = self.control(ident), W.DWORD(), W.RECT()
            require(native.window_pid(hwnd, C.byref(pid)) and native.get_rect(hwnd, C.byref(rect)),
                    "options child identity")
            values[str(ident)] = dict(hwnd=int(hwnd), pid=pid.value, visible=bool(native.is_visible(hwnd)),
                enabled=bool(native.is_enabled(hwnd)), text=self.text(ident),
                rect=[rect.left - point.x, rect.top - point.y, rect.right - point.x, rect.bottom - point.y])
            if ident in (1010, 1011, 1012):
                values[str(ident)]["checked"] = self.message(hwnd, 0xf0)
        klass = C.create_unicode_buffer(128)
        native.class_name(self.hwnd, klass, len(klass))
        return dict(hwnd=int(self.hwnd), pid=self.process.pid, owner_hwnd=int(get_window(self.hwnd, 4) or 0),
                    **{"class": klass.value}, visible=bool(native.is_visible(self.hwnd)),
                    child_ids=children(self.hwnd), geometry=geo, client_origin=[point.x, point.y], controls=values)

    def custom(self):
        for ident, value in ((1001, "0.65"), (1002, "0.25"), (1003, "125.5"),
                             (1004, "48"), (1005, "84"), (1006, "3")):
            self.set(ident, value)
        for ident in (1010, 1011, 1012):
            if self.message(self.control(ident), 0xf0) == 1:
                self.click(ident)


class Proof:
    def __init__(self, exe, worker, bank, model, source_queue, ready_id, output):
        self.exe, self.worker_exe, self.bank, self.model = (
            Path(path).resolve(strict=True) for path in (exe, worker, bank, model))
        self.output = Path(output).resolve(strict=True) / SUBDIR
        self.output.mkdir()
        self.work = self.output / "work"
        self.work.mkdir()
        self.queue, self.source = self.work / "queue", self.work / "synthetic.wav"
        self.queue.mkdir()
        source_queue = Path(source_queue).resolve(strict=True)
        for name in ("recognition-queue.manifest", "queue.lock"):
            shutil.copyfile(source_queue / name, self.queue / name)
        shutil.copytree(source_queue / "jobs" / ready_id, self.queue / "jobs" / ready_id,
                        ignore=shutil.ignore_patterns("basic-pitch-checkpoints", "dettato-checkpoints"))
        with wave.open(str(self.source), "wb") as audio:
            audio.setnchannels(1); audio.setsampwidth(2); audio.setframerate(22050)
            audio.writeframes(b"\0" * (FRAMES * 2))
        self.source_hash = digest(self.source.read_bytes())
        self.ready_id = ready_id
        self.work_id, self.custom_plan, self.custom_job = whole(self.source.read_bytes(), BASIC_CUSTOM)
        _, self.default_plan, _ = whole(self.source.read_bytes(), BASIC_DEFAULT)
        self.ui, self.host, self.parent_handle, self.child, self.client = Win32(), None, None, None, None
        self.started, self.waiting_for = time.monotonic(), "launch"
        commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=Path(__file__).resolve().parents[3], text=True).strip()
        self.evidence = dict(schema=SCHEMA, passed=False, ci=True, commit=commit,
            exe_sha256=digest(self.exe.read_bytes()), worker_sha256=digest(self.worker_exe.read_bytes()),
            bank_sha256=digest(self.bank.read_bytes()), model_sha256=digest(self.model.read_bytes()),
            source_files=[], ready_id=ready_id, work_id=self.work_id, commands=[], options={}, observations=[],
            captures=[], additional_inference=1,
            additional_inference_scope="one-cancelled-synthetic-basic-pitch-job",
            clean_exits=0, **dict.fromkeys(FALSE_FLAGS, False))
        require(self.evidence["model_sha256"] == MODEL, "native options model is not the existing pinned P06 input")
        root = Path(__file__).resolve().parents[3]
        names = sources()
        stream = subprocess.check_output(["git", "cat-file", "--batch"],
            input="".join(f"{commit}:{name}\n" for name in names).encode(), cwd=root)
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor)
            header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "uncommitted recognition proof source: " + name)
            size, cursor = int(header[2]), end + 1
            raw = stream[cursor:cursor + size]
            cursor += size + 1
            require(raw == (root / name).read_bytes(), "recognition proof source differs from its commit")
            self.evidence["source_files"].append(row(name, raw))
        require(cursor == len(stream), "recognition proof source stream bound")

    def own(self):
        require(time.monotonic() - self.started < 300, "recognition options native proof time bound")
        require(self.host and self.host.process.poll() is None
                and self.ui.process_id(self.parent_handle) == self.host.process.pid,
                "recognition parent process ownership changed")
        pid, klass = W.DWORD(), C.create_unicode_buffer(128)
        require(native.window_pid(self.host.main, C.byref(pid)) and pid.value == self.host.process.pid
                and native.class_name(self.host.main, klass, len(klass)) and klass.value == MAIN_CLASS,
                "recognition parent HWND ownership changed")

    def wait(self, predicate, reason, seconds=15):
        self.waiting_for = reason
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            self.own()
            if predicate():
                return
            time.sleep(.03)
        raise ValueError("recognition options timeout: " + reason + "; " + self.host.text(native.STATUS))

    def command(self, *args):
        result = subprocess.run([str(self.worker_exe), *map(str, args)], capture_output=True, timeout=30)
        require(result.returncode == 0 and result.stderr == b"", "recognition independent companion readback failed")
        return result.stdout.replace(b"\r\n", b"\n")

    def launch(self):
        self.host = native.HostedWindow(self.exe, self.bank, self.work / "profile")
        self.parent_handle = self.ui.open_process(0x00101000, False, self.host.process.pid)
        require(self.parent_handle, "recognition cannot retain parent process handle")
        self.own()
        image, size = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(self.ui.process_image(self.parent_handle, 0, image, C.byref(size))
                and Path(image.value).resolve(strict=True) == self.exe, "recognition actual parent image differs")
        self.evidence["process"] = dict(pid=self.host.process.pid, hwnd=int(self.host.main),
            **{"class": MAIN_CLASS}, handle_pid=int(self.ui.process_id(self.parent_handle)),
            image_path=image.value, image_sha256=digest(Path(image.value).read_bytes()))
        self.evidence["panel_hwnd"] = int(self.host.hwnd)
        self.host.set(native.ROOT, self.queue)
        self.host.set(native.MODEL, self.model)
        self.host.set(native.WAV, self.source)
        self.host.click(native.CONNECT)
        self.host.expect_row(self.ready_id, 3, "Готово · нужна проверка")
        self.verify_ready()

    def select(self, ident, attempt):
        self.wait(lambda: self.host.enabled(native.REFRESH), "queue command completed")
        control = self.host.control(native.LIST)
        count = self.host.message(control, 0x018b)
        prefix = f"{ident}  |  №{attempt}  |  "
        matches = [index for index in range(count) if self.host.row(index).startswith(prefix)]
        require(len(matches) == 1, "recognition task selection is ambiguous")
        self.host.message(control, 0x0186, matches[0])
        self.host.message(self.host.hwnd, 0x0111, native.LIST | (1 << 16), int(control))

    def verify_ready(self):
        self.select(self.ready_id, 3)
        self.host.click(native.VERIFY)
        self.wait(lambda: self.host.enabled(native.EXPORT) and self.host.enabled(native.LISTEN)
                  and RESULT in self.host.text(native.STATUS), "ready result verified with its immutable options")

    def options(self):
        self.host.click(native.OPTIONS)
        self.wait(lambda: len(self.ui.find(self.host.process, OPTIONS_CLASS)) == 1, "options native window")
        hwnd, = self.ui.find(self.host.process, OPTIONS_CLASS)
        return OptionsWindow(self.host, hwnd)

    def closed_options(self, editor):
        self.wait(lambda: not native.is_visible(editor.hwnd), "options editor closed")

    def plan(self, expected):
        self.host.click(native.PLAN)
        approval = expected.split(b"plan.sha256=", 1)[1].strip().decode("ascii")
        self.wait(lambda: self.host.enabled(native.ADD) and approval in self.host.text(native.STATUS),
                  "visible plan captures exact options", 30)

    def edit_options(self):
        before = snapshot(self.queue)
        editor = self.options()
        self.evidence["options"]["default"] = editor.read()
        options_contract(self.evidence["options"]["default"], parse_options(BASIC_DEFAULT))
        self.evidence["captures"].append(editor.capture(self.output / CAPTURES[0]))
        self.client = Client(self.output, self.evidence, startup_timeout=45)
        self.client.call("options_bind", "bind-native-settings", hwnd=int(editor.hwnd), pid=self.host.process.pid)
        self.client.call("options_snapshot", "snapshot")
        self.client.finish(); self.client = None
        invalid = []
        for edits in (((1001, "NaN"),), ((1003, "19.5"),), ((1004, "108"), (1005, "21"))):
            editor.click(1022)
            prior = editor.text(1100)
            for ident, value in edits:
                editor.set(ident, value)
            editor.click(1020)
            editor.wait(lambda: editor.text(1100) != prior, "invalid options are visibly refused")
            invalid.append(editor.read())
            require(snapshot(self.queue) == before, "invalid options changed existing queue data")
        self.evidence["options"]["invalid"] = invalid
        editor.click(1021); self.closed_options(editor)
        editor = self.options()
        options_contract(editor.read(), parse_options(BASIC_DEFAULT))
        self.evidence["options"]["cancel_preserved"] = snapshot(self.queue) == before
        editor.custom()
        self.evidence["options"]["custom"] = editor.read()
        options_contract(self.evidence["options"]["custom"], parse_options(BASIC_CUSTOM))
        self.evidence["captures"].append(editor.capture(self.output / CAPTURES[1]))
        editor.click(1020); self.closed_options(editor)
        for wire, expected, name in ((BASIC_CUSTOM, self.custom_plan, "custom-plan.txt"),
                                     (BASIC_DEFAULT, self.default_plan, "default-plan.txt")):
            actual = self.command("--recognition-options-plan", self.queue, self.source, "0", "end", wire)
            require(actual == expected, "native CLI plan differs from independent exact options")
            (self.output / name).write_bytes(actual)
        self.plan(self.custom_plan)
        editor = self.options()
        editor.click(1022)
        options_contract(editor.read(), parse_options(BASIC_DEFAULT))
        editor.click(1020); self.closed_options(editor)
        self.wait(lambda: not self.host.enabled(native.ADD), "applying defaults revokes the previous custom approval")
        require(snapshot(self.queue) == before, "previewing or resetting options wrote a job")
        self.evidence["options"]["defaults_revoked_plan"] = True
        editor = self.options(); editor.custom(); editor.click(1020); self.closed_options(editor)
        self.plan(self.custom_plan)
        self.host.click(native.ADD)
        self.wait(lambda: (self.queue / "jobs" / self.work_id / "job.manifest").is_file()
                  and self.host.enabled(native.REFRESH), "explicit custom job committed", 30)
        require((self.queue / "jobs" / self.work_id / "job.manifest").read_bytes() == self.custom_job,
                "GUI did not commit the exact independently planned options")
        self.evidence["before"] = retain(self.queue, self.output / "queue-before.zip")

    def metric(self, key):
        return self.host.message(self.host.hwnd, 0x817f, key)

    def observe(self, step):
        require(step == STEPS[len(self.evidence["observations"])], "recognition native observation order")
        active = step in STEPS[3:11]
        ready = step in STEPS[4:11]
        reads = self.evidence.setdefault("observation_reads", [])
        accepted = None

        def anchor():
            selected = self.host.message(self.host.control(native.LIST), 0x0188)
            return dict(selected_index=selected, selected_row=self.host.row(selected),
                refresh=self.host.enabled(native.REFRESH),
                enabled={str(i): self.host.enabled(i) for i in BUTTONS},
                owned_worker=self.metric(3), audition_phase=self.metric(1),
                child_pid=self.child.pid if self.child else None,
                child_alive=bool(self.child and self.child.poll() is None))

        def child_matches(value):
            require(value["child_alive"] == active,
                    "actual inference child ended before ready action was observed")
            if self.child:
                require(value["child_pid"] == self.evidence["worker"]["pid"],
                        "actual inference child identity changed during observation")

        def settled(value):
            return (value["refresh"] and value["owned_worker"] == int(active)
                    and (not ready or all(value["enabled"][str(i)] for i in (114, 116, 124, 129))))

        def sample():
            nonlocal accepted
            # Keep every rejected read within the original bounded report;
            # never truncate noisy evidence and then claim a successful proof.
            require(len(reads) < 256, "recognition observation read bound")
            before = anchor()
            attempt = dict(step=step, before=before, accepted=False)
            reads.append(attempt)
            child_matches(before)
            if not settled(before):
                attempt["reason"] = "before-not-settled"
                return False
            control = self.host.control(native.LIST)
            selected = self.host.message(control, 0x0188)
            selected_row = self.host.row(selected)
            value = dict(step=step, elapsed_ms=int((time.monotonic() - self.started) * 1000),
                owned_worker=self.metric(3), audition_phase=self.metric(1), audition_frame=self.metric(2),
                child_pid=self.child.pid if self.child else None,
                child_alive=bool(self.child and self.child.poll() is None),
                panel=dict(hwnd=int(self.host.hwnd), pid=self.host.process.pid, **{"class": CLASS},
                    owner_hwnd=int(get_window(self.host.hwnd, 4) or 0), visible=bool(native.is_visible(self.host.hwnd)),
                    child_ids=children(self.host.hwnd), selected_id=selected_row.split("  |  ")[0],
                    selected_row=selected_row, enabled={str(i): self.host.enabled(i) for i in BUTTONS}),
                main=dict(installed=self.host.metric(692), home=self.host.metric(315), notes=self.host.metric(70),
                    source_sha256=self.host.source_hash(), playback_frame=self.host.metric(0), audition=self.host.metric(43),
                    loader_active=self.host.metric(690), loader_worker=self.host.metric(691)))
            attempt["observation"] = value
            self.own()
            after = anchor()
            attempt["after"] = after
            child_matches(value)
            child_matches(after)
            captured = dict(selected_index=selected, selected_row=selected_row,
                enabled=value["panel"]["enabled"],
                **{key: value[key] for key in ("owned_worker", "audition_phase", "child_pid", "child_alive")})
            # A timer may start and finish a listing between individual Win32
            # reads. Check every captured control plus selection/worker/phase,
            # not just two successful checks of the Refresh button.
            if not settled(after) or any(before[key] != field or after[key] != field
                                         for key, field in captured.items()):
                attempt["reason"] = "observation-changed-during-read"
                return False
            attempt["accepted"] = True
            accepted = value
            return True

        self.wait(sample, step + " settled controls")
        require(accepted is not None, "recognition observation was not captured")
        self.evidence["observations"].append(accepted)

    def attach_worker(self):
        class Entry(C.Structure):
            _fields_ = [("size", W.DWORD), ("usage", W.DWORD), ("pid", W.DWORD),
                        ("heap", C.c_size_t), ("module", W.DWORD), ("threads", W.DWORD),
                        ("parent", W.DWORD), ("priority", W.LONG), ("flags", W.DWORD),
                        ("exe", W.WCHAR * 260)]
        create = self.ui.kernel.CreateToolhelp32Snapshot
        create.argtypes, create.restype = [W.DWORD, W.DWORD], W.HANDLE
        first, following = self.ui.kernel.Process32FirstW, self.ui.kernel.Process32NextW
        for fn in (first, following):
            fn.argtypes, fn.restype = [W.HANDLE, C.POINTER(Entry)], W.BOOL
        handle = create(2, 0)
        require(handle not in (None, C.c_void_p(-1).value), "actual worker process snapshot")
        found = []
        try:
            item = Entry(); item.size = C.sizeof(item)
            ok = first(handle, C.byref(item))
            while ok:
                if item.parent == self.host.process.pid and item.exe.casefold() == self.worker_exe.name.casefold():
                    found.append(item.pid)
                ok = following(handle, C.byref(item))
        finally:
            self.ui.close_handle(handle)
        require(len(found) == 1, "actual owned inference child is absent or ambiguous")
        self.child = Child(self.ui, found[0], self.host.process.pid, self.worker_exe)
        self.evidence["worker"] = dict(pid=self.child.pid, parent_pid=self.host.process.pid,
            handle_pid=int(self.ui.process_id(self.child.handle)), image_sha256=digest(self.worker_exe.read_bytes()),
            image_path=str(self.worker_exe), exit_code=None)

    def playback(self):
        self.host.click(native.LISTEN)
        self.wait(lambda: self.metric(1) == 2 and self.metric(2) > 0, "actual private result playback")

    def stop(self):
        self.host.click(native.STOP_LISTEN)
        self.wait(lambda: self.metric(1) == 4 and self.metric(2) == 0, "private result playback stopped")

    def run(self):
        self.launch(); self.edit_options()
        self.verify_ready(); self.playback(); self.observe("idle_playing")
        self.select(self.work_id, 1)
        self.wait(lambda: not self.host.enabled(native.RUN), "active audition blocks new heavy inference")
        self.observe("queued_blocked")
        # The parent's ordinary assigned F4 Stop must also stop this private
        # player while Home still has an empty document.
        self.host.tap(0x73)
        self.wait(lambda: self.metric(1) == 4 and self.metric(2) == 0, "ordinary Home Stop stops ready audition")
        self.evidence["home_stop_key"] = 0x73
        self.wait(lambda: self.host.enabled(native.RUN), "Stop releases heavy inference admission")
        self.observe("idle_stopped")
        self.host.click(native.RUN)
        attempt = self.queue / "jobs" / self.work_id / "attempts/00000001"
        self.wait(lambda: (attempt / "started.manifest").exists() and self.metric(3) == 1,
                  "actual synthetic inference child started", 30)
        self.attach_worker(); self.observe("worker_running")
        self.verify_ready(); self.observe("ready_verified")
        self.evidence["captures"].append(self.host.capture(self.output / CAPTURES[2]))
        export = self.work / "export"
        self.host.set(native.OUTPUT, export)
        self.host.click(native.EXPORT)
        self.wait(lambda: (export / "recognition-result.manifest").is_file()
                  and self.host.enabled(native.EXPORT), "ready result exported while other inference continues")
        self.observe("ready_exported")
        self.playback(); self.observe("ready_playing")
        self.evidence["captures"].append(self.host.capture(self.output / CAPTURES[3]))
        self.host.click(native.LISTEN)
        self.wait(lambda: self.metric(1) == 3, "ready result preview paused during other inference")
        self.observe("ready_paused")
        held = self.metric(2); time.sleep(.15)
        require(self.metric(1) == 3 and self.metric(2) == held, "paused preview kept advancing")
        self.host.click(native.LISTEN)
        self.wait(lambda: self.metric(1) == 2 and self.metric(2) >= held,
                  "same preview resumed without inference or document loading")
        self.observe("ready_resumed")
        self.stop(); self.observe("ready_stopped")
        self.host.click(native.OPEN_STUDIO)
        self.wait(lambda: self.host.metric(692) == 1 and self.host.metric(697) == 1
                  and self.host.source_hash() == RESULT and self.host.enabled(native.OPEN_STUDIO),
                  "exact ready MIDI opened while unrelated inference continues")
        self.observe("ready_opened")
        self.wait(lambda: native.foreground_window() == self.host.main, "actual opened Studio foreground")
        self.evidence["captures"].append(self.host.capture_studio(self.output / CAPTURES[4]))
        self.select(self.work_id, 1); self.host.click(native.CANCEL)
        self.wait(lambda: (attempt / "outcome.manifest").exists() and self.metric(3) == 0
                  and self.child.poll() is not None, "synthetic worker cancelled and reaped", 30)
        self.observe("worker_cancelled")
        self.evidence["worker"]["exit_code"] = self.child.poll()
        checked = self.command("--recognition-check-result", self.queue, self.ready_id, 3)
        (self.output / "verified-result.txt").write_bytes(checked)
        require(digest(self.source.read_bytes()) == self.source_hash, "native proof changed original synthetic source")
        self.evidence["after"] = retain(self.queue, self.output / "queue-after.zip")
        self.evidence["export"] = retain(export, self.output / "export.zip")
        self.host.close(); self.evidence["clean_exits"] = 1
        self.evidence["passed"] = True
        self.evidence["files"] = [row(path.name, path.read_bytes()) for path in sorted(self.output.iterdir()) if path.is_file()]
        (self.output / "check.json").write_text(json.dumps(self.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        result = verify(self.output, self.evidence["exe_sha256"], self.evidence["worker_sha256"],
                        self.evidence["bank_sha256"], self.evidence["commit"])
        (self.output / "readback.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        negative = negative_controls(self.output, self.evidence["exe_sha256"], self.evidence["worker_sha256"],
                                     self.evidence["bank_sha256"], self.evidence["commit"])
        (self.output / "negative-controls.json").write_text(json.dumps(negative, indent=2) + "\n", encoding="utf-8")
        shutil.rmtree(self.work)
        return result

    def close(self):
        if self.client:
            self.client.cleanup()
        if self.child:
            if self.child.poll() is None:
                self.child.kill(); self.child.wait()
            self.child.dispose()
        if self.host:
            self.host.abort()
        if self.parent_handle:
            self.ui.close_handle(self.parent_handle)


def probe(exe, worker, bank, model, queue, ready_id, output):
    proof = None
    try:
        proof = Proof(exe, worker, bank, model, queue, ready_id, output)
        result = proof.run()
        print("RECOGNITION_OPTIONS_NATIVE_PASS exact JOB-4 options; existing real result Verify/Export/Open/preview during one cancelled synthetic inference")
        return result
    except BaseException as error:
        if proof:
            proof.evidence["passed"] = False
            proof.evidence["failure"] = dict(waiting_for=proof.waiting_for, error=f"{type(error).__name__}: {error}")
            (proof.output / "failure.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        raise
    finally:
        if proof:
            proof.close()
