#!/usr/bin/env python3
"""Qualify serial USER API observations on the owned fixture, never Studio.

Uses installed x64 CDB, hardware execution breakpoints and a local symbol
path. Bounded framing/retained-process cleanup follows the earlier owned CDB
controller; the historical unqualified kernel allocation adapter is unused.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import queue
import secrets
import shutil
import subprocess
import sys
import threading
import time
import traceback

from t34_user_receipt import (APIS, FALSE_FLAGS, MAX_FRAME, PLAN, SCHEMA, digest,
    fixture_ready, image_size, json_value, lines, parse_entry, parse_return,
    parse_stack, prefix, require, source_binding, verify)

MAX_OUTPUT = 8 * 1024 * 1024


def api(dll, name, result, *args):
    value = getattr(dll, name)
    value.restype, value.argtypes = result, args
    return value


def record(path):
    raw = path.read_bytes()
    return dict(file=path.name, bytes=len(raw), sha256=digest(raw))


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def environment():
    # Never inherit a symbol-server path or an unrelated fixture mode.
    excluded = {"_NT_SYMBOL_PATH", "_NT_ALT_SYMBOL_PATH", "_NT_EXECUTABLE_IMAGE_PATH"}
    return {key: value for key, value in os.environ.items()
            if key.upper() not in excluded and not key.upper().startswith("PIANINO_")}


def debugger(output):
    candidates = []
    for key in ("ProgramFiles(x86)", "ProgramFiles"):
        if os.environ.get(key):
            path = Path(os.environ[key]) / "Windows Kits/10/Debuggers/x64/cdb.exe"
            if path.is_file() and path not in candidates: candidates.append(path)
    require(candidates, "installed x64 CDB unavailable; no installation or fallback")
    path = candidates[0]
    raw = path.read_bytes(); image_size(raw)
    result = subprocess.run([str(path), "-version"], capture_output=True, timeout=15, env=environment())
    version = result.stdout + result.stderr
    require(result.returncode == 0 and 0 < len(version) < 65536, "installed debugger version unavailable")
    (output / "debugger-version.txt").write_bytes(version)
    return path, dict(path=str(path), sha256=digest(raw), installed_only=True)


class Owned:
    """Keep the actual fixture process object through every debugger wait."""
    def __init__(self, process, image):
        self.process, self.kernel = process, C.WinDLL("kernel32", use_last_error=True)
        self.close_handle = api(self.kernel, "CloseHandle", W.BOOL, W.HANDLE)
        self.pid = api(self.kernel, "GetProcessId", W.DWORD, W.HANDLE)
        self.handle = api(self.kernel, "OpenProcess", W.HANDLE, W.DWORD, W.BOOL, W.DWORD)(0x0010143A, False, process.pid)
        require(self.handle, "retain owned fixture process")
        try:
            self.live()
            query = api(self.kernel, "QueryFullProcessImageNameW", W.BOOL, W.HANDLE, W.DWORD, W.LPWSTR, C.POINTER(W.DWORD))
            text, size = C.create_unicode_buffer(32768), W.DWORD(32768)
            require(query(self.handle, 0, text, C.byref(size)) and Path(text.value).resolve(strict=True) == image,
                    "retained fixture image differs")
            self.image_sha256 = digest(image.read_bytes())
            times = api(self.kernel, "GetProcessTimes", W.BOOL, W.HANDLE, *([C.POINTER(W.FILETIME)] * 4))
            birth, ended, kernel, user = (W.FILETIME() for _ in range(4))
            require(times(self.handle, C.byref(birth), C.byref(ended), C.byref(kernel), C.byref(user)), "process creation identity")
            self.birth = birth.dwLowDateTime | (birth.dwHighDateTime << 32)
        except BaseException:
            self.close(); raise

    def live(self):
        require(self.process.poll() is None and self.pid(self.handle) == self.process.pid, "fixture process exited/changed")

    def debugged(self):
        self.live()
        present = W.BOOL()
        require(api(self.kernel, "CheckRemoteDebuggerPresent", W.BOOL, W.HANDLE, C.POINTER(W.BOOL))(
            self.handle, C.byref(present)), "debugger attachment query failed")
        return bool(present.value)

    def interrupt(self, debugger_process):
        require(debugger_process.poll() is None and self.debugged(), "cannot interrupt without owned attached debugger")
        require(api(self.kernel, "DebugBreakProcess", W.BOOL, W.HANDLE)(self.handle), "owned debug break failed")

    def close(self):
        if self.handle: self.close_handle(self.handle); self.handle = None


class Job:
    """Kernel-enforced cleanup if the Python controller itself goes away."""
    def __init__(self):
        kernel = C.WinDLL("kernel32", use_last_error=True)
        self.kernel = kernel
        self.close_handle = api(kernel, "CloseHandle", W.BOOL, W.HANDLE)
        self.handle = api(kernel, "CreateJobObjectW", W.HANDLE, C.c_void_p, W.LPCWSTR)(None, None)
        require(self.handle, "owned cleanup job creation failed")
        class Basic(C.Structure):
            _fields_ = [("process_time", C.c_int64), ("job_time", C.c_int64), ("flags", W.DWORD),
                ("min_ws", C.c_size_t), ("max_ws", C.c_size_t), ("active", W.DWORD),
                ("affinity", C.c_size_t), ("priority", W.DWORD), ("scheduling", W.DWORD)]
        class Extended(C.Structure):
            _fields_ = [("basic", Basic), ("io", C.c_uint64 * 6), ("process_memory", C.c_size_t),
                ("job_memory", C.c_size_t), ("peak_process", C.c_size_t), ("peak_job", C.c_size_t)]
        try:
            require(C.sizeof(Extended) == 144, "native cleanup job ABI")
            limits = Extended(); limits.basic.flags = 0x2000
            require(api(kernel, "SetInformationJobObject", W.BOOL, W.HANDLE, C.c_int, C.c_void_p, W.DWORD)(
                self.handle, 9, C.byref(limits), C.sizeof(limits)), "owned cleanup job limits failed")
        except BaseException:
            self.close(); raise

    def attach(self, process):
        require(process.poll() is None, "cannot assign exited child")
        handle = api(self.kernel, "OpenProcess", W.HANDLE, W.DWORD, W.BOOL, W.DWORD)(0x00101101, False, process.pid)
        require(handle, "owned job process handle failed")
        try:
            require(api(self.kernel, "GetProcessId", W.DWORD, W.HANDLE)(handle) == process.pid
                    and api(self.kernel, "AssignProcessToJobObject", W.BOOL, W.HANDLE, W.HANDLE)(self.handle, handle),
                    "owned child job assignment failed")
        finally: self.close_handle(handle)

    def close(self):
        if self.handle:
            require(self.close_handle(self.handle), "owned cleanup job close failed")
            self.handle = None


class Fixture:
    def __init__(self, exe, output, job):
        self.output, self.rows, self.error = output, queue.Queue(maxsize=32), None
        self.errors = (output / "fixture.stderr.txt").open("xb")
        self.process = subprocess.Popen([str(exe), "--owned-user-fixture-v1"], stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=self.errors, env=environment())
        self.thread = threading.Thread(target=self.read, name="owned-user-fixture-reader", daemon=True)
        try:
            job.attach(self.process)
            self.thread.start()
        except BaseException:
            self.process.kill(); self.process.wait(timeout=10); self.errors.close(); raise

    def read(self):
        try:
            with (self.output / "fixture.jsonl").open("xb") as stream:
                total = 0
                while True:
                    raw = self.process.stdout.readline(4097)
                    if not raw: break
                    total += len(raw)
                    require(len(raw) <= 4096 and raw.endswith(b"\n") and total <= 65536, "fixture transcript bound")
                    stream.write(raw); stream.flush()
                    self.rows.put(raw, timeout=5)
        except BaseException as error:
            self.error = str(error)

    def receive(self):
        raw = self.rows.get(timeout=15)
        require(self.error is None, self.error or "fixture reader failed")
        return json_value(raw)

    def send(self, text):
        require(self.process.poll() is None and len(text) <= 128 and text.isascii(), "fixture command ownership/bound")
        self.process.stdin.write((text + "\n").encode("ascii")); self.process.stdin.flush()

    def close(self):
        if self.process.poll() is None:
            self.process.kill(); self.process.wait(timeout=10)
        self.thread.join(timeout=3)
        self.errors.close()
        require(not self.thread.is_alive() and self.error is None, "fixture reader did not drain")


def quoted(text):
    # CDB's ba CommandString consumes one level of C escapes before .printf.
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def entry_command(nonce, ordinal, api_name):
    body = (f'.printf "{prefix(nonce, "ENTRY")} {ordinal} {api_name} %x %x %p %p %p %p %p %p\\n", '
            '@$tpid, @$tid, @rsp, @rip, @rcx, @rdx, @r8, poi(@rsp); '
            f'.echo {prefix(nonce, "ENTRY_DONE")} {ordinal}')
    return f"ba0 e1 user32!{api_name} " + quoted(body)


def return_command(nonce, ordinal, api_name, entry):
    result = "@rax" if api_name.startswith("Create") else "@eax"
    body = (f'.printf "{prefix(nonce, "RETURN")} {ordinal} {api_name} %x %x %p %p %p\\n", '
            '@$tpid, @$tid, @rsp, @rip, ' + result + '; '
            f'.echo {prefix(nonce, "RETURN_DONE")} {ordinal}')
    return f'ba0 e1 0x{entry["return_address"]:x} ' + quoted(body)


class Debugger:
    def __init__(self, path, owned, output, report, job):
        self.owned, self.output, self.report = owned, output, report
        self.nonce = report["nonce"]
        self.buffer, self.condition = bytearray(), threading.Condition()
        self.error, self.eof, self.running, self.closed = None, False, False, False
        self.ordinal, self.process, self.thread = 0, None, None
        (output / "symbols").mkdir()
        # Resolve the fixture before any register record. CDB's first lazy
        # symbol load can print a checksum warning inside a .printf record.
        command = self.command_bytes("attach", [".expr /s masm", ".inline 0", "version",
            ".reload /f t34_user_fixture.exe", "lm m t34_user_fixture",
            f'.printf "{prefix(self.nonce, "ATTACHED")} %x\\n", @$tpid'])
        path_command = output / "01-attach.cdb"; path_command.write_bytes(command)
        try:
            self.process = subprocess.Popen([str(path), "-p", str(owned.process.pid), "-G", "-noshell",
                "-y", str(output / "symbols"), "-cf", str(path_command)], stdin=subprocess.PIPE,
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=environment(), creationflags=subprocess.CREATE_NO_WINDOW)
            job.attach(self.process)
            self.thread = threading.Thread(target=self.read, name="owned-user-cdb-reader", daemon=True)
            self.thread.start()
            raw, span = self.collect(0, prefix(self.nonce, "END") + " 1", 45)
            self.save_capture("attach", path_command, raw, span)
            require(owned.debugged(), "debugger failed to attach to retained fixture")
        except BaseException:
            self.abort(); raise

    def read(self):
        try:
            with (self.output / "cdb.stdout.raw").open("xb") as stream:
                while True:
                    raw = os.read(self.process.stdout.fileno(), 4096)
                    if not raw: break
                    with self.condition:
                        require(len(self.buffer) + len(raw) <= MAX_OUTPUT, "debugger output bound")
                        stream.write(raw); stream.flush(); self.buffer.extend(raw); self.condition.notify_all()
        except BaseException as error:
            with self.condition: self.error = str(error); self.condition.notify_all()
        finally:
            with self.condition: self.eof = True; self.condition.notify_all()

    def collect(self, start, marker, seconds=20):
        deadline = time.monotonic() + seconds
        with self.condition:
            while True:
                require(self.error is None, self.error or "debugger reader failed")
                raw = bytes(self.buffer[start:])
                require(len(raw) <= MAX_FRAME, "debugger frame bound")
                complete = raw[:raw.rfind(b"\n") + 1]
                if complete and any(row == marker or row.startswith(marker + " ") for row in lines(complete)):
                    return raw, [start, len(self.buffer)]
                require(not self.eof and self.process.poll() is None, "debugger exited before exact marker")
                remaining = deadline - time.monotonic()
                require(remaining > 0, "debugger deadline: " + marker)
                self.condition.wait(min(.1, remaining))

    def command_bytes(self, label, body):
        self.ordinal += 1
        return ("\n".join([f'.echo {prefix(self.nonce, "BEGIN")} {self.ordinal}', *body,
                           f'.echo {prefix(self.nonce, "END")} {self.ordinal}', ""])).encode("ascii")

    def write(self, raw):
        require(self.process.poll() is None, "debugger process is gone")
        with (self.output / "cdb.commands.jsonl").open("ab") as stream:
            # Python's Windows monotonic clock can use GetTickCount64: the
            # native qualification observed 75 adjacent writes with equal
            # timestamps. Measure each write with the performance counter;
            # do not synthesize order by incrementing or changing the reader.
            stream.write((json.dumps(dict(at_ns=time.perf_counter_ns(), command=raw.decode("ascii"))) + "\n").encode("ascii"))
        self.process.stdin.write(raw); self.process.stdin.flush()

    def save_capture(self, label, command_path, raw, span):
        path = self.output / f"{self.ordinal:02d}-{label}.raw"; path.write_bytes(raw)
        result = record(path)
        self.report["captures"].append(dict(ordinal=self.ordinal, label=label, command=record(command_path), reply=result, span=span))
        return result

    def checkpoint(self, label, body):
        require(not self.closed, "debugger already detached")
        if self.running:
            self.owned.interrupt(self.process); self.running = False
        command = self.command_bytes(label, body)
        path = self.output / f"{self.ordinal:02d}-{label}.cdb"; path.write_bytes(command)
        with self.condition: start = len(self.buffer)
        self.write(command)
        raw, span = self.collect(start, prefix(self.nonce, "END") + f" {self.ordinal}")
        return self.save_capture(label, path, raw, span)

    def resume(self):
        require(not self.running and not self.closed, "invalid debugger resume")
        self.write(b"g\n"); self.running = True

    def observation(self, ordinal, kind):
        with self.condition: start = len(self.buffer)
        self.resume()
        raw, span = self.collect(start, prefix(self.nonce, kind + "_DONE") + f" {ordinal}")
        self.running = False
        path = self.output / f"call-{ordinal:02d}-{kind.lower()}.raw"; path.write_bytes(raw)
        return raw, record(path), span

    def finish(self):
        self.checkpoint("detach", ["bc *", "bl"])
        self.write(b"qd\n")
        code = self.process.wait(timeout=15)
        self.thread.join(timeout=3)
        require(code == 0 and not self.thread.is_alive() and self.error is None, "debugger normal detach/drain failed")
        require(not self.owned.debugged(), "debugger still attached")
        self.closed = True
        return code

    def abort(self):
        # A paused debuggee cannot finish its exit while CDB retains the
        # pending debug event. Request termination of both actual owned
        # process objects before waiting for either; never kill by PID.
        processes = [process for process in (self.owned.process, self.process) if process is not None]
        errors = []
        for process in processes:
            try:
                if process.poll() is None: process.kill()
            except BaseException as error: errors.append(str(error))
        for process in processes:
            try: process.wait(timeout=10)
            except BaseException as error: errors.append(str(error))
        if self.thread is not None and self.thread.ident is not None:
            self.thread.join(timeout=3)
            if self.thread.is_alive(): errors.append("debugger reader still active after owned termination")
        require(not errors, "owned debugger abort: " + "; ".join(errors))


def run(exe, output, commit):
    require(sys.platform == "win32", "actual USER qualification requires Windows")
    exe = Path(exe).resolve(strict=True)
    require(exe.name == "t34_user_fixture.exe", "only the explicit owned fixture can run")
    output = Path(output).resolve(); output.mkdir(parents=True, exist_ok=False)
    report = dict(schema=SCHEMA, commit=commit, nonce=secrets.token_hex(16), status="unsupported",
        qualified=False, execution_completed=False, capture_kind="hardware-execution-breakpoints",
        captures=[], calls=[], cleanup_errors=[], **dict.fromkeys(FALSE_FLAGS, False))
    fixture = owned = controller = job = None
    started = time.monotonic()
    try:
        report["source_files"] = source_binding(commit)
        cdb, report["debugger"] = debugger(output)
        retained = output / "t34_user_fixture.exe"; shutil.copyfile(exe, retained)
        report["fixture_exe"] = record(retained)
        job = Job()
        fixture = Fixture(exe, output, job)
        owned = Owned(fixture.process, exe)
        ready = fixture_ready(fixture.receive(), fixture.process.pid)
        require(ready["created_filetime"] == owned.birth, "fixture/retained process creation differs")
        report["process"] = dict(pid=fixture.process.pid, args=[str(exe), "--owned-user-fixture-v1"],
            created_filetime=owned.birth, image_sha256=owned.image_sha256, debugger_detached=False)
        controller = Debugger(cdb, owned, output, report, job)
        image = (ready["image_base"], ready["image_base"] + image_size(exe.read_bytes()))
        for ordinal, (lane, operation, slot) in enumerate(PLAN, 1):
            require(time.monotonic() - started < 300, "owned USER total deadline")
            api_name = APIS[operation]
            controller.checkpoint(f"arm-{ordinal}", [".expr /s masm", "bc *", entry_command(report["nonce"], ordinal, api_name), "bl"])
            fixture.send(f"{ordinal} {lane} {operation} {slot}")
            raw, entry_file, entry_span = controller.observation(ordinal, "ENTRY")
            entry = parse_entry(raw, report["nonce"], ordinal, api_name, fixture.process.pid,
                                ready["owner_tids"][lane], ready["apis"][api_name], image)
            stack = controller.checkpoint(f"stack-{ordinal}", [".inline 0", ".echo " + prefix(report["nonce"], "STACK"), "knL 0x40"])
            parse_stack((output / stack["file"]).read_bytes(), report["nonce"], entry)
            controller.checkpoint(f"return-{ordinal}", ["bc *", return_command(report["nonce"], ordinal, api_name, entry), "bl"])
            raw, return_file, return_span = controller.observation(ordinal, "RETURN")
            returned = parse_return(raw, report["nonce"], ordinal, api_name, entry)
            controller.checkpoint(f"clear-{ordinal}", ["bc *", "bl"])
            controller.resume()
            result = fixture.receive()
            require(result.get("ordinal") == ordinal and result.get("result") == returned["result"], "independent fixture return differs")
            report["calls"].append(dict(ordinal=ordinal, api=api_name, entry=entry_file, returned=return_file,
                stack=stack, entry_span=entry_span, return_span=return_span))
        report["debugger_exit_code"] = controller.finish()
        report["process"]["debugger_detached"] = True
        fixture.send("quit")
        require(fixture.receive().get("done") is True, "fixture owners did not finish")
        report["process"]["exit_code"] = fixture.process.wait(timeout=10)
        require(report["process"]["exit_code"] == 0, "fixture exit failed")
        report.update(status="complete", qualified=True, execution_completed=True)
    except BaseException:
        report["failure"] = traceback.format_exc()
    finally:
        if controller is not None and not controller.closed:
            try: controller.abort()
            except BaseException as error: report["cleanup_errors"].append("debugger: " + str(error))
        if fixture is not None:
            try: fixture.close()
            except BaseException as error: report["cleanup_errors"].append("fixture: " + str(error))
        if owned is not None: owned.close()
        if job is not None:
            try: job.close(); report["job_closed"] = True
            except BaseException as error: report["cleanup_errors"].append("job: " + str(error))
        if (output / "fixture.jsonl").is_file(): report["fixture_transcript"] = record(output / "fixture.jsonl")
        report["supporting_files"] = [record(output / name) for name in
            ("debugger-version.txt", "cdb.stdout.raw", "cdb.commands.jsonl") if (output / name).is_file()]
        write_json(output / "check.json", report)
    try:
        result = verify(output, commit)
    except BaseException:
        report.update(status="unsupported", qualified=False, execution_completed=False)
        report.setdefault("failure", traceback.format_exc()); write_json(output / "check.json", report)
        raise
    write_json(output / "verified.json", result)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe"); parser.add_argument("output"); parser.add_argument("commit")
    args = parser.parse_args()
    print(json.dumps(run(args.exe, args.output, args.commit), indent=2))
