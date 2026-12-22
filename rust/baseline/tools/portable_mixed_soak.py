#!/usr/bin/env python3
"""Bounded mixed software soak on a pinned extracted Windows Portable.

Use only generated MIDI, clocked --ci output and an isolated temporary profile.
Short CI runs validate the harness; even an eight-hour run does not accept T24.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import hashlib
import json
from pathlib import Path
import statistics
import tempfile
import time

from accessibility_receipt import require
from browser_window import Win32
from desktop_settings_window import Proof as NativeProof
from portable_zip_receipt import portable_input, inventory, zip_binding, fixture_bytes, payload

SCHEMA="pianino.portable.mixed-soak.v1"
SAMPLE_PERIOD=5.
MIB=1024*1024


class Memory(C.Structure):
    _fields_=[("cb",W.DWORD),("faults",W.DWORD)]+[(k,C.c_size_t) for k in (
        "peak_working","working","peak_paged","paged","peak_nonpaged","nonpaged",
        "pagefile","peak_pagefile","private")]


def api(dll,name,restype,*types):
    method=getattr(dll,name)
    method.restype,method.argtypes=restype,types
    return method


class Resources:
    def __init__(self,handle):
        self.handle=handle
        kernel=C.WinDLL("kernel32",use_last_error=True)
        psapi=C.WinDLL("psapi",use_last_error=True)
        user=C.WinDLL("user32",use_last_error=True)
        self.memory=api(psapi,"GetProcessMemoryInfo",W.BOOL,W.HANDLE,C.POINTER(Memory),W.DWORD)
        self.handles=api(kernel,"GetProcessHandleCount",W.BOOL,W.HANDLE,C.POINTER(W.DWORD))
        self.gui=api(user,"GetGuiResources",W.DWORD,W.HANDLE,W.DWORD)
        self.times=api(kernel,"GetProcessTimes",W.BOOL,W.HANDLE,*([C.POINTER(W.FILETIME)]*4))

    def sample(self):
        mem=Memory()
        mem.cb=C.sizeof(mem)
        count=W.DWORD()
        created,exited,kernel,user=[W.FILETIME() for _ in range(4)]
        require(self.memory(self.handle,C.byref(mem),mem.cb) and
                self.handles(self.handle,C.byref(count)) and
                self.times(self.handle,C.byref(created),C.byref(exited),C.byref(kernel),C.byref(user)),
                "Cannot measure owned process resources")
        ticks=lambda ft:(ft.dwHighDateTime<<32)|ft.dwLowDateTime
        return dict(private_bytes=mem.private,working_set_bytes=mem.working,
                    handles=count.value,gdi=self.gui(self.handle,0),user_objects=self.gui(self.handle,1),
                    cpu_100ns=ticks(kernel)+ticks(user))


def resource_summary(samples):
    # Same stopped state, excluding first three warm-up cycles; use disjoint
    # three-sample medians. This is a bounded software screen, not a hardware
    # baseline or a new relaxation of §16.2's 10% post-warmup limit.
    require(len(samples)>=9,"Insufficient settled cycles for resource comparison")
    stable=samples[3:]
    first,last=stable[:3],stable[-3:]
    keys=("private_bytes","working_set_bytes","handles","gdi","user_objects")
    before={k:statistics.median(x[k] for x in first) for k in keys}
    after={k:statistics.median(x[k] for x in last) for k in keys}
    require(before["private_bytes"]>0 and all(x["cpu_100ns"]>=0 for x in samples),
            "Invalid resource counters")
    require(all(a["cpu_100ns"]<=b["cpu_100ns"] for a,b in zip(samples,samples[1:])),
            "Process CPU counter went backwards")
    # Keep individual raw counters even if the short screen fails.
    growth=(after["private_bytes"]-before["private_bytes"])/before["private_bytes"]
    return dict(warmup_cycles=3,baseline=before,final=after,private_growth=growth,
                private_growth_within_10_percent=growth<=.10,
                handle_medians_not_increased=all(after[k]<=before[k] for k in ("handles","gdi","user_objects")),
                measured_process_cpu_seconds=(samples[-1]["cpu_100ns"]-samples[0]["cpu_100ns"])/10_000_000)


class Soak(NativeProof):
    def __init__(self,archive,commit,expected_sha,output):
        self.archive=archive.resolve(strict=True)
        self.portable=portable_input(self.archive,commit)
        require(self.portable.sha256==expected_sha,"Unexpected exact Portable SHA-256")
        self.output=output.absolute()
        self.output.mkdir()
        self.ui,self.process,self.hwnd=Win32(),None,None
        self.handle=None
        self.waiting_for,self.expected="initialization",{}
        self.evidence=dict(schema=SCHEMA,portable=zip_binding(self.portable),passed=False,
                           samples=[],captures=[],clean_exits=0,physical_audio=False,physical_game=False,
                           full_T24_accepted=False,clean_os_install_verified=False)

    # The base historical soak remains unchanged. The explicit T24
    # subclass adds a real manual-recording session around this workload.
    def configure(self, work):
        pass

    def begin_workload(self):
        pass

    def end_workload(self):
        pass

    def finish_workload(self):
        pass

    def observe_phase(self,index,phase,origin,resources):
        # The ordinary acceptance workload never takes extra samples.
        # An isolated diagnostic subclass may localize a resource failure.
        pass

    def cycle(self,index,origin,resources):
        started=time.monotonic()
        self.observe_phase(index,"before-start",origin,resources)
        self.key(113) # F2, actual local keyboard command in the owned window
        self.wait(lambda:self.metric(740)==2,"local transport running")
        generation=self.metric(741)
        require(generation>0,"No active run identity")
        self.observe_phase(index,"playing",origin,resources)
        time.sleep(.2)
        self.key(114)
        self.wait(lambda:self.metric(740)==3,"local transport paused")
        require(self.metric(741)==generation,"Pause changed run identity")
        self.observe_phase(index,"paused",origin,resources)
        time.sleep(.15)
        self.key(114)
        self.wait(lambda:self.metric(740)==2,"local transport resumed")
        require(self.metric(741)==generation,"Resume changed run identity")
        self.observe_phase(index,"resumed",origin,resources)
        time.sleep(.2)
        self.key(115)
        self.wait(lambda:self.metric(740)==4 and self.metric(744)==0
                  and self.ui.text(self.hwnd)=="Pianino Studio | M1 | Stopped","local transport fully stopped")
        self.observe_phase(index,"stopped",origin,resources)
        self.key(0x24) # Home opens HUD settings as in desktop_settings_window.py
        self.wait(lambda:self.metric(710)==1,"HUD draft opened")
        self.observe_phase(index,"hud-open",origin,resources)
        self.key(0x27)
        self.key(27)
        self.wait(lambda:self.metric(710)==0 and self.metric(740)==4,"HUD draft cancelled")
        require(not self.profile.exists(),"Cancelled HUD draft wrote profile")
        require(self.midi.read_bytes()==fixture_bytes(),"Fixture MIDI changed")
        require(self.metric(43)==0 and self.sound(80)==0,"Unexpected preview or audio panel")
        self.observe_phase(index,"hud-cancelled",origin,resources)
        row=resources.sample()
        row.update(cycle=index,elapsed_ms=round((time.monotonic()-origin)*1000),
                   action_ms=round((time.monotonic()-started)*1000),run_id=generation,
                   stopped=True,hud_cancelled=True,pid=self.process.pid)
        self.evidence["samples"].append(row)
        # Persist each observation, not only a final success.
        with (self.output/"samples.jsonl").open("a",encoding="utf-8") as out:
            out.write(json.dumps(row,allow_nan=False)+"\n")
        return row

    def run(self,private,seconds):
        bundle,work=private/"bundle",private/"profile"
        bundle.mkdir();work.mkdir()
        for name in payload.payload_order(self.portable.files,self.portable.schema):
            path=bundle/name
            path.parent.mkdir(exist_ok=True,parents=True)
            with path.open("xb") as out:
                out.write(self.portable.files[name])
        before=inventory(payload.retained_files(bundle,self.portable.files,self.portable.schema))
        self.evidence["inventory_before"]=before
        self.exe,self.bank=bundle/"Pianino_Studio.exe",bundle/"bank.bin"
        self.run_workload(private,work,seconds)
        after=inventory(payload.retained_files(bundle,self.portable.files,self.portable.schema))
        self.evidence["inventory_after"]=after
        require(after==before,"Portable changed")
        self.evidence["passed"]=True

    def run_workload(self,private,work,seconds):
        # Shared actual workload. Only the caller may certify package
        # provenance; development smoke cannot stand in for Portable.
        self.midi=private/"fixture.mid"
        self.midi.write_bytes(fixture_bytes())
        self.profile=work/"desktop-settings.v1"
        for folder in ("Temp","Roaming","Versions"):
            (work/folder).mkdir()
        self.extra_environment=dict(APPDATA=str(work/"Roaming"),TEMP=str(work/"Temp"),TMP=str(work/"Temp"),
                                    PIANINO_RECOVERY_DIR=str(work/"Versions"))
        self.configure(work)
        self.launch(work,self.profile)
        self.ui.foreground(self.hwnd)
        self.handle=self.ui.open_process(0x00101410,False,self.process.pid)
        require(self.handle and self.ui.process_id(self.handle)==self.process.pid,"Owned process handle unavailable")
        size,buffer=W.DWORD(32768),C.create_unicode_buffer(32768)
        require(self.ui.process_image(self.handle,0,buffer,C.byref(size)) and
                Path(buffer.value).resolve(strict=True)==self.exe.resolve(strict=True),"Wrong actual executable")
        pid=W.DWORD()
        require(self.ui.pid(self.hwnd,C.byref(pid)) and pid.value==self.process.pid,"Wrong window owner")
        require(self.metric(70)==10 and self.metric(740)==0 and self.metric(710)==0,
                "Fixture or initial transport differs")
        self.evidence.update(pid=self.process.pid,hwnd=int(self.hwnd),requested_seconds=seconds,
                             exe_sha256=hashlib.sha256(self.exe.read_bytes()).hexdigest())
        self.begin_workload()
        origin=time.monotonic()
        resources=Resources(self.handle)
        index=0
        while time.monotonic()-origin<seconds:
            index+=1
            require(index<=6000,"Soak cycle bound exceeded")
            row=self.cycle(index,origin,resources)
            require(index==1 or row["run_id"]>self.evidence["samples"][-2]["run_id"],
                    "New start reused old run")
            remaining=origin+index*SAMPLE_PERIOD-time.monotonic()
            if remaining>0:
                time.sleep(remaining)
        self.evidence["elapsed_ms"]=round((time.monotonic()-origin)*1000)
        require(self.evidence["elapsed_ms"]>=seconds*1000-1,"Soak ended early")
        self.end_workload()
        self.capture("soak-final.png")
        self.close()
        require(self.ui.wait_process(self.handle,0)==0,"Retained process handle not signalled")
        require(self.midi.read_bytes()==fixture_bytes(),"Source MIDI changed")
        self.finish_workload()
        summary=resource_summary(self.evidence["samples"])
        self.evidence["resources"]=summary
        require(summary["private_growth_within_10_percent"] and summary["handle_medians_not_increased"],
                "Short resource screen exceeded limits; retain raw evidence")


def execute(proof, seconds):
    require(60 <= seconds <= 28800, "Use a bounded 60–28800 second fixture run")
    with tempfile.TemporaryDirectory(prefix="pianino-soak-") as temp:
        try:
            proof.run(Path(temp).resolve(strict=True), seconds)
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill()
                proof.process.wait(timeout=10)
            if proof.handle is not None:
                proof.ui.close_handle(proof.handle)
            (proof.output/"result.json").write_text(
                json.dumps(proof.evidence, indent=2, allow_nan=False)+"\n", encoding="utf-8")
    print("MIXED_SOAK_PASS", json.dumps({
        "cycles": len(proof.evidence["samples"]),
        "elapsed_ms": proof.evidence["elapsed_ms"],
        "resources": proof.evidence["resources"]}), flush=True)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("archive",type=Path)
    p.add_argument("commit")
    p.add_argument("sha256")
    p.add_argument("output",type=Path)
    p.add_argument("--seconds",type=int,default=60)
    a=p.parse_args()
    require(60<=a.seconds<=28800,"Use a bounded 60–28800 second fixture run")
    proof=Soak(a.archive,a.commit,a.sha256,a.output)
    execute(proof, a.seconds)


if __name__=="__main__":
    main()
