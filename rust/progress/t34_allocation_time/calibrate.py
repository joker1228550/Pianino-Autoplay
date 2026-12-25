"""Calibrate hardware allocation/return observation on an owned native fixture.

This first stage deliberately cannot launch Studio. Real Windows results are a
prerequisite for a later retained-d780 capture, not release/T34 acceptance.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import queue
import re
import secrets
import struct
import subprocess
import sys
import tempfile
import threading
import time

import allocation_protocol as protocol
from ledger import Ledger
import source

LIMIT_SECONDS = 600
LIMIT_BYTES = 64 << 20


def legacy():
    for folder in ("t34_htrace", "t34_symbols", "t34_owned_image"):
        sys.path.insert(0, str(source.ROOT / "rust/progress" / folder))
    import controller
    from owner_thread import NativeThreadApi
    from disk_capture import OwnedJob
    return controller, NativeThreadApi, OwnedJob


def save_raw(output, name, raw):
    protocol.require(re.fullmatch(r"[a-z0-9.-]{1,80}", name) and len(raw) <= LIMIT_BYTES, "raw output bound/name")
    with (output / name).open("xb") as stream:
        stream.write(raw)
    return {"file": name, **source.record(output / name)}


def build_fixture(repo, temporary, output):
    fixture = repo / "rust/progress/t34_allocation_time/native_helper.c"
    vswhere = Path(os.environ.get("ProgramFiles(x86)", "")) / "Microsoft Visual Studio/Installer/vswhere.exe"
    protocol.require(vswhere.is_absolute() and vswhere.is_file(), "installed MSVC discovery unavailable")
    found = subprocess.run([str(vswhere), "-latest", "-products", "*", "-requires",
        "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"],
        check=True, capture_output=True, timeout=30).stdout.decode("utf-8-sig").strip().splitlines()
    protocol.require(len(found) == 1 and Path(found[0]).is_absolute(), "ambiguous installed MSVC")
    setup = Path(found[0]) / "Common7/Tools/VsDevCmd.bat"
    protocol.require(setup.is_file(), "installed MSVC environment unavailable")
    executable, obj, pdb = (temporary / name for name in ("allocation_fixture.exe", "fixture.obj", "fixture.pdb"))
    batch = temporary / "build.cmd"
    protocol.require(not any(any(c in str(p) for c in '\"%\r\n;') for p in (fixture, setup, temporary)),
                     "unsupported owned/toolchain path spelling")
    batch.write_bytes("\r\n".join(("@echo off", f'call "{setup}" -no_logo -arch=amd64 -host_arch=amd64',
        "if errorlevel 1 exit /b 1", f'where cl.exe > "{temporary / "compiler.txt"}"',
        "if errorlevel 1 exit /b 1",
        f'cl.exe /nologo /W4 /WX /TC /Od /Zi /D_CRT_SECURE_NO_WARNINGS /Fe:"{executable}" '
        f'/Fo:"{obj}" /Fd:"{temporary / "compile.pdb"}" "{fixture}" /link /DEBUG /INCREMENTAL:NO /PDB:"{pdb}"',
        "exit /b %errorlevel%", "")).encode("utf-8"))
    process = subprocess.run(["cmd.exe", "/d", "/c", str(batch)], cwd=temporary,
                             capture_output=True, timeout=120)
    compiler_log = save_raw(output, "compiler.stdout.raw", process.stdout)
    save_raw(output, "compiler.stderr.raw", process.stderr)
    protocol.require(process.returncode == 0, "owned native fixture compilation failed")
    compilers = (temporary / "compiler.txt").read_text(encoding="utf-8-sig").strip().splitlines()
    protocol.require(len(compilers) == 1, "ambiguous installed cl.exe")
    compiler = Path(compilers[0]).resolve(strict=True)
    protocol.require(compiler.is_relative_to(Path(found[0]).resolve(strict=True))
                     and compiler.name.casefold() == "cl.exe", "compiler outside selected MSVC")
    data = executable.read_bytes()
    protocol.require(len(data) >= 64 and data[:2] == b"MZ", "fixture PE absent")
    pe = struct.unpack_from("<I", data, 60)[0]
    protocol.require(data[pe:pe + 4] == b"PE\0\0" and struct.unpack_from("<H", data, pe + 4)[0] == 0x8664,
                     "fixture is not native x64")
    return executable, {"source": source.record(fixture), "compiler": source.record(compiler),
                        "executable": source.record(executable), "pdb": source.record(pdb),
                        "compiler_stdout": compiler_log, "product_built": False}


class Fixture:
    def __init__(self, executable, output):
        self.output, self.ordinal = output, 0
        self.errors = (output / "fixture.stderr.raw").open("xb")
        self.process = subprocess.Popen([str(executable)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=self.errors, close_fds=True)
        self.lines, self.transcript = queue.Queue(maxsize=16), []

        def read():
            try:
                while True:
                    raw = self.process.stdout.readline(4097)
                    self.lines.put(raw, timeout=15)
                    if not raw or len(raw) > 4096:
                        break
            except BaseException as error:
                self.lines.put(error, timeout=1)

        self.reader = threading.Thread(target=read, daemon=True)
        self.reader.start()
        self.ready = self.receive()
        protocol.require(set(self.ready) == {"ready", "pid", "tid", "foreign_tid"}
                         and self.ready["ready"] is True and self.ready["pid"] == self.process.pid
                         and self.ready["tid"] != self.ready["foreign_tid"], "fixture bootstrap identity")
        for name in ("pid", "tid", "foreign_tid"):
            protocol.integer(self.ready[name], 1, 0xffffffff, "fixture " + name)

    def receive(self, check=None):
        deadline = time.monotonic() + 20
        while True:
            if check is not None:
                check()
            remaining = deadline - time.monotonic()
            protocol.require(remaining > 0, "fixture response deadline")
            try:
                raw = self.lines.get(timeout=remaining if check is None else min(.05, remaining))
                break
            except queue.Empty:
                continue
        if check is not None:
            check()
        protocol.require(type(raw) is bytes and 0 < len(raw) <= 4096 and raw.endswith(b"\n"),
                         "fixture response bound")
        self.transcript.append(raw)
        protocol.require(len(self.transcript) <= 66, "fixture transcript bound")
        (self.output / "fixture.jsonl").write_bytes(b"".join(self.transcript))
        return json.loads(raw)

    def send(self, op):
        protocol.require(op in ("foreign", "create", "create_fail", "duplicate", "close_source",
                                "close", "close_duplicate", "quit"), "fixture command scope")
        self.ordinal += 1
        self.process.stdin.write((op + "\n").encode("ascii"))
        self.process.stdin.flush()

    def answer(self, check=None):
        row = self.receive(check)
        protocol.require(row.get("ordinal") == self.ordinal and row.get("ok") is True, "fixture reply ordinal")
        return row

    def call(self, op):
        self.send(op)
        return self.answer()

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=10)
        self.reader.join(timeout=2)
        self.errors.close()


class Debugger:
    """A calibration adapter around the original owned persistent CDB stream."""
    def __init__(self, cdb, owned, output):
        Controller, _, _ = legacy()
        class CalibrationController(Controller.Controller):
            def abort(self):
                # Terminating a paused debuggee can require its debugger to
                # consume the exit event. End the owned debugger first.
                self.calibration_cleanup_errors = abort_controller(self)
                current = sys.exc_info()[1]
                if current is not None:
                    current.observer_cleanup_errors = self.calibration_cleanup_errors
        self.control = CalibrationController(cdb, owned, output / "debugger")
        self.output, self.sequence, self.events = output, 0, 0
        self.current = None
        self.nonce = self.control.nonce
        self.commands = []

    def position(self):
        with self.control.condition:
            return len(self.control.buffer)

    def raw(self, start):
        with self.control.condition:
            return bytes(self.control.buffer[start:])

    def wait(self, start, predicate, why):
        deadline = time.monotonic() + 20
        with self.control.condition:
            while True:
                protocol.require(self.control.reader_error is None, self.control.reader_error or "CDB reader failed")
                raw = bytes(self.control.buffer[start:])
                protocol.require(len(raw) <= protocol.MAX_FRAME_BYTES, "calibration frame byte bound")
                protocol.check_native(raw)
                if predicate(raw):
                    return raw
                protocol.require(not self.control.eof and self.control.process.poll() is None,
                                 "CDB exited before " + why)
                remaining = deadline - time.monotonic()
                protocol.require(remaining > 0, "CDB deadline: " + why)
                self.control.condition.wait(min(.05, remaining))

    @staticmethod
    def output_lines(raw):
        return [protocol.output_line(row) for row in raw.decode("latin-1").splitlines(keepends=True)
                if row.endswith("\n")]

    def command(self, body):
        protocol.require(1 <= len(body) <= 12 and all(type(line) is str and "\n" not in line
                         and "\r" not in line and len(line) <= 16384 for line in body), "calibration command bound")
        if self.control.running:
            self.control.owned.interrupt(self.control.process)
            self.control.running = False
        self.sequence += 1
        begin = protocol.tag(self.nonce, "BEGIN") + f" {self.sequence}"
        end = protocol.tag(self.nonce, "END") + f" {self.sequence}"
        raw_command = (".echo " + begin + "\n" + "\n".join(body) + "\n.echo " + end + "\n").encode("ascii")
        start = self.position()
        self.control._write(raw_command)
        raw = self.wait(start, lambda value: end in self.output_lines(value), "command completion")
        name = f"command-{self.sequence:03d}"
        row = {"ordinal": self.sequence, "commands": save_raw(self.output, name + ".cdb", raw_command),
               "observed": save_raw(self.output, name + ".raw", raw)}
        self.commands.append(row)
        protocol.command_frame(raw, self.nonce, self.sequence)
        return row, raw

    def arm(self, owner_tid, handles):
        return self.command(protocol.arm_commands(self.nonce, owner_tid, handles))[0]

    def go(self):
        self.control.resume()

    def await_stop(self, start, kind):
        prefix = protocol.tag(self.nonce, kind)
        raw = self.wait(start, lambda value: any(line.startswith(prefix + " ")
                                                for line in self.output_lines(value)), kind)
        self.control.running = False
        if kind == "RETURN":
            protocol.require(not any(line.startswith(protocol.tag(self.nonce, "ENTRY") + " ")
                                     for line in self.output_lines(raw)), "concurrent observed call while return slot occupied")
        return raw

    def call(self, fixture, op, ledger, *, negative=None):
        self.current = {"operation": op, "negative": negative, "stage": "entry-arm"}
        owner_tid = fixture.ready["tid"]
        arm = self.arm(owner_tid, sorted(ledger.active))
        start = self.position()
        self.go()
        fixture.send(op)
        raw_entry = self.await_stop(start, "ENTRY")
        self.events += 1
        name = f"event-{self.events:03d}"
        entry_record = save_raw(self.output, name + "-entry.raw", raw_entry)
        entered = protocol.parse_entry(raw_entry, self.nonce, fixture.process.pid)
        self.current.update(ordinal=self.events, stage="live-stack")
        command, raw_stack = self.command(protocol.stack_commands(self.nonce))
        stack = protocol.parse_stack(raw_stack, self.nonce, entered)
        if entered["api"] == "NtCreateEvent":
            protocol.require(stack["observed_frames"] > 14, "fixture did not establish a deeper actual native unwind")
        else:
            stack = None
        if negative is None:
            ledger.begin(entered, stack)
        override = {"guard_tid": fixture.ready["foreign_tid"]} if negative == "wrong-tid" else \
                   {"guard_rsp": entered["rsp"] + 16} if negative == "wrong-rsp" else {}
        self.current["stage"] = "return-arm"
        return_arm, _ = self.command([protocol.return_command(self.nonce, entered, **override), "bl"])
        resume = self.position()
        self.go()
        self.current["stage"] = "return-observation"
        result = {"ordinal": self.events, "operation": op, "entry": entry_record, "stack_command": command,
                  "arm_command": arm, "return_arm_command": return_arm, "negative": negative}
        if negative is not None:
            answer = fixture.answer(check=lambda: protocol.check_native(self.raw(resume)))
            self.command(["bc *"])
            raw = self.raw(resume)
            protocol.require(not any(line.startswith(protocol.tag(self.nonce, "RETURN") + " ")
                                     for line in self.output_lines(raw)), "conditional return accepted mismatching context")
            protocol.require(answer["status"] == 0 and answer["handle"] > 0, "negative fixture call did not return")
            result.update(return_absence=save_raw(self.output, name + "-negative.raw", raw), fixture=answer)
            self.go()
            result["fixture_cleanup"] = fixture.call("close")
            self.current = None
            return result
        raw_return = self.await_stop(resume, "RETURN")
        returned = protocol.parse_return(raw_return, self.nonce, entered)
        result["return"] = save_raw(self.output, name + "-return.raw", raw_return)
        ledger.finish(returned)
        self.command(["bc 3"])
        self.go()
        answer = fixture.answer()
        validate_fixture(answer, entered, returned)
        result["fixture"] = answer
        self.current = None
        return result

    def finish(self):
        self.command(["bc *"])
        self.control.finish()


def validate_fixture(row, entered, returned):
    protocol.require(set(row) == {"ok", "ordinal", "op", "tid", "status", "handle"}
                     and row["ok"] is True, "fixture result fields")
    for key, upper in (("ordinal", 64), ("tid", 0xffffffff), ("status", 0xffffffff), ("handle", protocol.U64)):
        protocol.integer(row[key], 0 if key in ("status", "handle") else 1, upper, "fixture result " + key)
    operations = {"NtCreateEvent": ("create", "create_fail"), "NtClose": ("close", "close_duplicate"),
                  "NtDuplicateObject": ("duplicate", "close_source")}
    protocol.require(row["op"] in operations[entered["api"]] and row["tid"] == returned["tid"]
                     and row["status"] == returned["status"], "independent fixture status/thread/operation differs")
    expected = returned["handle"] if returned["out_read"] else entered["rcx"] if entered["api"] == "NtClose" else 0
    protocol.require(row["handle"] == expected, "independent fixture handle differs")
    if entered["api"] == "NtDuplicateObject":
        protocol.require(entered["a7"] == (3 if row["op"] == "close_source" else 2), "fixture duplicate options differ")


def abort_controller(control):
    """Cleanup only the original owned Popen objects, preserving every error."""
    errors = []
    for name, process in (("debugger", control.process), ("fixture", control.owned.process)):
        if process is None:
            continue
        try:
            if process.poll() is None:
                process.kill()
            process.wait(timeout=10)
        except BaseException as error:
            errors.append(name + ": " + str(error)[:256])
    reader = getattr(control, "reader", None)
    if reader is not None and reader.ident is not None:
        reader.join(timeout=3)
        if reader.is_alive():
            errors.append("debugger raw reader did not finish")
    return errors


def cleanup_temporary(temporary, *, attempts=20, delay=.1):
    """Bounded Windows file-release cleanup, never discard its final refusal."""
    protocol.integer(attempts, 1, 20, "temporary cleanup attempt bound")
    result = {"attempts": 0, "removed": False, "last_error": None}
    for index in range(1, attempts + 1):
        result["attempts"] = index
        try:
            temporary.cleanup()
            result["removed"] = not Path(temporary.name).exists()
            if not result["removed"]:
                result["last_error"] = "temporary path still exists after cleanup"
            return result
        except OSError as error:
            result["last_error"] = f"{type(error).__name__}: {error}"[:512]
            if index < attempts:
                time.sleep(delay)
    return result


def journal_ledger(report, ledger):
    # A refused/unfinished run must retain the actual queried process creation
    # time and the entered/returned state, without requiring complete().
    if ledger is not None:
        report["process_creation_filetime"] = ledger.process_created
        report["ledger"] = ledger.report()


def worker(args):
    context = json.loads(sys.stdin.buffer.readline(4097))
    protocol.require(context == {"token": args.token, "supervisor_pid": os.getppid(), "job_assigned": True},
                     "owned supervisor bootstrap differs")
    bound = source.guard(args.repo, args.commit)
    Controller, NativeThreadApi, _ = legacy()
    report = {"schema": "pianino.t34-allocation-time.calibration.v1", "status": "incomplete", "source": bound,
              "product_executed": False, "product_built": False, "strict_T34_accepted": False,
              "release_acceptance": False, "instrumented": True, "cases": [], "cleanup_errors": []}
    fixture = owned = debugger = thread_api = ledger = None
    held = []
    code = 1
    try:
        cdb, report["debugger"] = Controller.inventory(args.output)
        protocol.require(cdb is not None, "installed native x64 CDB unavailable")
        executable, report["build"] = build_fixture(args.repo, args.temporary, args.output)
        fixture = Fixture(executable, args.output)
        report["fixture_bootstrap"] = fixture.ready
        owned = Controller.OwnedProcess(fixture.process, executable)
        thread_api = NativeThreadApi()
        report["threads"] = []
        for tid in (fixture.ready["tid"], fixture.ready["foreign_tid"]):
            handle = thread_api.open(tid)
            held.append(handle)
            observed = thread_api.thread(handle)
            protocol.require(observed["tid"] == tid and observed["pid"] == fixture.process.pid
                             and observed["handle_flags"] == 0 and thread_api.wait(handle) == 258,
                             "held native fixture thread identity differs")
            report["threads"].append(observed)
        created = thread_api.process_creation(owned.handle)
        ledger = Ledger(fixture.process.pid, created, fixture.ready["tid"])
        journal_ledger(report, ledger)
        debugger = Debugger(cdb, owned, args.output)
        report["nonce"] = debugger.nonce
        debugger.command([f".sympath {args.temporary}", ".reload /f allocation_fixture.exe"])
        disabled, raw = debugger.command(["!htrace -disable"])
        report["htrace_control"] = {"mode": "disabled-during-hardware-calibration",
            "disabled": disabled, "restored": None, "reuse_effect_claimed": False}
        protocol.htrace_acknowledged(raw, False)
        # A real call on the other held thread must not trigger the owner filter.
        report["foreign_arm"] = debugger.arm(fixture.ready["tid"], [])
        start = debugger.position()
        debugger.go()
        answer = fixture.call("foreign")
        debugger.command(["bc *"])
        foreign = debugger.raw(start)
        protocol.require(answer["tid"] == fixture.ready["foreign_tid"] and answer["status"] == 0
                         and not any(line.startswith(protocol.tag(debugger.nonce, "ENTRY") + " ")
                                     for line in debugger.output_lines(foreign)), "hardware owner-thread filter failed")
        report["foreign"] = {"raw": save_raw(args.output, "foreign.raw", foreign), "fixture": answer}
        for negative in ("wrong-tid", "wrong-rsp"):
            report["cases"].append(debugger.call(fixture, "create", ledger, negative=negative))
        for op in ("create_fail", "create", "duplicate", "close_duplicate", "close_source", "close_duplicate"):
            report["cases"].append(debugger.call(fixture, op, ledger))
        for _ in range(8):
            report["cases"].append(debugger.call(fixture, "create", ledger))
            report["cases"].append(debugger.call(fixture, "close", ledger))
            slots = [row["handle"] for row in ledger.generations]
            if len(set(slots)) < len(slots):
                break
        slots = [row["handle"] for row in ledger.generations]
        reused = len(set(slots)) < len(slots)
        protocol.require(not ledger.active, "fixture retained an observed Event generation")
        report["ledger"] = ledger.complete()
        restored, raw = debugger.command(["!htrace -enable"])
        report["htrace_control"]["restored"] = restored
        protocol.htrace_acknowledged(raw, True)
        debugger.finish()
        report["threads_before_close"] = []
        for handle, before in zip(held, report["threads"]):
            after = thread_api.thread(handle)
            report["threads_before_close"].append(after)
            protocol.require(thread_api.wait(handle) == 258 and after == before,
                             "held fixture thread changed before detach")
        for handle in held:
            thread_api.close(handle)
        held.clear()
        fixture.call("quit")
        protocol.require(fixture.process.wait(timeout=10) == 0, "native fixture did not exit cleanly")
        protocol.require(source.guard(args.repo, args.commit) == bound, "source changed during native calibration")
        report.update(normal_detach=True, fixture_exit=0,
                      held_threads_closed=True, hardware_slots=4, native_owner_filter_proven=True,
                      native_conditional_return_proven=True, actual_reuse_observed=reused)
        protocol.require(reused, "actual handle-slot reuse was not observed within the bound")
        report["status"] = "calibrated"
        code = 0
    except BaseException as error:
        report.update(status="unsupported", error=f"{type(error).__name__}: {error}"[:1024])
        report["cleanup_errors"].extend(getattr(error, "observer_cleanup_errors", []))
    finally:
        journal_ledger(report, ledger)
        if debugger is not None:
            report["commands"] = debugger.commands
            report["pending_observation"] = debugger.current
            if not debugger.control.closed:
                try:
                    debugger.control.abort()
                    report["cleanup_errors"].extend(getattr(debugger.control, "calibration_cleanup_errors", []))
                except BaseException as error:
                    report["cleanup_errors"].append("debugger: " + str(error)[:256])
        for handle in held:
            try:
                thread_api.close(handle)
            except BaseException as error:
                report["cleanup_errors"].append("thread: " + str(error)[:256])
        if fixture is not None:
            try:
                fixture.close()
                report["fixture_transcript"] = source.record(args.output / "fixture.jsonl")
            except BaseException as error:
                report["cleanup_errors"].append("fixture: " + str(error)[:256])
        if owned is not None:
            try:
                owned.close()
            except BaseException as error:
                report["cleanup_errors"].append("owned process query: " + str(error)[:256])
        if report["cleanup_errors"]:
            report["status"], code = "unsupported", 1
        source.write(args.output / "calibration.json", report)
    return code


def run(args):
    source.guard(args.repo, args.commit)
    protocol.require(os.name == "nt", "actual Windows hardware calibration is required")
    args.output.mkdir(parents=True, exist_ok=False)
    _, _, OwnedJob = legacy()
    report = {"schema": "pianino.t34-allocation-time.supervisor.v1", "status": "incomplete",
              "commit": args.commit, "kill_on_close": True, "job_closed": False,
              "assigned_before_start": False, "limit_seconds": LIMIT_SECONDS, "product_executed": False,
              "cleanup_errors": [],
              "run_id": os.environ.get("GITHUB_RUN_ID"), "run_attempt": os.environ.get("GITHUB_RUN_ATTEMPT")}
    job = process = None
    code = 1
    temporary = tempfile.TemporaryDirectory(prefix="pianino-allocation-fixture-")
    try:
        try:
            job = OwnedJob()
            token = secrets.token_hex(16)
            with (args.output / "worker.stdout.raw").open("xb") as stdout, (args.output / "worker.stderr.raw").open("xb") as stderr:
                process = subprocess.Popen([sys.executable, "-u", "-B", str(Path(__file__).resolve()), "worker",
                    str(args.repo), str(args.output), args.commit, "--temporary", temporary.name, "--token", token],
                    stdin=subprocess.PIPE, stdout=stdout, stderr=stderr, close_fds=True)
                job.assign(process)
                report.update(worker_pid=process.pid, assigned_before_start=True, job_limit_flags=0x2000)
                process.stdin.write((json.dumps({"token": token, "supervisor_pid": os.getpid(), "job_assigned": True}) + "\n").encode())
                process.stdin.close()
                deadline = time.monotonic() + LIMIT_SECONDS
                while process.poll() is None:
                    protocol.require(time.monotonic() < deadline, "native calibration time bound")
                    protocol.require(all((args.output / name).stat().st_size <= LIMIT_BYTES
                                         for name in ("worker.stdout.raw", "worker.stderr.raw")), "worker log bound")
                    time.sleep(.1)
                code = process.returncode
                report.update(status="complete" if code == 0 else "unsupported", exit_code=code)
        except BaseException as error:
            report.update(status="unsupported", error=f"{type(error).__name__}: {error}"[:1024])
        finally:
            if job is not None:
                try:
                    job.close()
                    report["job_closed"] = True
                except BaseException as error:
                    report["cleanup_errors"].append("Job: " + str(error)[:256])
                    report["status"], code = "unsupported", 1
            if process is not None and process.poll() is None:
                try:
                    process.kill()
                    process.wait(timeout=15)
                except BaseException as error:
                    report["cleanup_errors"].append("worker: " + str(error)[:256])
                    report["status"], code = "unsupported", 1
    finally:
        # An EXE can remain briefly locked after the Job closes. Even a final
        # cleanup refusal must retain the original worker outcome and a receipt.
        try:
            report["temporary_cleanup"] = cleanup_temporary(temporary)
            report["temporary_payload_removed"] = report["temporary_cleanup"]["removed"]
            if not report["temporary_payload_removed"]:
                report["cleanup_errors"].append("temporary: " + str(report["temporary_cleanup"]["last_error"]))
                report["status"], code = "unsupported", 1
        except BaseException as error:
            report["temporary_payload_removed"] = False
            report["cleanup_errors"].append("temporary: " + str(error)[:256])
            report["status"], code = "unsupported", 1
        source.write(args.output / "supervisor.json", report)
    return code


def readback(args):
    bound = source.guard(args.repo, args.commit)
    def read(name):
        path = args.output / name
        source.record(path)
        return json.loads(path.read_text(encoding="utf-8"))
    report, supervisor = read("calibration.json"), read("supervisor.json")
    protocol.require(report["source"] == bound and supervisor["commit"] == args.commit,
                     "calibration source differs from exact published source")
    protocol.require(supervisor["status"] == "complete" and supervisor["exit_code"] == 0
                     and supervisor["assigned_before_start"] is True and supervisor["job_closed"] is True
                     and supervisor["job_limit_flags"] == 0x2000 and supervisor["temporary_payload_removed"] is True
                     and supervisor["cleanup_errors"] == [],
                     "owned calibration lifecycle incomplete")
    protocol.require(report["status"] == "calibrated" and report["cleanup_errors"] == []
                     and report["normal_detach"] is True and report["fixture_exit"] == 0
                     and report["held_threads_closed"] is True and report["hardware_slots"] == 4,
                     "native hardware calibration did not pass")
    protocol.require(all(report[key] is False for key in ("product_executed", "product_built", "strict_T34_accepted", "release_acceptance"))
                     and report["instrumented"] is True and supervisor["product_executed"] is False,
                     "calibration scope/acceptance claim differs")
    nonce, observed_ledger = report["nonce"], report["ledger"]
    protocol.require(report["process_creation_filetime"] == observed_ledger["process_creation_filetime"],
                     "queried process generation differs from retained ledger")
    ledger = Ledger(observed_ledger["pid"], observed_ledger["process_creation_filetime"], observed_ledger["owner_tid"])
    protocol.require(report["build"]["source"] == source.record(args.repo / "rust/progress/t34_allocation_time/native_helper.c"),
                     "compiled fixture source differs")
    legacy_frames = read("debugger/frames.json")
    protocol.require(legacy_frames["nonce"] == nonce and legacy_frames["pid"] == ledger.pid
                     and legacy_frames["image_sha256"] == report["build"]["executable"]["sha256"]
                     and legacy_frames["detached"] is True
                     and [row["phase"] for row in legacy_frames["frames"]] == ["attached", "detach"],
                     "original owned debugger/fixture binding differs")
    from protocol import parse_frame as original_parse_frame
    for frame in legacy_frames["frames"]:
        name = frame["file"]
        protocol.require(name == f'{frame["ordinal"]:02d}-{frame["phase"]}.raw', "legacy frame path")
        frame_raw = (args.output / "debugger" / name).read_bytes()
        protocol.require(dict(original_parse_frame(frame_raw, nonce, frame["ordinal"], frame["phase"], ledger.pid), file=name) == frame,
                         "original raw debugger frame differs")
    for name in ("cdb.stdout.raw", "cdb.log", "initial.cdb"):
        protocol.require(source.record(args.output / "debugger" / name) == legacy_frames["logs"][name],
                         "original debugger log digest differs")
    def raw(item):
        protocol.require(set(item) == {"file", "bytes", "sha256"}
                         and type(item["bytes"]) is int and 0 <= item["bytes"] <= LIMIT_BYTES
                         and type(item["sha256"]) is str and re.fullmatch(r"[0-9a-f]{64}", item["sha256"])
                         and re.fullmatch(r"[a-z0-9.-]{1,80}", item["file"]), "raw observation descriptor")
        path = args.output / item["file"]
        protocol.require(Path(item["file"]).name == item["file"] and source.record(path) == {k: item[k] for k in ("bytes", "sha256")},
                         "raw observation path/digest differs")
        return path.read_bytes()
    protocol.require(source.record(args.output / "fixture.jsonl") == report["fixture_transcript"], "fixture transcript digest")
    transcript = [json.loads(line) for line in (args.output / "fixture.jsonl").read_bytes().splitlines()]
    protocol.require(1 < len(transcript) <= 66 and transcript[0] == report["fixture_bootstrap"], "fixture transcript bootstrap")
    for index, row in enumerate(transcript[1:], 1):
        protocol.require(type(row["ordinal"]) is int and row["ordinal"] == index and row["ok"] is True,
                         "fixture transcript order")
    protocol.require(transcript[-1].get("quit") is True and report["threads"] == report["threads_before_close"]
                     and len(report["threads"]) == 2 and report["pending_observation"] is None,
                     "native thread/lifecycle closure incomplete")
    command_index = {}
    full_path = args.output / "debugger/cdb.stdout.raw"
    source.record(full_path)
    full_raw = full_path.read_bytes()
    protocol.require(1 <= len(report["commands"]) <= 256, "native command count bound")
    for index, command in enumerate(report["commands"], 1):
        protocol.require(type(command["ordinal"]) is int and command["ordinal"] == index, "native command order")
        commands, observed = raw(command["commands"]), raw(command["observed"])
        protocol.require(observed in full_raw, "command excerpt absent from original debugger stream")
        begin = protocol.tag(nonce, "BEGIN") + f" {index}"
        end = protocol.tag(nonce, "END") + f" {index}"
        protocol.require(commands.startswith((".echo " + begin + "\n").encode())
                         and commands.endswith((".echo " + end + "\n").encode()), "native command nonce/ordinal")
        protocol.command_frame(observed, nonce, index)
        command_index[index] = command
    def command_matches(item, body):
        protocol.require(command_index.get(item["ordinal"]) == item, "case command absent from full transcript")
        expected = (".echo " + protocol.tag(nonce, "BEGIN") + f' {item["ordinal"]}\n' + "\n".join(body)
                    + "\n.echo " + protocol.tag(nonce, "END") + f' {item["ordinal"]}\n').encode()
        protocol.require(raw(item["commands"]) == expected, "native hardware command differs")
    tracing = report["htrace_control"]
    protocol.require(set(tracing) == {"mode", "disabled", "restored", "reuse_effect_claimed"}
                     and tracing["mode"] == "disabled-during-hardware-calibration"
                     and tracing["reuse_effect_claimed"] is False, "controlled handle-tracing scope differs")
    command_matches(tracing["disabled"], ["!htrace -disable"])
    command_matches(tracing["restored"], ["!htrace -enable"])
    protocol.htrace_acknowledged(raw(tracing["disabled"]["observed"]), False)
    protocol.htrace_acknowledged(raw(tracing["restored"]["observed"]), True)
    protocol.require([item["ordinal"] for item in report["commands"] if b"!htrace" in raw(item["commands"])]
                     == [tracing["disabled"]["ordinal"], tracing["restored"]["ordinal"]],
                     "unexpected handle-tracing transition")
    used_fixture_rows = set()
    def fixture_present(row):
        protocol.require(type(row["ordinal"]) is int and 1 <= row["ordinal"] < len(transcript)
                         and transcript[row["ordinal"]] == row and row["ordinal"] not in used_fixture_rows,
                         "case fixture result absent/reused in actual transcript")
        used_fixture_rows.add(row["ordinal"])
    protocol.require(len(report["cases"]) >= 10 and [c["negative"] for c in report["cases"][:2]] == ["wrong-tid", "wrong-rsp"],
                     "native conditional-return controls absent")
    protocol.require(tracing["disabled"]["ordinal"] < report["foreign_arm"]["ordinal"]
                     < report["cases"][0]["arm_command"]["ordinal"], "handle-tracing disable order differs")
    operations = [case["operation"] for case in report["cases"]]
    protocol.require(operations[:8] == ["create", "create", "create_fail", "create", "duplicate", "close_duplicate", "close_source", "close_duplicate"]
                     and operations[8:] in [["create", "close"] * n for n in range(1, 9)], "native operation sequence differs")
    protocol.require([case["negative"] for case in report["cases"]] == ["wrong-tid", "wrong-rsp"] + [None] * (len(report["cases"]) - 2),
                     "native negative-control positions differ")
    actual_entry_lines = [line for line in Debugger.output_lines(full_raw) if line.startswith(protocol.tag(nonce, "ENTRY") + " ")]
    actual_return_lines = [line for line in Debugger.output_lines(full_raw) if line.startswith(protocol.tag(nonce, "RETURN") + " ")]
    require_entries, require_returns = [], []
    for ordinal, case in enumerate(report["cases"], 1):
        protocol.require(type(case["ordinal"]) is int and case["ordinal"] == ordinal, "native case order")
        protocol.require(tracing["disabled"]["ordinal"] < case["arm_command"]["ordinal"]
                         < case["stack_command"]["ordinal"] < case["return_arm_command"]["ordinal"]
                         < tracing["restored"]["ordinal"], "hardware case outside controlled trace window")
        entry_raw = raw(case["entry"])
        protocol.require(entry_raw in full_raw, "entry excerpt absent from original debugger stream")
        entered = protocol.parse_entry(entry_raw, nonce, ledger.pid)
        require_entries.extend(line for line in Debugger.output_lines(entry_raw) if line.startswith(protocol.tag(nonce, "ENTRY") + " "))
        live = protocol.parse_stack(raw(case["stack_command"]["observed"]), nonce, entered)
        command_matches(case["arm_command"], protocol.arm_commands(nonce, ledger.owner_tid, sorted(ledger.active)))
        command_matches(case["stack_command"], protocol.stack_commands(nonce))
        override = {"guard_tid": report["fixture_bootstrap"]["foreign_tid"]} if case["negative"] == "wrong-tid" else \
                   {"guard_rsp": entered["rsp"] + 16} if case["negative"] == "wrong-rsp" else {}
        command_matches(case["return_arm_command"], [protocol.return_command(nonce, entered, **override), "bl"])
        fixture_present(case["fixture"])
        protocol.require(case["fixture"]["op"] == case["operation"], "case operation/fixture differs")
        if entered["api"] == "NtCreateEvent":
            protocol.require(live["observed_frames"] > 14, "deeper actual unwind absent")
        if case["negative"] is not None:
            protocol.require(not any(line.startswith(protocol.tag(nonce, "RETURN") + " ")
                                     for line in Debugger.output_lines(raw(case["return_absence"]))),
                             "negative conditional return was observed")
            fixture_present(case["fixture_cleanup"])
            protocol.require(case["fixture"]["status"] == 0 and case["fixture"]["handle"] > 0
                             and case["fixture_cleanup"]["op"] == "close" and case["fixture_cleanup"]["status"] == 0
                             and case["fixture_cleanup"]["handle"] == case["fixture"]["handle"], "negative native call/cleanup differs")
            continue
        return_raw = raw(case["return"])
        protocol.require(return_raw in full_raw, "return excerpt absent from original debugger stream")
        returned = protocol.parse_return(return_raw, nonce, entered)
        require_returns.extend(line for line in Debugger.output_lines(return_raw) if line.startswith(protocol.tag(nonce, "RETURN") + " "))
        ledger.begin(entered, live if entered["api"] == "NtCreateEvent" else None)
        ledger.finish(returned)
        validate_fixture(case["fixture"], entered, returned)
    protocol.require(ledger.complete() == observed_ledger and not ledger.active, "detached generation replay differs")
    protocol.require(actual_entry_lines == require_entries and actual_return_lines == require_returns,
                     "raw debugger call count/order differs from complete ledger")
    handles = [row["handle"] for row in ledger.generations]
    protocol.require(len(set(handles)) < len(handles), "actual repeated handle slot absent")
    command_matches(report["foreign_arm"], protocol.arm_commands(nonce, ledger.owner_tid, []))
    foreign = raw(report["foreign"]["raw"])
    fixture_present(report["foreign"]["fixture"])
    protocol.require(used_fixture_rows == set(range(1, len(transcript) - 1)), "fixture calls omitted from readback")
    protocol.require(report["foreign"]["fixture"]["tid"] == report["fixture_bootstrap"]["foreign_tid"]
                     and report["foreign"]["fixture"]["tid"] != ledger.owner_tid
                     and report["foreign"]["fixture"]["status"] == 0, "foreign-thread control differs")
    protocol.require(not any(line.startswith(protocol.tag(nonce, "ENTRY") + " ")
                             for line in Debugger.output_lines(foreign)), "foreign-thread call was captured")
    protocol.require(foreign in full_raw, "foreign-thread excerpt absent from original debugger stream")
    result = {"schema": "pianino.t34-allocation-time.readback.v1", "status": "verified-native-calibration",
              "commit": args.commit, "cases": len(report["cases"]), "generations": len(ledger.generations),
              "native_observer_qualification_only": True, "product_executed": False,
              "strict_T34_accepted": False, "release_acceptance": False,
              "calibration": source.record(args.output / "calibration.json"),
              "supervisor": source.record(args.output / "supervisor.json")}
    inventory, total = [], 0
    for path in sorted(args.output.rglob("*")):
        protocol.require(not path.is_symlink() and not getattr(path.stat(), "st_file_attributes", 0) & 0x400,
                         "linked/reparse calibration artifact")
        if path.is_dir():
            continue
        record = source.record(path)
        total += record["bytes"]
        protocol.require(path.suffix.casefold() in (".json", ".jsonl", ".raw", ".log", ".cdb")
                         and len(inventory) < 512 and total <= 256 << 20, "calibration artifact type/count/bytes")
        with path.open("rb") as stream:
            header = stream.read(32)
        protocol.require(not header.startswith((b"MZ", b"MDMP", b"Microsoft C/C++ MSF", b"Microsoft C/C++ program database")),
                         "calibration image/PDB/dump payload refused")
        inventory.append({"file": path.relative_to(args.output).as_posix(), **record})
    result["inventory"] = inventory
    source.write(args.receipt, result)
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("run", "worker", "readback"))
    parser.add_argument("repo", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--temporary", type=Path)
    parser.add_argument("--token")
    parser.add_argument("--receipt", type=Path)
    args = parser.parse_args()
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    raise SystemExit({"run": run, "worker": worker, "readback": readback}[args.mode](args))


if __name__ == "__main__":
    main()
