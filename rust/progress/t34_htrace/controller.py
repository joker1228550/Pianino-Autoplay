"""Persistent CDB on one retained owned Windows PID, with bounded output."""
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import queue
import secrets
import struct
import subprocess
import sys
import threading
import time

from binding import require, sha
from protocol import (MAX_LOG_BYTES, MAX_PHASE_BYTES, commands, complete,
                      parse_frame, require_helper_trace)


def api(dll, name, args, result):
    call = getattr(dll, name)
    call.argtypes, call.restype = args, result
    return call


def debugger_environment(environment=None):
    # Windows variable names are case-insensitive. An inherited alternate
    # symbol path could otherwise override the explicit local-only -y path.
    source = os.environ if environment is None else environment
    implicit = {"_NT_SYMBOL_PATH", "_NT_ALT_SYMBOL_PATH", "_NT_EXECUTABLE_IMAGE_PATH"}
    return {key: value for key, value in source.items() if key.upper() not in implicit}


def inventory(output):
    record = {"schema": "pianino.htrace-debugger.v1", "installation_performed": False,
              "platform": sys.platform, "candidates": [], "status": "unavailable"}
    selected = None
    if os.name == "nt":
        for key in ("ProgramFiles(x86)", "ProgramFiles"):
            parent = os.environ.get(key)
            if not parent:
                continue
            path = Path(parent) / "Windows Kits/10/Debuggers/x64/cdb.exe"
            row = {"path": str(path), "exists": path.is_file()}
            if path.is_file():
                raw = path.read_bytes()
                require(len(raw) >= 64 and raw[:2] == b"MZ", "invalid installed CDB image")
                offset = struct.unpack_from("<I", raw, 60)[0]
                require(offset + 6 <= len(raw) and raw[offset:offset + 4] == b"PE\0\0"
                        and struct.unpack_from("<H", raw, offset + 4)[0] == 0x8664,
                        "CDB must be native x64")
                row.update(bytes=len(raw), sha256=sha(path))
                if selected is None:
                    selected = path
            record["candidates"].append(row)
    if selected is not None:
        version = subprocess.run([str(selected), "-version"], capture_output=True, timeout=15,
                                 env=debugger_environment())
        require(version.returncode == 0 and 0 < len(version.stdout) + len(version.stderr) <= 65536,
                "installed CDB version preflight failed")
        record.update(status="available", path=str(selected), sha256=sha(selected),
                      version=(version.stdout + version.stderr).decode("utf-8", errors="replace"),
                      binaries_executed=True)
    else:
        record["binaries_executed"] = False
    (Path(output) / "debugger-availability.json").write_text(json.dumps(record, indent=2) + "\n")
    return selected, record


class OwnedProcess:
    def __init__(self, process, image):
        require(os.name == "nt", "Windows debugger protocol unavailable")
        self.process = process
        self.image = Path(image).resolve(strict=True)
        self.kernel = C.WinDLL("kernel32", use_last_error=True)
        self.get_pid = api(self.kernel, "GetProcessId", [W.HANDLE], W.DWORD)
        self.close_handle = api(self.kernel, "CloseHandle", [W.HANDLE], W.BOOL)
        self.check_debugger = api(self.kernel, "CheckRemoteDebuggerPresent",
                                  [W.HANDLE, C.POINTER(W.BOOL)], W.BOOL)
        self.break_process = api(self.kernel, "DebugBreakProcess", [W.HANDLE], W.BOOL)
        opener = api(self.kernel, "OpenProcess", [W.DWORD, W.BOOL, W.DWORD], W.HANDLE)
        # Query, VM read/write/operation and create-thread rights are scoped to
        # this freshly launched child. CDB obtains its own debug attachment.
        self.handle = opener(0x0010143A, False, process.pid)
        require(bool(self.handle), "owned debug process handle unavailable")
        try:
            self.live()
            query = api(self.kernel, "QueryFullProcessImageNameW",
                        [W.HANDLE, W.DWORD, W.LPWSTR, C.POINTER(W.DWORD)], W.BOOL)
            text, count = C.create_unicode_buffer(32768), W.DWORD(32768)
            require(bool(query(self.handle, 0, text, C.byref(count)))
                    and Path(text.value).resolve(strict=True) == self.image,
                    "owned debugger target image differs")
            self.image_sha256 = sha(self.image)
        except BaseException:
            self.close()
            raise

    def live(self):
        require(self.process.poll() is None and self.get_pid(self.handle) == self.process.pid,
                "owned debugger target exited or changed")

    def debugged(self):
        self.live()
        present = W.BOOL()
        require(bool(self.check_debugger(self.handle, C.byref(present))),
                "CheckRemoteDebuggerPresent failed")
        return bool(present.value)

    def interrupt(self, debugger):
        # DebugBreakProcess on an undebugged process can terminate it. Refuse
        # before the API unless our persistent CDB is alive and attached.
        require(debugger.poll() is None and self.debugged(),
                "cannot break a target without the live owned debugger")
        require(bool(self.break_process(self.handle)), "DebugBreakProcess failed")

    def close(self):
        if self.handle:
            self.close_handle(self.handle)
            self.handle = None


