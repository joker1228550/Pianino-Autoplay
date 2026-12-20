"""Owned unnamed event handles for the bounded native Grant scheduling proof.

No application message, packet or private Studio state is injected here. The
test-only Setup receives exactly these two events through its explicit handle
list. DuplicateHandle + CompareObjectHandles bind both inherited objects back
to this controller before and during the actual hold.
"""
import secrets
import subprocess
import time

import rust_owner_return_receipt as proof


class Schedule:
    def __init__(self, owner):
        self.owner, self.win, self.ui = owner, owner.win, owner.ui
        C, W = self.win.C, self.win.W
        self.create = self.win.api("CreateEventW", W.HANDLE, C.c_void_p, W.BOOL, W.BOOL, W.LPCWSTR, dll=self.ui.kernel)
        self.flags = self.win.api("SetHandleInformation", W.BOOL, W.HANDLE, W.DWORD, W.DWORD, dll=self.ui.kernel)
        self.read_flags = self.win.api("GetHandleInformation", W.BOOL, W.HANDLE, C.POINTER(W.DWORD), dll=self.ui.kernel)
        self.wait = self.win.api("WaitForSingleObject", W.DWORD, W.HANDLE, W.DWORD, dll=self.ui.kernel)
        self.set = self.win.api("SetEvent", W.BOOL, W.HANDLE, dll=self.ui.kernel)
        self.close = self.win.api("CloseHandle", W.BOOL, W.HANDLE, dll=self.ui.kernel)
        self.current = self.win.api("GetCurrentProcess", W.HANDLE, dll=self.ui.kernel)
        self.duplicate = self.win.api("DuplicateHandle", W.BOOL, W.HANDLE, W.HANDLE, W.HANDLE,
            C.POINTER(W.HANDLE), W.DWORD, W.BOOL, W.DWORD, dll=self.ui.kernel)
        kernelbase = C.WinDLL("kernelbase", use_last_error=True)
        self.compare = self.win.api("CompareObjectHandles", W.BOOL, W.HANDLE, W.HANDLE, dll=kernelbase)
        self.handles, self.process, self.start = {}, None, None
        self.record = dict(generation=secrets.token_hex(16), budget_ms=2000, unnamed=True,
            manual_reset=True, initial_signalled=False, explicit_handle_list=True,
            inherited_by_studio=False, handles={}, bindings=[], events=[], closed=False)
        owner.record["schedule"] = self.record
        try:
            for name in ("held", "release"):
                handle = self.create(None, True, False, None)
                proof.require(handle, "create an owned unnamed scheduling event")
                self.handles[name] = int(handle)
                proof.require(self.wait(handle, 0) == 258, "fresh unnamed scheduling event")
            proof.require(not self.compare(*self.handles.values()), "two event handles alias the same object")
            self.record["handles"] = dict(self.handles)
        except BaseException:
            self.cleanup()
            raise

    def spawn(self, args, environment):
        info = subprocess.STARTUPINFO()
        info.lpAttributeList = dict(handle_list=list(self.handles.values()))
        try:
            for handle in self.handles.values():
                proof.require(self.flags(handle, 1, 1), "make only the owned event inheritable for Setup")
            self.process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL, env=environment, startupinfo=info, close_fds=True)
        finally:
            for handle in self.handles.values():
                proof.require(self.flags(handle, 1, 0), "restore controller event inheritance flags")
        return self.process

    def bind(self, stage):
        C, W = self.win.C, self.win.W
        proof.require(self.process is not None and self.process.poll() is None, "same retained live Setup process")
        process_handle = int(self.process._handle)
        proof.exact(self.ui.process_id(process_handle), self.process.pid, "event source is the actual spawned Setup")
        rows = []
        for name, handle in self.handles.items():
            copied, flags = W.HANDLE(), W.DWORD()
            proof.require(self.duplicate(process_handle, handle, self.current(), C.byref(copied), 0, False, 2),
                          "duplicate only the inherited event from the exact owned Setup")
            try:
                same = bool(self.compare(handle, copied))
                other = bool(self.compare(self.handles["release" if name == "held" else "held"], copied))
                proof.require(same and not other, "inherited event changed or event roles were swapped")
                proof.require(self.read_flags(copied, C.byref(flags)) and flags.value & 1 == 0,
                              "compared event duplicate must not be inheritable")
                rows.append(dict(name=name, controller_handle=handle, setup_handle=handle,
                    same_object=same, other_event_same_object=other, duplicate_inheritable=False))
            finally:
                proof.require(self.close(copied), "close the temporary owned event duplicate")
        self.record["bindings"].append(dict(stage=stage, setup_pid=self.process.pid, events=rows))

    def begin(self):
        proof.require(self.start is None and self.wait(self.handles["held"], 0) == 258
                      and self.wait(self.handles["release"], 0) == 258, "single fresh scheduling attempt")
        self.start = time.monotonic_ns()
        self.event("begin-request")

    def elapsed_us(self):
        proof.require(self.start is not None, "schedule has not begun")
        return (time.monotonic_ns() - self.start) // 1000

    def event(self, stage):
        self.record["events"].append(dict(stage=stage, elapsed_us=self.elapsed_us()))

    def bounded(self):
        self.owner.owned()
        proof.require(self.process.poll() is None and self.elapsed_us() < 2_000_000,
                      "two-second schedule expired; no late release or retry")

    def await_held(self):
        while True:
            self.bounded()
            status = self.wait(self.handles["held"], 0)
            proof.require(status in (0, 258), "held event wait failed")
            if status == 0:
                proof.require(self.wait(self.handles["release"], 0) == 258, "Grant released before page close")
                self.bind("held")
                self.event("held-observed")
                return
            time.sleep(.005)

    def closed(self):
        self.bounded()
        proof.require(self.wait(self.handles["release"], 0) == 258, "release already signalled")
        self.event("page-destroyed")

    def release(self):
        self.bounded()
        proof.exact(self.record["events"][-1]["stage"], "page-destroyed", "release requires actual page destruction")
        proof.require(self.wait(self.handles["release"], 0) == 258 and self.set(self.handles["release"]),
                      "signal the one owned release event once")
        self.event("release-signalled")

    def cleanup(self):
        for name, handle in list(self.handles.items()):
            proof.require(self.close(handle), "close retained scheduling event " + name)
            del self.handles[name]
        self.record["closed"] = True


def wizard_type(base, owner, schedule):
    class ScheduledWizard(base):
        def __init__(self, executable, environment, root=None):
            win = owner.win
            proof.require(root is not None and win.set_dpi(win.C.c_void_p(-4)), "owned physical Setup coordinates")
            self.executable, self.hwnd, self.clicks = executable.resolve(), None, 0
            args = [str(self.executable), "--root", str(root), "--owner-grant-events",
                    str(schedule.handles["held"]), str(schedule.handles["release"]), schedule.record["generation"]]
            self.process = schedule.spawn(args, environment)
            self.wait(self.locate, "ordinary scheduled Setup window")
            schedule.bind("initial")
    return ScheduledWizard
