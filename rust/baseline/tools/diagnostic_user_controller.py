"""CDB broker for one freshly launched, retained Windows process.

Ownership, installed-debugger inventory, local-only symbols and normal qd
cleanup reuse the proven design in t34_htrace/controller.py and idle_capture.py
at 2b7ca5ec4d639a42cdc5644f617bc6cc7d2b7305.  There is no !htrace here.
"""
import ctypes as C
from ctypes import wintypes as W
import os
from pathlib import Path
import queue
import secrets
import struct
import subprocess
import sys
import threading
import time

from diagnostic_user_protocol import (BOUNDS, Correlator, ERROR, canonical, digest,
    entry_command, initial_commands, output_line, parse_event, parse_initial,
    prompt_command, require, return_command, token)


def write_json(path, value):
    Path(path).write_bytes(canonical(value) + b"\n")


def pin(path):
    raw = Path(path).read_bytes()
    return dict(bytes=len(raw), sha256=digest(raw))


def debugger_environment(environment=None):
    source = os.environ if environment is None else environment
    implicit = {"_NT_SYMBOL_PATH", "_NT_ALT_SYMBOL_PATH", "_NT_EXECUTABLE_IMAGE_PATH"}
    return {key: value for key, value in source.items() if key.upper() not in implicit}


def native_x64(path):
    raw = Path(path).read_bytes()
    require(len(raw) >= 64 and raw[:2] == b"MZ", "invalid native image")
    offset = struct.unpack_from("<I", raw, 60)[0]
    require(offset + 96 <= len(raw) and raw[offset:offset+4] == b"PE\0\0"
            and struct.unpack_from("<H", raw, offset+4)[0] == 0x8664
            and struct.unpack_from("<H", raw, offset+24)[0] == 0x20b,
            "native x64 PE32+ image required")
    return dict(bytes=len(raw), sha256=digest(raw),
                stack_reserve=struct.unpack_from("<Q", raw, offset+24+72)[0])


def inventory(output):
    record = dict(schema="pianino.user-debugger-inventory.v1", installation_performed=False,
                  platform=sys.platform, candidates=[], status="unavailable")
    selected = None
    if os.name == "nt":
        for key in ("ProgramFiles(x86)", "ProgramFiles"):
            if not os.environ.get(key):
                continue
            path = Path(os.environ[key]) / "Windows Kits/10/Debuggers/x64/cdb.exe"
            row = dict(path=str(path), exists=path.is_file())
            if path.is_file():
                row.update(native_x64(path))
                if selected is None:
                    selected = path
            record["candidates"].append(row)
    if selected is not None:
        version = subprocess.run([str(selected), "-version"], capture_output=True, timeout=15,
                                 env=debugger_environment())
        require(version.returncode == 0 and 0 < len(version.stdout)+len(version.stderr) <= 65536,
                "installed CDB preflight failed")
        record.update(status="available", path=str(selected), **pin(selected),
                      version=(version.stdout+version.stderr).decode("utf-8", errors="replace"))
    write_json(Path(output) / "debugger-availability.json", record)
    require(selected is not None, "installed native x64 CDB unavailable; no installation attempted")
    return selected


def api(dll, name, arguments, result):
    call = getattr(dll, name)
    call.argtypes, call.restype = arguments, result
    return call


