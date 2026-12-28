"""Explicit native trace around the original, unmodified 50-cycle T34 route."""
import argparse
from contextlib import contextmanager
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path

from diagnostic_close_cycles import Cycles
from diagnostic_uia_trace_receipt import CONTROLLER_SCHEMA, digest, require, source_rows
import recognition_window as native


@contextmanager
def trace_environment(path, *, enabled=True):
    values = {"PN_T34_UIA_TRACE": "1" if enabled else None,
              "PN_T34_UIA_TRACE_FILE": str(path) if enabled else None}
    old = {name: os.environ.get(name) for name in values}
    try:
        for name, value in values.items():
            if value is None:
                os.environ.pop(name, None)
            else:
                os.environ[name] = value
        yield
    finally:
        for name, value in old.items():
            if value is None:
                os.environ.pop(name, None)
            else:
                os.environ[name] = value


class TraceCycles(Cycles):
    def __init__(self, *args):
        super().__init__(*args, steady=False)
        self.trace_path = self.output / "uia-native-trace.jsonl"
        require(not self.trace_path.exists(), "native trace destination must be new")
        self.trace_sources = source_rows(self.evidence["commit"])
        self.trace_phases, self.trace_actions, self.trace_process = [], [], None
        self.k32 = C.WinDLL("kernel32", use_last_error=True)
        self.counter = self.k32.QueryPerformanceCounter
        self.counter.argtypes, self.counter.restype = [C.POINTER(C.c_longlong)], W.BOOL
        self.frequency = self.k32.QueryPerformanceFrequency
        self.frequency.argtypes, self.frequency.restype = [C.POINTER(C.c_longlong)], W.BOOL
        value = C.c_longlong()
        require(self.frequency(C.byref(value)) and value.value > 0, "native QPC frequency unavailable")
        self.qpc_frequency = value.value

    def qpc(self):
        value = C.c_longlong()
        require(self.counter(C.byref(value)) and value.value > 0, "native QPC unavailable")
        return value.value

    def target_identity(self):
        process_times, thread_times = self.k32.GetProcessTimes, self.k32.GetThreadTimes
        for fn in (process_times, thread_times):
            fn.argtypes = [W.HANDLE] + [C.POINTER(W.FILETIME)] * 4
            fn.restype = W.BOOL
        open_thread, close = self.k32.OpenThread, self.k32.CloseHandle
        open_thread.argtypes, open_thread.restype = [W.DWORD, W.BOOL, W.DWORD], W.HANDLE
        close.argtypes, close.restype = [W.HANDLE], W.BOOL
        thread_pid = self.k32.GetProcessIdOfThread
        thread_pid.argtypes, thread_pid.restype = [W.HANDLE], W.DWORD
        def birth(fn, handle):
            values = [W.FILETIME() for _ in range(4)]
            require(fn(handle, *[C.byref(value) for value in values]), "target generation query failed")
            return values[0].dwLowDateTime | values[0].dwHighDateTime << 32
        pid = W.DWORD()
        tid = self.ui.pid(self.host.main, C.byref(pid))
        require(tid and pid.value == self.host.process.pid, "trace owner HWND identity")
        created = birth(process_times, self.handle)
        handle = open_thread(0x0800, False, tid)
        require(handle, "owned UI thread identity handle unavailable")
        try:
            require(thread_pid(handle) == pid.value, "owner TID changed process")
            thread_created = birth(thread_times, handle)
        finally:
            require(close(handle), "owner identity handle did not close")
        require(created > 0 and thread_created >= created, "owner generation invalid")
        return dict(pid=pid.value, created_filetime=created, owner_tid=tid,
                    owner_created_filetime=thread_created, opened_threads=1, closed_threads=1)

    def launch(self):
        # Scope opt-in only to the source Studio creation. UIA clients retain
        # their original environment; no source driver route is replaced.
        original = native.HostedWindow
        launches = 0
        def hosted(*args, **kwargs):
            nonlocal launches
            launches += 1
            require(launches == 1, "trace attempted a second source process")
            with trace_environment(self.trace_path):
                return original(*args, **kwargs)
        native.HostedWindow = hosted
        try:
            super().launch()
        finally:
            native.HostedWindow = original
        require(launches == 1, "trace source launch not observed")
        self.trace_process = self.target_identity()

    def observe_resources(self, phase, index, sample):
        # This unchanged driver's hook follows counter acquisition. These
        # clocks locate the phase hook, not the earlier resource query itself.
        before = self.qpc()
        absent = not self.trace_path.exists()
        self.trace_phases.append(dict(phase=phase, index=index, before_qpc=before,
            after_qpc=self.qpc(), resources=sample, trace_absent=absent))
        require(absent, "source trace performed disk output during the workload")

    def call(self, label, operation, **args):
        before, succeeded = self.qpc(), False
        try:
            result = super().call(label, operation, **args)
            succeeded = True
            return result
        finally:
            self.trace_actions.append(dict(label=label, operation=operation, before_qpc=before,
                after_qpc=self.qpc(), succeeded=succeeded))

    def run_cycles(self):
        try:
            # Count50, timeout180s, all actions, owner guards, resource medians,
            # clean exit and the original strict refusal propagate unchanged.
            return super().run_cycles()
        finally:
            def row(path):
                raw = path.read_bytes()
                return dict(file=path.name, bytes=len(raw), sha256=digest(raw))
            exit_code = self.host.process.poll() if self.host is not None else None
            receipt = dict(schema=CONTROLLER_SCHEMA, commit=self.evidence["commit"],
                source_files=self.trace_sources, exe_sha256=self.evidence["exe_sha256"],
                process=self.trace_process, qpc_frequency=self.qpc_frequency,
                phases=self.trace_phases, actions=self.trace_actions,
                trace_file_absent_at_each_phase=bool(self.trace_phases) and all(p["trace_absent"] for p in self.trace_phases),
                source_process_exit=exit_code,
                trace_observed_after_process_exit=exit_code == 0 and self.trace_path.is_file(),
                trace=row(self.trace_path) if exit_code == 0 and self.trace_path.is_file() else None,
                cycles=row(self.output / "cycles.json") if (self.output / "cycles.json").is_file() else None,
                strict_t34_accepted=False, root_cause_proven=False, physical_acceptance=False)
            (self.output / "uia-trace-controller.json").write_text(
                json.dumps(receipt, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def disabled_control(exe, bank, output, commit, mode):
    """Actual ordinary-home controls for each independently disabled gate."""
    exe, bank = (Path(p).resolve(strict=True) for p in (exe, bank))
    output = Path(output).resolve()
    output.mkdir()
    require(mode in ("feature-off", "env-off"), "unknown trace disabled control")
    profile, trace = output / "profile", output / "uia-native-trace.jsonl"
    profile.mkdir()
    result = dict(schema="pianino.c33.uia-trace-disabled.v1", commit=commit,
        mode=mode, exe_sha256=digest(exe.read_bytes()), bank_sha256=digest(bank.read_bytes()),
        source_files=source_rows(commit), passed=False, owner_hwnd=0, pid=0,
        env_enabled=mode == "feature-off", trace_absent_while_running=False,
        trace_absent_after_exit=False, exit_code=None, cleanup_errors=[],
        strict_t34_accepted=False, root_cause_proven=False, physical_acceptance=False)
    host = None
    try:
        with trace_environment(trace, enabled=mode == "feature-off"):
            host = native.HostedWindow(exe, bank, profile, open_queue=False)
        result.update(owner_hwnd=int(host.main), pid=host.process.pid,
                      trace_absent_while_running=not trace.exists())
        require(result["trace_absent_while_running"], "disabled trace emitted during ordinary home")
        host.close()
        result.update(exit_code=host.process.poll(), trace_absent_after_exit=not trace.exists())
        require(result["exit_code"] == 0 and result["trace_absent_after_exit"],
                "disabled trace emitted on ordinary home cleanup")
        result["passed"] = True
        return result
    finally:
        if host is not None and host.process.poll() is None:
            try:
                host.close()
            except BaseException as error:
                result["cleanup_errors"].append(str(error))
                host.abort()
        (output / "disabled-control.json").write_text(
            json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="mode", required=True)
    studio = sub.add_parser("studio")
    disabled = sub.add_parser("disabled")
    for child in (studio, disabled):
        for name in ("exe", "bank", "output", "commit"):
            child.add_argument(name)
    disabled.add_argument("control", choices=("feature-off", "env-off"))
    args = parser.parse_args()
    result = (TraceCycles(args.exe, args.bank, args.output, args.commit).run_cycles() if args.mode == "studio"
              else disabled_control(args.exe, args.bank, args.output, args.commit, args.control))
    print(json.dumps(result, sort_keys=True))