class Controller:
    def __init__(self, cdb, owned, output):
        self.owned, self.output = owned, Path(output)
        self.output.mkdir()
        (self.output / "symbols").mkdir()
        self.nonce = secrets.token_hex(16)
        self.ordinal = 1
        self.frames = []
        self.buffer = bytearray()
        self.condition = threading.Condition()
        self.reader_error = None
        self.eof = False
        self.running = False
        self.closed = False
        self.process = None
        initial = commands(self.nonce, 1, "attached", ["version", "lm", "!htrace -enable"])
        (self.output / "initial.cdb").write_bytes(initial)
        # Empty local symbol cache: no tool installation or implicit symbol
        # download. Preserve module offsets and unresolved stacks as observed.
        try:
            self.process = subprocess.Popen(
                [str(cdb), "-p", str(owned.process.pid), "-G", "-noshell",
                 "-y", str(self.output / "symbols"),
                 "-logo", str(self.output / "cdb.log"),
                 "-cf", str(self.output / "initial.cdb")],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                creationflags=subprocess.CREATE_NO_WINDOW, env=debugger_environment())
            self.reader = threading.Thread(target=self._read, daemon=True)
            self.reader.start()
            self._collect(0, "attached", 45)
            require(self.owned.debugged(), "CDB did not attach to the owned target")
        except BaseException:
            self.abort()
            raise

    def _read(self):
        try:
            with (self.output / "cdb.stdout.raw").open("xb") as stream:
                while True:
                    raw = os.read(self.process.stdout.fileno(), 4096)
                    if not raw:
                        break
                    with self.condition:
                        require(len(self.buffer) + len(raw) <= MAX_LOG_BYTES,
                                "CDB total output byte bound")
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

    def _collect(self, start, phase, seconds=30):
        deadline = time.monotonic() + seconds
        with self.condition:
            while True:
                require(self.reader_error is None, self.reader_error or "CDB reader failed")
                raw = bytes(self.buffer[start:])
                require(len(raw) <= MAX_PHASE_BYTES, "CDB phase output byte bound")
                if complete(raw, self.nonce, self.ordinal, phase):
                    break
                require(not self.eof and self.process.poll() is None,
                        "CDB exited before its exact phase marker")
                remaining = deadline - time.monotonic()
                require(remaining > 0, "CDB phase deadline exceeded: " + phase)
                self.condition.wait(min(.1, remaining))
        frame = parse_frame(raw, self.nonce, self.ordinal, phase, self.owned.process.pid)
        name = f"{self.ordinal:02d}-{phase}.raw"
        (self.output / name).write_bytes(raw)
        frame["file"] = name
        self.frames.append(frame)
        self._save()
        return frame

    def _save(self):
        receipt = {"schema": "pianino.htrace-frames.v1", "nonce": self.nonce,
                   "pid": self.owned.process.pid, "image_sha256": self.owned.image_sha256,
                   "frames": self.frames, "detached": self.closed,
                   "root_cause_proven": False, "strict_gate_unchanged": True}
        if self.closed:
            receipt["logs"] = {name: {"bytes": (self.output / name).stat().st_size,
                                      "sha256": sha(self.output / name)}
                               for name in ("cdb.stdout.raw", "cdb.log", "initial.cdb")}
        (self.output / "frames.json").write_text(json.dumps(receipt, indent=2) + "\n")

    def _write(self, raw):
        require(self.process.poll() is None, "CDB exited before command write")
        self.process.stdin.write(raw)
        self.process.stdin.flush()

    def resume(self):
        require(not self.running and not self.closed, "invalid CDB resume state")
        self._write(b"g\n")
        self.running = True

    def checkpoint(self, phase, body):
        require(not self.closed, "CDB session is already detached")
        if self.running:
            self.owned.interrupt(self.process)
            self.running = False
        self.ordinal += 1
        with self.condition:
            start = len(self.buffer)
        self._write(commands(self.nonce, self.ordinal, phase, body))
        return self._collect(start, phase)

    def finish(self):
        self.checkpoint("detach", ["!htrace -disable"])
        self._write(b"qd\n")
        require(self.process.wait(timeout=15) == 0, "CDB normal detach failed")
        self.reader.join(timeout=3)
        require(not self.reader.is_alive() and self.reader_error is None,
                "CDB reader did not drain")
        self.owned.live()
        require(not self.owned.debugged(), "CDB remained attached after qd")
        self.closed = True
        self._save()

    def abort(self):
        # Failure cleanup affects only the freshly launched diagnostic target.
        # End the target before the debugger if normal qd cannot be completed.
        if self.owned.process.poll() is None:
            self.owned.process.kill()
            self.owned.process.wait(timeout=10)
        if self.process and self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=10)
        if hasattr(self, "reader") and self.reader.ident is not None:
            self.reader.join(timeout=3)