class OwnedProcess:
    def __init__(self, process, image):
        require(os.name == "nt" and process.poll() is None, "live owned Windows process required")
        self.process, self.image = process, Path(image).resolve(strict=True)
        self.handle = None
        kernel = C.WinDLL("kernel32", use_last_error=True)
        self.get_pid = api(kernel, "GetProcessId", [W.HANDLE], W.DWORD)
        self.close_handle = api(kernel, "CloseHandle", [W.HANDLE], W.BOOL)
        self.check_debugger = api(kernel, "CheckRemoteDebuggerPresent",
                                 [W.HANDLE, C.POINTER(W.BOOL)], W.BOOL)
        self.break_process = api(kernel, "DebugBreakProcess", [W.HANDLE], W.BOOL)
        opener = api(kernel, "OpenProcess", [W.DWORD, W.BOOL, W.DWORD], W.HANDLE)
        self.handle = opener(0x0010143A, False, process.pid)
        require(self.handle, "owned debug handle unavailable")
        try:
            self.live()
            query = api(kernel, "QueryFullProcessImageNameW",
                        [W.HANDLE, W.DWORD, W.LPWSTR, C.POINTER(W.DWORD)], W.BOOL)
            image_name, length = C.create_unicode_buffer(32768), W.DWORD(32768)
            require(query(self.handle, 0, image_name, C.byref(length)) and
                    Path(image_name.value).resolve(strict=True) == self.image,
                    "owned debugger image differs")
            times = api(kernel, "GetProcessTimes", [W.HANDLE]+[C.POINTER(W.FILETIME)]*4, W.BOOL)
            creation, exit_time, kernel_time, user_time = (W.FILETIME() for _ in range(4))
            require(times(self.handle, C.byref(creation), C.byref(exit_time),
                          C.byref(kernel_time), C.byref(user_time)), "owned process creation time unavailable")
            self.creation = (creation.dwHighDateTime << 32) | creation.dwLowDateTime
            self.image_pin = native_x64(self.image)
            self.gui = api(C.WinDLL("user32", use_last_error=True), "GetGuiResources",
                           [W.HANDLE, W.DWORD], W.DWORD)
        except BaseException:
            self.close()
            raise

    def live(self):
        require(self.process.poll() is None and self.get_pid(self.handle) == self.process.pid,
                "owned debugger process exited or changed")

    def debugged(self):
        self.live()
        present = W.BOOL()
        require(self.check_debugger(self.handle, C.byref(present)), "debugger ownership query failed")
        return bool(present.value)

    def interrupt(self, debugger):
        require(debugger.poll() is None and self.debugged(), "refusing to break an undebugged target")
        require(self.break_process(self.handle), "owned DebugBreakProcess failed")

    def sample(self):
        self.live()
        C.set_last_error(0)
        count = int(self.gui(self.handle, 1))
        require(count > 0 or C.get_last_error() == 0, "owned GetGuiResources failed")
        require(count <= 65536, "owned USER counter bound")
        return dict(pid=self.process.pid, creation_filetime=self.creation, user_objects=count,
                    monotonic_ns=time.monotonic_ns(), utc_ns=time.time_ns())

    def close(self):
        if self.handle:
            self.close_handle(self.handle)
            self.handle = None


