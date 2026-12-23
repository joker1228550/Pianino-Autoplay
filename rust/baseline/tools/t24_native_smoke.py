#!/usr/bin/env python3
"""Exercise the actual T24 workload for 60 seconds on pinned development inputs.

This is explicitly NOT a Portable or full T24 receipt. It finds native
UIA/journal/clock defects before the expensive full M0 and 21000s path.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import time

from accessibility_receipt import require
from browser_window import Win32
from draft_transfer_inputs import inventory as font_inventory
from portable_mixed_soak import execute
from portable_journal_soak import JournalSoak
from portable_journal_receipt import verify_retained_journal
from portable_soak_receipt import read_file, inspect_samples
from t24_resource_localization import summarize_phases, summarize_cycles

SCHEMA="pianino.t24.development-smoke.v1"
SECONDS=60

def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def bind(exe,bank,inputs,commit):
    require(re.fullmatch(r"[0-9a-f]{40}",commit),"Exact smoke source commit")
    e=json.loads(read_file(inputs,65536))
    require(e["schema"]=="pianino.draft-transfer.focused-inputs.v1"
            and e["commit"]==commit and e["portable_built"] is False
            and e["production_acceptance"] is False,
            "Smoke is not an accepted Portable")
    worker=exe.with_name("pianino-profile.exe")
    loader=exe.with_name("WebView2Loader.dll")
    actual=dict(exe_sha256=digest(exe),worker_sha256=digest(worker),
                bank_sha256=digest(bank),loader_sha256=digest(loader),
                fonts=font_inventory(exe.parent/"fonts"))
    require(all(e[k]==v for k,v in actual.items()),"Smoke exact native input differs")
    return actual

class Smoke(JournalSoak):
    def __init__(self,exe,bank,inputs,output,commit,*,localize=False):
        self.exe,self.bank,self.inputs=(p.resolve(strict=True) for p in (exe,bank,inputs))
        self.output=output.absolute()
        self.output.mkdir()
        self.ui,self.process,self.hwnd=Win32(),None,None
        self.handle=None
        self.waiting_for,self.expected="initialization",{}
        self.evidence=dict(schema=SCHEMA,commit=commit,passed=False,
                           samples=[],captures=[],clean_exits=0,
                           physical_audio=False,physical_game=False,
                           full_T24_accepted=False,clean_os_install_verified=False,
                           portable_built=False,production_acceptance=False)
        self.evidence["inputs_before"]=bind(self.exe,self.bank,self.inputs,commit)
        self.localize=localize
        self.phase_types=None
        if localize:
            self.evidence["resource_localization_only"]=True
            self.evidence["resource_phases"]=[]

    def observe_phase(self,index,phase,origin,resources):
        if not self.localize:
            return
        from diagnostic_handle_types import OwnedHandleTypes
        self.owned()
        if self.phase_types is None:
            self.phase_types=OwnedHandleTypes(self.handle)
        row=dict(cycle=index,phase=phase,pid=self.process.pid,
                 elapsed_ms=round((time.monotonic()-origin)*1000),
                 **resources.sample(),handle_types=self.phase_types.sample())
        self.evidence["resource_phases"].append(row)
        with (self.output/"resource-phases.jsonl").open("a",encoding="utf-8") as out:
            out.write(json.dumps(row,allow_nan=False)+"\n")

    def run(self,private,seconds):
        require(seconds==SECONDS,"Development smoke duration must stay separate")
        work=private/"profile"
        work.mkdir()
        self.run_workload(private,work,seconds)
        self.evidence["inputs_after"]=bind(self.exe,self.bank,self.inputs,self.evidence["commit"])
        require(self.evidence["inputs_before"]==self.evidence["inputs_after"],
                "Smoke changed exact development inputs")
        self.evidence["passed"]=True

def verify(exe,bank,inputs,evidence,commit):
    expected=bind(exe,bank,inputs,commit)
    report=json.loads(read_file(evidence/"result.json",1024*1024))
    require(not report.get("resource_localization_only",False),
            "A localization-only run is never an acceptance substitute")
    require(report["schema"]==SCHEMA and report["commit"]==commit
            and report["passed"] is True and report["requested_seconds"]==SECONDS
            and type(report["elapsed_ms"]) is int and report["elapsed_ms"]>=SECONDS*1000-1
            and report["clean_exits"]==1
            and report["inputs_before"]==report["inputs_after"]==expected
            and report["exe_sha256"]==expected["exe_sha256"]
            and all(report[k] is False for k in ("portable_built","production_acceptance",
                "physical_audio","physical_game","full_T24_accepted","clean_os_install_verified")),
            "Unconfirmed exact native smoke")
    pid,hwnd=report["pid"],report["hwnd"]
    require(type(pid) is int and pid>0 and type(hwnd) is int and hwnd>0,
            "Missing exact native owner")
    raw=read_file(evidence/"samples.jsonl",1024*1024)
    rows=[json.loads(line) for line in raw.splitlines()]
    require(rows==report["samples"],"Smoke raw samples differ")
    stats=inspect_samples(rows,pid,SECONDS,development_smoke=True)
    require(stats==report["resources"] and stats["private_growth_within_10_percent"]
            and stats["handle_medians_not_increased"],"Smoke resource threshold failed")
    capture=report["captures"]
    require(len(capture)==1 and capture[0]["file"]=="soak-final.png",
            "Missing actual smoke final frame")
    png=read_file(evidence/"soak-final.png",8*1024*1024)
    require(hashlib.sha256(png).hexdigest()==capture[0]["sha256"]
            and png[:8]==b"\x89PNG\r\n\x1a\n"
            and int.from_bytes(png[16:20],"big")==capture[0]["width"]==880
            and int.from_bytes(png[20:24],"big")==capture[0]["height"]==520,
            "Smoke final native frame changed")
    trace=verify_retained_journal(evidence,report,commit,SECONDS)
    return dict(schema="pianino.t24.development-smoke-readback.v1",source_commit=commit,
                passed=True,actual_seconds=report["elapsed_ms"]/1000,
                cycles=len(rows),resources=stats,trace=trace,
                exe_sha256=expected["exe_sha256"],portable_built=False,
                full_T24_accepted=False,physical_accepted=False,release_accepted=False)

def diagnose(exe,bank,inputs,evidence,commit):
    # A completed failed resource screen is still valuable evidence.
    # Bind it to the same actual native inputs; never set passed=True.
    expected=bind(exe,bank,inputs,commit)
    report=json.loads(read_file(evidence/"result.json",1024*1024))
    require(report["schema"]==SCHEMA and report["commit"]==commit
            and report["inputs_before"]==expected
            and report["exe_sha256"]==expected["exe_sha256"]
            and report["requested_seconds"]==SECONDS
            and report["elapsed_ms"]>=SECONDS*1000-1
            and report["clean_exits"]==1
            and type(report["pid"]) is int and report["pid"]>0
            and type(report["hwnd"]) is int and report["hwnd"]>0
            and all(report[k] is False for k in ("portable_built","production_acceptance",
                "physical_audio","physical_game","full_T24_accepted","clean_os_install_verified")),
            "Incomplete or unbound resource screen")
    raw=read_file(evidence/"samples.jsonl",1024*1024)
    rows=[json.loads(line) for line in raw.splitlines()]
    require(rows==report["samples"],"Raw samples differ from actual report")
    stats=inspect_samples(rows,report["pid"],SECONDS,development_smoke=True)
    require(stats==report["resources"],"Resource screen summary differs")
    passed=stats["private_growth_within_10_percent"] and stats["handle_medians_not_increased"]
    require(report["passed"] is passed,"Report contradicts its strict resource screen")
    if passed:
        require(report["inputs_after"]==expected,"Native input readback differs")
    else:
        require(report["failure"]=="ValueError: Short resource screen exceeded limits; retain raw evidence",
                "Failure is not the completed strict resource screen")
    result=dict(schema="pianino.t24.resource-diagnosis.v1",commit=commit,
                exe_sha256=expected["exe_sha256"],localization_only=report.get("resource_localization_only",False),
                original_screen_passed=passed,resources=stats,
                cycles=summarize_cycles(rows),full_T24_accepted=False,
                physical_accepted=False,release_accepted=False)
    if result["localization_only"]:
        phase_raw=read_file(evidence/"resource-phases.jsonl",1024*1024)
        phases=[json.loads(line) for line in phase_raw.splitlines()]
        require(phases==report["resource_phases"],"Raw phase observations differ")
        result["phase_diagnosis"]=summarize_phases(phases,rows,report["pid"])
    return result

def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("exe","bank","inputs","evidence"):
        p.add_argument(name,type=Path)
    p.add_argument("commit")
    mode=p.add_mutually_exclusive_group()
    mode.add_argument("--readback",action="store_true")
    mode.add_argument("--diagnose",action="store_true")
    mode.add_argument("--localize",action="store_true")
    a=p.parse_args()
    if a.diagnose:
        result=diagnose(a.exe,a.bank,a.inputs,a.evidence,a.commit)
    else:
        if not a.readback:
            execute(Smoke(a.exe,a.bank,a.inputs,a.evidence,a.commit,localize=a.localize),SECONDS)
        result=(diagnose if a.localize else verify)(a.exe,a.bank,a.inputs,a.evidence,a.commit)
    print(json.dumps(result,ensure_ascii=False),flush=True)

if __name__=="__main__":
    main()
