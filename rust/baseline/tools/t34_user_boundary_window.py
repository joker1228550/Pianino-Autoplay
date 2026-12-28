#!/usr/bin/env python3
"""Observe a bounded aggregate UIA-client boundary in the original T34 cycles."""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import secrets
import subprocess
import threading
import time

from diagnostic_close_cycles import Cycles
from portable_mixed_soak import Resources
from t34_user_boundary_inputs import verify_origin
from t34_user_boundary_receipt import FALSE_FLAGS, PHASES, SCHEMA, commands, source_binding
from t34_user_entries_window import entry_commands
from t34_user_observer import (Debugger, Job, Owned, api, debugger, environment,
    record, write_json)
from t34_user_receipt import lines, prefix, require


class StudioDebugger(Debugger):
    """Same retained pipe/process owner, with explicit Studio module inventories."""
    def __init__(self, path, owned, output, report, job):
        self.owned, self.output, self.report = owned, output, report
        self.nonce = report["nonce"]
        self.buffer, self.condition = bytearray(), threading.Condition()
        self.error, self.eof, self.running, self.closed = None, False, False, False
        self.ordinal, self.process, self.thread = 0, None, None
        (output / "symbols").mkdir()
        command = self.command_bytes("attach", commands(self.nonce)[0][1])
        path_command = output / "01-attach.cdb"; path_command.write_bytes(command)
        try:
            self.process = subprocess.Popen([str(path), "-p", str(owned.process.pid), "-G", "-noshell",
                "-y", str(output / "symbols"), "-cf", str(path_command)], stdin=subprocess.PIPE,
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=environment(), creationflags=subprocess.CREATE_NO_WINDOW)
            job.attach(self.process)
            self.thread = threading.Thread(target=self.read, name="studio-user-entry-reader", daemon=True)
            self.thread.start()
            raw, span = self.collect(0, prefix(self.nonce, "END") + " 1", 45)
            self.save_capture("attach", path_command, raw, span)
            require(owned.debugged(), "Studio entry debugger did not attach to retained process")
        except BaseException:
            self.abort(); raise

    def finish(self):
        self.checkpoint("detach", commands(self.nonce)[2][1])
        # A final automatic entry may already be in the pipe when the owned
        # debug break is requested. Keep those bytes in complete stdout and
        # give the terminal command frame its own exact nonoverlapping span.
        capture = self.report["captures"][-1]
        path = self.output / capture["reply"]["file"]; raw = path.read_bytes()
        marker = prefix(self.nonce, "BEGIN") + f" {self.ordinal}"
        start = 0
        for physical in raw.splitlines(keepends=True):
            if lines(physical) == [marker]: break
            start += len(physical)
        require(start < len(raw), "Studio terminal command boundary absent")
        path.write_bytes(raw[start:]); capture["reply"] = record(path); capture["span"][0] += start
        self.write(b"qd\n")
        code = self.process.wait(timeout=15); self.thread.join(timeout=3)
        require(code == 0 and not self.thread.is_alive() and self.error is None, "Studio debugger detach/drain failed")
        require(not self.owned.debugged(), "Studio debugger remained attached")
        self.closed = True
        return code


def birth_now(owned):
    owned.live()
    birth, ended, kernel, user = (W.FILETIME() for _ in range(4))
    method = api(owned.kernel, "GetProcessTimes", W.BOOL, W.HANDLE, *([C.POINTER(W.FILETIME)] * 4))
    require(method(owned.handle, C.byref(birth), C.byref(ended), C.byref(kernel), C.byref(user)), "retained Studio creation time unavailable")
    return birth.dwLowDateTime | birth.dwHighDateTime << 32