class Controller:
    """Only the service thread writes CDB commands after initialization.

The .pcmd record marks an actual stop, independently of an entry/return print.
An interrupt request can race an API breakpoint.  In that case the API stop is
processed normally; the requested ntdll break must still be consumed before
sampling or detach.  qd is never issued with an injected break outstanding.
"""
    def __init__(self, debugger, owned, output, *, helper=False):
        self.owned, self.output = owned, Path(output)
        self.output.mkdir()
        (self.output / "symbols").mkdir()
        self.nonce, self.helper = secrets.token_hex(16), helper
        self.started = time.monotonic()
        self.condition = threading.Condition()
        self.abort_lock = threading.Lock()
        self.buffer, self.cursor = bytearray(), 0
        self.reader_error = self.error = None
        self.eof = self.closed = False
        self.aborted, self.cleanup_errors = False, []
        self.requests = queue.Queue(maxsize=2)
        self.command_bytes, self.return_breakpoints = 0, {}
        self.checkpoints, self.interrupts = [], []
        self.process = self.reader = self.worker = None
        self.model = None
        self.setup_ack = False
        self.running = False
        self.stop_event = None
        self.active_request = None
        self.interrupt_pending = False
        self.request_interrupted = False
        self.last_ack = -1
        self.command_file = (self.output / "commands.raw").open("xb")
        self.progress = (self.output / "events.jsonl").open("xb")
        initial = initial_commands(self.nonce, helper)
        (self.output / "initial.cdb").write_bytes(initial)
        try:
            require(not owned.debugged(), "fresh owned target already has a debugger")
            self.process = subprocess.Popen([str(debugger), "-p", str(owned.process.pid), "-G",
                "-noshell", "-y", str(self.output / "symbols"), "-cf", str(self.output / "initial.cdb")],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                creationflags=subprocess.CREATE_NO_WINDOW, env=debugger_environment())
            self.reader = threading.Thread(target=self._read, daemon=True)
            self.reader.start()
            raw = self._until(token(self.nonce) + " END", 20)
            initial_record = parse_initial(raw, self.nonce, owned.process.pid, helper)
            require(owned.debugged(), "CDB did not attach to the retained process")
            self.model = Correlator(initial_record)
            (self.output / "initial.raw").write_bytes(raw)
            self._send([prompt_command(self.nonce)] +
                       [entry_command(self.nonce, group) for group in initial_record["groups"]] +
                       [f'.printf "{token(self.nonce)} A 0 %x\\n", @$tpid'])
            self._until(f"{token(self.nonce)} A 0 {owned.process.pid:x}", 5)
            self.last_ack = 0
            self.checkpoints.append(dict(label="after-attach", event=0, paused=True,
                                         **self.owned.sample()))
            self._save()
        except BaseException as error:
            self.fail(error)
            raise

    def _read(self):
        try:
            with (self.output / "cdb.stdout.raw").open("xb") as stream:
                while True:
                    raw = os.read(self.process.stdout.fileno(), 4096)
                    if not raw:
                        break
                    with self.condition:
                        require(len(self.buffer)+len(raw) <= BOUNDS["raw_bytes"], "CDB output byte limit")
                        stream.write(raw)
                        stream.flush()
                        self.buffer.extend(raw)
                        self.condition.notify_all()
        except BaseException as error:
            with self.condition:
                self.reader_error = f"{type(error).__name__}: {error}"
                self.condition.notify_all()
        finally:
            with self.condition:
                self.eof = True
                self.condition.notify_all()

    def _line(self, seconds=.05):
        deadline = time.monotonic()+seconds
        with self.condition:
            while True:
                require(self.reader_error is None, self.reader_error or "CDB reader failed")
                end = self.buffer.find(b"\n", self.cursor)
                if end >= 0:
                    line = bytes(self.buffer[self.cursor:end+1])
                    self.cursor = end+1
                    require(len(line) <= 65536, "CDB output line limit")
                    text = output_line(line)
                    # A displayed command is not an event.  Error output is
                    # still fatal even if a later .echo would appear.
                    require(not ERROR.search(text), "CDB command error: " + text[:240])
                    return line
                require(not self.eof and self.process.poll() is None, "CDB exited before normal detach")
                remaining = deadline-time.monotonic()
                if remaining <= 0:
                    return None
                self.condition.wait(min(.05, remaining))

    def _until(self, marker, seconds):
        start, deadline = self.cursor, time.monotonic()+seconds
        while time.monotonic() < deadline:
            line = self._line(min(.1, max(.001, deadline-time.monotonic())))
            if line is not None and output_line(line) == marker:
                return bytes(self.buffer[start:self.cursor])
        raise ValueError("CDB framed command deadline")

    def _send(self, commands):
        raw = ("\n".join(commands)+"\n").encode("ascii")
        require(self.command_bytes+len(raw) <= BOUNDS["command_bytes"], "CDB command byte limit")
        require(self.process is not None and self.process.poll() is None, "CDB unavailable for command")
        self.command_file.write(raw)
        self.command_file.flush()
        self.command_bytes += len(raw)
        self.process.stdin.write(raw)
        self.process.stdin.flush()

    def _update_returns(self):
        desired = self.model.returns()
        commands = []
        previous = self.return_breakpoints
        # Keep even inactive PC/ID pairs until qd.  Clearing a stopped
        # breakpoint and recycling its ID is not part of the measured window.
        pcs = set(previous) | set(desired)
        require(len(pcs) <= BOUNDS["return_pcs"], "distinct return PC session bound")
        used = {row[0] for row in previous.values()}
        current = {}
        for pc in sorted(pcs):
            pairs = desired.get(pc, set())
            if pc in previous:
                ident = previous[pc][0]
            else:
                ident = next((i for i in range(64, 96) if i not in used), None)
                require(ident is not None, "return breakpoint ID bound")
                used.add(ident)
            if pc not in previous or previous[pc][1] != pairs:
                commands.append(return_command(self.nonce, ident, pc, pairs, update=pc in previous))
            current[pc] = ident, pairs
        self.return_breakpoints = current
        return commands

    def start(self):
        require(self.worker is None and not self.closed, "invalid tracer start")
        self._send(["g"])
        self.running = True
        self.worker = threading.Thread(target=self._serve, daemon=True)
        self.worker.start()

    def _ack_resume(self, commands):
        commands.append(f'.printf "{token(self.nonce)} A {len(self.model.events)} %x\\n", @$tpid')
        commands.append("g")
        self._send(commands)
        self.running = True

    def _checkpoint(self, request, commands):
        require(not self.model.pending() and not self.interrupt_pending,
                "checkpoint/detach with an unfinished call or interrupt")
        require(len(self.checkpoints) < BOUNDS["checkpoints"], "USER checkpoint bound")
        ordinal = len(self.checkpoints)
        marker = f"{token(self.nonce)} C {ordinal} {self.owned.process.pid:x}"
        self._send(commands + [f'.printf "{token(self.nonce)} C {ordinal} %x\\n", @$tpid'])
        self._until(marker, 5)
        record = dict(label=request["label"], event=len(self.model.events), paused=True,
                      **self.owned.sample())
        self.checkpoints.append(record)
        if request["kind"] == "finish":
            self.model.finish()
            self._send(["bc *", ".bpsync 0", ".pcmd -c", f".echo {token(self.nonce)} DETACH", "qd"])
            require(self.process.wait(timeout=10) == 0, "normal CDB qd failed")
            self.reader.join(timeout=2)
            require(not self.reader.is_alive() and self.reader_error is None, "CDB output did not drain")
            require(not self.owned.debugged(), "CDB remained attached after qd")
            require(time.monotonic()-self.started <= BOUNDS["seconds"], "USER detach exceeded trace time budget")
            self.closed = True
            self.checkpoints.append(dict(label="after-detach", event=len(self.model.events), paused=False,
                                         **self.owned.sample()))
        else:
            self._ack_resume([])
        self._save()
        request["result"] = record
        request["done"].set()
        self.active_request, self.request_interrupted = None, False

    def _stop(self, event):
        require(event["pid"] == self.owned.process.pid, "prompt stopped in another process")
        self.running = False
        commands = []
        if self.stop_event is not None:
            pending = self.stop_event
            require(all(event[k] == pending[k] for k in ("pid", "tid", "pc", "rsp")),
                    "actual debugger stop differs from its API event")
            record = self.model.apply(pending)
            self.progress.write(canonical(record)+b"\n")
            self.progress.flush()
            self.stop_event = None
            commands += self._update_returns()
        else:
            require(self.interrupt_pending and event["pc"] in
                    (self.model.initial["interrupt"], self.model.initial["interrupt"]+1),
                    "unexpected debugger stop or exception")
            self.interrupt_pending = False
            self.request_interrupted = True
            self.interrupts.append(dict(event=len(self.model.events), **event))
        if self.active_request is not None and not self.model.pending() and not self.interrupt_pending:
            self._checkpoint(self.active_request, commands)
        else:
            self._ack_resume(commands)

    def _inactive(self, event):
        require(self.running and self.stop_event is None and self.last_ack == len(self.model.events),
                "inactive hit outside an acknowledged running state")
        self.model.inactive(event)

    def _serve(self):
        try:
            while not self.closed:
                require(time.monotonic()-self.started <= BOUNDS["seconds"], "USER trace time budget exhausted")
                self.owned.live()
                if self.active_request is None:
                    try:
                        self.active_request = self.requests.get_nowait()
                    except queue.Empty:
                        pass
                if self.active_request is not None and self.running and not self.interrupt_pending and not self.request_interrupted:
                    self.owned.interrupt(self.process)
                    self.interrupt_pending = True
                line = self._line()
                if line is None:
                    continue
                text = output_line(line)
                ack = f"{token(self.nonce)} A "
                if text.startswith(ack):
                    fields = text[len(ack):].split()
                    require(len(fields) == 2 and fields[0].isdecimal()
                            and fields[1] == f"{self.owned.process.pid:x}"
                            and int(fields[0]) == len(self.model.events), "CDB command acknowledgement differs")
                    self.last_ack = int(fields[0])
                    continue
                event = parse_event(line, self.nonce)
                if event is None:
                    continue
                if event["type"] == "P":
                    self._stop(event)
                elif event["type"] == "I":
                    self._inactive(event)
                else:
                    require(self.stop_event is None and self.last_ack == len(self.model.events),
                            "missing acknowledgement or repeated API stop")
                    self.stop_event = event
        except BaseException as error:
            self.fail(error)
            if self.active_request is not None:
                self.active_request["done"].set()

    def check(self):
        require(self.error is None, self.error or "USER tracer failed")
        require(self.reader_error is None, self.reader_error or "USER debugger reader failed")
        if not self.closed:
            self.owned.live()

    def request(self, kind, label):
        self.check()
        require(self.worker is not None and not self.closed and kind in ("sample", "finish"),
                "invalid USER checkpoint request")
        request = dict(kind=kind, label=label, done=threading.Event())
        self.requests.put_nowait(request)
        require(request["done"].wait(15), "USER checkpoint response deadline")
        self.check()
        require("result" in request, "USER checkpoint incomplete")
        return request["result"]

    def _save(self):
        record = dict(schema="pianino.user-debugger-session.v1", nonce=self.nonce,
            pid=self.owned.process.pid, creation_filetime=self.owned.creation,
            image=self.owned.image_pin, helper=self.helper, bounds=BOUNDS,
            complete=self.closed and not self.aborted and self.error is None, error=self.error,
            normal_detach=self.closed and not self.aborted, aborted=self.aborted,
            cleanup_errors=self.cleanup_errors, elapsed_ms=round((time.monotonic()-self.started)*1000),
            initial=self.model.initial if self.model else None,
            calls=self.model.calls if self.model else [],
            events=len(self.model.events) if self.model else 0,
            inactive_hits=self.model.inactive_hits if self.model else [],
            checkpoints=self.checkpoints, interrupts=self.interrupts,
            pending_interrupt=self.interrupt_pending,
            command_bytes=self.command_bytes)
        for name in ("initial.cdb", "initial.raw", "commands.raw", "events.jsonl", "cdb.stdout.raw"):
            path = self.output / name
            if path.is_file():
                record.setdefault("files", {})[name] = pin(path)
        write_json(self.output / "session.json", record)

    def cleanup(self, label, action):
        """Cleanup is bounded and secondary; it must not mask the first error."""
        try:
            return action()
        except BaseException as error:
            if len(self.cleanup_errors) < 16:
                self.cleanup_errors.append(dict(stage=label,
                    error=f"{type(error).__name__}: {error}"[:1024]))
            return None

    def fail(self, error):
        if self.error is None:
            self.error = f"{type(error).__name__}: {error}"
        # Retain a partial session before any cleanup, then repin the drained
        # raw bytes afterwards.  Neither snapshot is a normal-detach claim.
        self.aborted = True
        self.cleanup("save-before-abort", self._save)
        self.cleanup("abort", self.abort)
        self.cleanup("close-streams", self.close_files)
        self.cleanup("save-after-abort", self._save)

    def abort(self):
        # Only this fresh, retained helper/Studio can be terminated.  An
        # unfinished trace is retained as such, never completed synthetically.
        self.aborted = True
        with self.abort_lock:
            # TerminateProcess requests death, but a stopped debuggee may not
            # finish until its outstanding debug event is released.  Never
            # wait for it while the attached CDB is still holding that event.
            if self.owned.process.poll() is None:
                self.cleanup("terminate-target", self.owned.process.kill)
            if self.process is not None and self.process.poll() is None:
                self.cleanup("terminate-debugger", self.process.kill)
            if self.process is not None:
                self.cleanup("wait-debugger", lambda: self.process.wait(timeout=5))
            self.cleanup("wait-target", lambda: self.owned.process.wait(timeout=5))
            if self.reader is not None and self.reader is not threading.current_thread():
                self.cleanup("join-reader", lambda: self.reader.join(timeout=2))
        if self.worker is not None and self.worker is not threading.current_thread():
            self.cleanup("join-worker", lambda: self.worker.join(timeout=3))
            self.cleanup("worker-exit", lambda: require(not self.worker.is_alive(),
                "USER service did not stop after owned cleanup"))

    def close_files(self):
        self.command_file.close()
        self.progress.close()
