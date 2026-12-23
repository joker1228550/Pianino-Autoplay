#!/usr/bin/env python3
"""Calibrated debugger attribution on an already tested Portable.
No arbitrary target PID, game, physical input, handle closure or memory dump.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

from diagnostic_handle_trace_receipt import analyze, require, LIMIT, position
from dettato_eval import digest
from portable_stock import stage_portable
from diagnostic_route_attribution_window import Route
from diagnostic_route_attribution import verify

PRODUCT = "8a33e44162e2a12969042a31ab4cef96fb4b3a58"
PORTABLE = "831597c07d227f809587d62b29f9095396b0ea7e60c0711b3b4a69c2ee728651"

kernel = C.WinDLL("kernel32", use_last_error=True)
def api(name, result, *args):
    f = getattr(kernel, name)
    f.restype, f.argtypes = result, args
    return f

open_process = api("OpenProcess", W.HANDLE, W.DWORD,W.BOOL,W.DWORD)
close_handle = api("CloseHandle", W.BOOL, W.HANDLE)
get_pid = api("GetProcessId", W.DWORD,W.HANDLE)
debugger_present = api("CheckRemoteDebuggerPresent", W.BOOL,W.HANDLE,C.POINTER(W.BOOL))
debug_break = api("DebugBreakProcess", W.BOOL,W.HANDLE)


def wait(test, why, seconds=60):
    deadline=time.monotonic()+seconds
    while time.monotonic()<deadline:
        value=test()
        if value:
            return value
        time.sleep(.05)
    raise ValueError("bounded debugger timeout: "+why)


def cdb_path():
    sdk = Path(os.environ.get("ProgramFiles(x86)",r"C:\Program Files (x86)"))
    paths=[sdk/"Windows Kits/10/Debuggers/x64/cdb.exe"]
    found=shutil.which("cdb.exe")
    if found:
        paths.append(Path(found))
    for path in paths:
        if path.is_file():
            return path.resolve(strict=True)
    raise ValueError("Windows SDK x64 CDB is unavailable; do not substitute a mock trace")


class Trace:
    def __init__(self, cdb, child, output):
        self.child=child
        self.output=output
        self.process=None
        self.handle=None
        self.log=None
        require(child.poll() is None and child.pid>0,"trace target is not the owned live child")
        self.path=output/"debugger.log"
        symbols=output/"symbols"
        symbols.mkdir()
        self.handle=open_process(0x0010043a,False,child.pid)
        try:
            require(self.handle and get_pid(self.handle)==child.pid,"owned trace process identity")
            self.log=self.path.open("xb")
            env=dict(os.environ)
            for key in ("_NT_SYMBOL_PATH","_NT_ALT_SYMBOL_PATH","_NT_DEBUGGER_EXTENSION_PATH"):
                env.pop(key,None)
            commands=("!htrace -enable 0x10000; .echo PN_TRACE_BASE_EVENTS_BEGIN; "
                      "!handle 0 1 Event; .echo PN_TRACE_BASE_EVENTS_END; "
                      "!htrace -snapshot; .echo PN_TRACE_ARMED; g")
            self.process=subprocess.Popen([str(cdb),"-p",str(child.pid),"-pd","-y",str(symbols),
                                           "-c",commands],stdin=subprocess.PIPE,stdout=self.log,
                                          stderr=subprocess.STDOUT,env=env)
            self.marker("PN_TRACE_ARMED")
            flag=W.BOOL()
            require(debugger_present(self.handle,C.byref(flag)) and flag.value,
                    "actual debugger did not attach")
        except BaseException:
            self.abort()
            raise

    def marker(self, name):
        def seen():
            require(self.child.poll() is None,"trace target exited")
            if self.path.exists():
                require(self.path.stat().st_size<=LIMIT,"debugger output bound")
                text=self.path.read_bytes().decode("utf-8",errors="replace")
                try:
                    position(text,name)
                    return True
                except ValueError:
                    pass
            require(self.process.poll() is None,"debugger exited before "+name)
            return False
        wait(seen,name)

    def finish(self):
        require(self.child.poll() is None and get_pid(self.handle)==self.child.pid
                and self.process.poll() is None,"debugger/owned process identity changed")
        flag=W.BOOL()
        require(debugger_present(self.handle,C.byref(flag)) and flag.value,
                "refuse a breakpoint without an attached debugger")
        require(debug_break(self.handle),"cannot interrupt the owned diagnostic child")
        commands=(".echo PN_TRACE_FINAL_EVENTS_BEGIN; !handle 0 1 Event; "
                  ".echo PN_TRACE_FINAL_EVENTS_END; .echo PN_TRACE_DIFF_BEGIN; "
                  "!htrace -diff; .echo PN_TRACE_DIFF_END; !htrace -disable; "
                  ".echo PN_TRACE_DONE; qd\n")
        self.process.stdin.write(commands.encode("ascii"))
        self.process.stdin.flush()
        require(self.process.wait(timeout=90)==0,"debugger did not detach cleanly")
        require(self.child.poll() is None,"debugger terminated its target")
        flag=W.BOOL()
        require(debugger_present(self.handle,C.byref(flag)) and not flag.value,
                "debugger did not detach")
        self.log.close()
        row, initial, final, traces=analyze(self.path.read_bytes())
        row["log_sha256"]=digest(self.path)
        close_handle(self.handle)
        self.handle=None
        return row,initial,final,traces

    def abort(self):
        if self.process is not None and self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=10)
        if self.log is not None and not self.log.closed:
            self.log.close()
        if self.handle:
            close_handle(self.handle)
            self.handle=None


def calibration(cdb, folder):
    folder.mkdir()
    program=("import ctypes as C,sys,json\n"
             "k=C.WinDLL('kernel32',use_last_error=True)\n"
             "create=k.CreateEventW;create.restype=C.c_void_p\n"
             "create.argtypes=[C.c_void_p,C.c_int,C.c_int,C.c_void_p]\n"
             "close=k.CloseHandle;close.argtypes=[C.c_void_p];close.restype=C.c_int\n"
             "print('READY',flush=True);assert sys.stdin.readline().strip()=='make'\n"
             "a=create(None,0,0,None);b=create(None,0,0,None);assert a and b and a!=b\n"
             "assert close(b);print(json.dumps([a,b]),flush=True)\n"
             "assert sys.stdin.readline().strip()=='finish';assert close(a)\n")
    trace=None
    path=folder/"control.log"
    with path.open("xb") as out:
        child=subprocess.Popen([sys.executable,"-u","-c",program],stdin=subprocess.PIPE,
                               stdout=out,stderr=subprocess.STDOUT)
        try:
            wait(lambda: b"READY" in path.read_bytes(), "calibration child ready")
            trace=Trace(cdb,child,folder)
            child.stdin.write(b"make\n");child.stdin.flush()
            def handles():
                for line in path.read_bytes().splitlines():
                    if line.startswith(b"["):
                        return json.loads(line)
                return None
            retained,closed=wait(handles,"actual Event create/close")
            row,initial,final,traces=trace.finish()
            require(retained not in initial and retained in final and retained in traces
                    and closed not in final and traces[retained],
                    "calibration did not prove actual retained Event allocation stack")
            child.stdin.write(b"finish\n");child.stdin.flush()
            require(child.wait(timeout=10)==0,"calibration child exit")
            row.update(calibrated=True, retained_event_traced=True, closed_event_absent=True)
            return row
        finally:
            if trace:
                trace.abort()
            if child.poll() is None:
                child.kill();child.wait(timeout=10)


class TracedRoute(Route):
    def __init__(self,*args,cdb,**kwargs):
        super().__init__(*args,**kwargs)
        self.cdb=cdb
        self.trace=None
        self.attribution=None

    def bounded(self):
        require(time.monotonic()-self.started<420,"traced route deadline")

    def open_owner(self):
        super().open_owner()
        self.trace=Trace(self.cdb,self.host.process,self.output)
        original=self.client.finish if self.client else self.host.close
        def finish():
            row,_,_,_=self.trace.finish()
            self.attribution=row
            original()
        if self.client:
            self.client.finish=finish
        else:
            self.host.close=finish

    def run_traced(self):
        try:
            self.run_route()
            require(self.attribution is not None,"missing actual trace")
            route=verify(self.output,PRODUCT,self.exe,self.arm,self.round_index)
            return dict(arm=self.arm, pid=route["pid"], cycles=route["cycles"],
                        attribution=self.attribution, strict_screen_perturbed=True,
                        strict_resource_acceptance=False, route_receipt_sha256=route["report_sha256"])
        finally:
            if self.trace:
                self.trace.abort()


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("archive",type=Path)
    p.add_argument("output",type=Path)
    p.add_argument("commit")
    a=p.parse_args()
    archive=a.archive.resolve(strict=True)
    require(digest(archive)==PORTABLE,"exact successful M0 package required")
    output=a.output.resolve()
    output.mkdir()
    cdb=cdb_path()
    report=dict(schema="pianino.t34.handle-origin.v1",diagnostic_commit=a.commit,product_commit=PRODUCT,
                portable_sha256=PORTABLE,debugger_sha256=digest(cdb),completed=False,
                root_cause_proven=False,strict_resource_acceptance=False,physical_acceptance=False,arms=[])
    try:
        report["calibration"]=calibration(cdb,output/"calibration")
        bundle=output/"bundle"
        stage_portable(archive,bundle,PRODUCT)
        for index,arm in enumerate(("native","full-uia"),1):
            folder=output/arm
            folder.mkdir()
            route=TracedRoute(bundle/"Pianino_Studio.exe",bundle/"bank.bin",folder,PRODUCT,
                              arm,index,cdb=cdb,calibrate=True)
            report["arms"].append(route.run_traced())
        require(len({row["pid"] for row in report["arms"]})==2,"reused actual process")
        report["completed"]=True
    except BaseException as error:
        report["error"]=f"{type(error).__name__}: {error}"
        raise
    finally:
        (output/"trace-summary.json").write_text(json.dumps(report,indent=2,sort_keys=True)+"\n",encoding="utf-8")
    print(json.dumps(report,sort_keys=True))

if __name__=="__main__":
    main()