class BoundaryCycles(Cycles):
    def __init__(self, *args):
        self.entry_owned = self.entry_controller = self.entry_job = self.entry_resources = None
        self.entry_aborted = False
        super().__init__(*args)
        # No count, deadline, settling, command or acceptance override.
        require(self.count == 50 and not self.steady, "boundary capture requires original short scenario")
        self.entry_output = self.output / "user-entry-window"; self.entry_output.mkdir()
        self.entry_report = dict(schema=SCHEMA, commit=self.evidence["commit"], nonce=secrets.token_hex(16),
            capture_completed=False, studio_executed=False, cleanup_errors=[], captures=[], samples=[],
            capture_kind="continuous-hardware-api-entries", **dict.fromkeys(FALSE_FLAGS, False))
        self.entry_report["source_files"] = source_binding(self.evidence["commit"])
        self.entry_report["binary_origin"] = verify_origin(self.output.parent.parent, self.evidence["commit"])

    def direct_sample(self):
        self.entry_owned.live()
        sample = self.entry_resources.sample()
        return dict(pid=self.entry_owned.process.pid, created_filetime=birth_now(self.entry_owned),
                    at_ns=time.perf_counter_ns(), resources=sample)

    def observe_resources(self, phase, index, sample):
        if (phase, index) not in PHASES: return
        report = self.entry_report
        require((phase, index) == PHASES[len(report["samples"])], "Studio entry boundary phase order changed")
        if phase == "before_exit":
            require(self.entry_controller is None, "Studio entry capture already active")
            self.entry_owned = Owned(self.host.process, self.exe)
            self.entry_resources = Resources(self.entry_owned.handle)
            self.entry_job = Job(); self.entry_job.attach(self.host.process)
            pid = W.DWORD(); main_tid = int(self.ui.pid(self.host.main, C.byref(pid)))
            require(pid.value == self.host.process.pid and main_tid > 0, "Studio actual main thread/process differs")
            report["process"] = dict(pid=self.host.process.pid, hwnd=int(self.host.main), main_tid=main_tid,
                created_filetime=self.entry_owned.birth, image_sha256=self.entry_owned.image_sha256,
                debugger_detached=False)
            report["studio_executed"] = True
        direct = self.direct_sample()
        report["samples"].append(dict(phase=phase, index=index, pid=self.host.process.pid,
            at_ns=direct["at_ns"], strict_sample=sample.copy(), direct_sample=direct["resources"]))
        if phase == "before_exit":
            cdb, report["debugger"] = debugger(self.entry_output)
            self.entry_controller = StudioDebugger(cdb, self.entry_owned, self.entry_output, report, self.entry_job)
            self.entry_controller.checkpoint("continuous-arm", entry_commands(report["nonce"]))
            self.entry_controller.resume()
            report["armed_resource_baseline"] = self.direct_sample()
        elif phase == "cycle":
            report["debugger_exit_code"] = self.entry_controller.finish()
            report["process"]["debugger_detached"] = True
            report["process"]["created_filetime_after_capture"] = birth_now(self.entry_owned)
            report["detached_resources"] = self.direct_sample()

    def cycles(self):
        try:
            return super().cycles()
        except BaseException:
            # Release pending debug-event ownership before the ordinary UIA
            # client/process cleanup can wait for a paused target to exit.
            if self.entry_controller is not None and not self.entry_controller.closed:
                try: self.entry_controller.abort(); self.entry_aborted = True
                except BaseException as error: self.entry_report["cleanup_errors"].append("abort: " + str(error))
            raise

    def run_cycles(self):
        try:
            # A completed strict resource refusal still propagates as failure.
            return super().run_cycles()
        finally:
            report, controller = self.entry_report, self.entry_controller
            if controller is not None and not controller.closed and not self.entry_aborted:
                try: controller.abort()
                except BaseException as error: report["cleanup_errors"].append("debugger: " + str(error))
            if self.host is not None and "process" in report:
                report["process"]["exit_code"] = self.host.process.poll()
            if self.entry_owned is not None: self.entry_owned.close()
            if self.entry_job is not None:
                try: self.entry_job.close(); report["job_closed"] = True
                except BaseException as error: report["cleanup_errors"].append("job: " + str(error))
            report["capture_completed"] = bool(controller is not None and controller.closed
                and len(report["samples"]) == 4 and report.get("process", {}).get("exit_code") == 0
                and not report["cleanup_errors"])
            report["supporting_files"] = [record(self.entry_output / name) for name in
                ("debugger-version.txt", "cdb.stdout.raw", "cdb.commands.jsonl") if (self.entry_output / name).is_file()]
            if not report["capture_completed"]:
                report["failure"] = self.evidence.get("error", "aggregate capture incomplete")
            write_json(self.entry_output / "check.json", report)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"): parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(BoundaryCycles(args.exe, args.bank, args.output, args.commit).run_cycles(), sort_keys=True))