class Helper:
    def __init__(self, output):
        self.output = Path(output)
        self.output.mkdir()
        self.errors = (self.output / "stderr.raw").open("xb")
        self.process = subprocess.Popen([sys.executable, "-u", str(Path(__file__).with_name("synthetic_helper.py"))],
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.errors)
        self.lines = queue.Queue(maxsize=4)
        self.transcript = []
        self.ordinal = 0

        def read():
            try:
                while True:
                    line = self.process.stdout.readline(4097)
                    self.lines.put(line, timeout=15)
                    if not line or len(line) > 4096:
                        break
            except BaseException as error:
                self.lines.put(error, timeout=1)

        self.reader = threading.Thread(target=read, daemon=True)
        self.reader.start()
        try:
            ready = self.receive()
            require(ready == {"ready": True, "pid": self.process.pid,
                              "schema": "pianino.htrace-helper.v1"}, "synthetic helper bootstrap differs")
        except BaseException:
            self.cleanup()
            raise

    def receive(self):
        raw = self.lines.get(timeout=15)
        require(isinstance(raw, bytes) and 0 < len(raw) <= 4096 and raw.endswith(b"\n"),
                "synthetic helper response bound")
        self.transcript.append(raw)
        (self.output / "transcript.jsonl").write_bytes(b"".join(self.transcript))
        return json.loads(raw)

    def call(self, op):
        self.process.stdin.write((json.dumps({"op": op}) + "\n").encode())
        self.process.stdin.flush()
        self.ordinal += 1
        row = self.receive()
        require(row.get("ok") is True and row.get("ordinal") == self.ordinal,
                "synthetic helper response identity differs")
        return row

    def cleanup(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=10)
        self.reader.join(timeout=2)
        self.errors.close()


def self_test(cdb, output):
    helper = Helper(Path(output) / "helper")
    owned = controller = None
    try:
        owned = OwnedProcess(helper.process, sys.executable)
        controller = Controller(cdb, owned, Path(output) / "helper-debugger")
        controller.checkpoint("helper_baseline", ["!htrace -snapshot", "!handle 0 1"])
        controller.resume()
        helper.call("ping")
        handle = helper.call("open")["handle"]
        opened = controller.checkpoint("helper_open", ["!htrace -diff", "!handle 0 1"])
        controller.resume()
        helper.call("close")
        closed = controller.checkpoint("helper_closed", [f"!htrace {handle:x}", "!handle 0 1"])
        require_helper_trace(opened, closed, handle)
        controller.resume()
        helper.call("ping")
        controller.finish()
        helper.call("ping")
        helper.call("quit")
        require(helper.process.wait(timeout=10) == 0, "synthetic helper clean exit failed")
        result = {"status": "complete", "pid": helper.process.pid, "handle": handle,
                  "image_sha256": owned.image_sha256,
                  "open_stack_observed": True, "close_stack_observed": True,
                  "normal_detach": True, "clean_exit": 0}
        (Path(output) / "helper-result.json").write_text(json.dumps(result, indent=2) + "\n")
        return result
    finally:
        if controller and not controller.closed:
            controller.abort()
        helper.cleanup()
        if owned:
            owned.close()
