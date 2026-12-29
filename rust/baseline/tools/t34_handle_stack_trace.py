"""CI diagnostic only: compare target-owned handle creation stacks.

No acceptance threshold changes, no system-wide trace, no user files. Direct
!htrace handle queries survive CDB detach; extension snapshot/diff does not.
The prior known Event probe independently established both OPEN and CLOSE.
Only new handle numbers/types in same target PID are candidates. Reused
numbers can conceal changes, and debugger attachments perturb the process.
"""
import argparse, ctypes as C, hashlib, json, os, re, subprocess, time
from pathlib import Path
from ctypes import wintypes as W
from collections import Counter
from diagnostic_handle_types import Entry, OwnedHandleTypes, MAX_BYTES, MAX_HANDLES, calibrate_known_types
from diagnostic_close_cycles_v2 import RevisedCycles
from browser_window import Win32

def demand(condition, message):
    if not condition:
        raise RuntimeError(message)

def dump(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True, allow_nan=False), encoding="utf-8")

def own_table(handle):
    observer=OwnedHandleTypes(handle)
    size=32768
    while size<=MAX_BYTES:
        data=C.create_string_buffer(size)
        needed=W.DWORD()
        status=observer.query(handle,51,data,size,C.byref(needed))
        if status==0:
            prefix=2*C.sizeof(C.c_size_t)
            count=C.c_size_t.from_buffer(data).value
            demand(0<count<=MAX_HANDLES and prefix+count*C.sizeof(Entry)<=size and needed.value<=size,"invalid target table")
            found={}
            for i in range(count):
                row=Entry.from_buffer(data,prefix+i*C.sizeof(Entry))
                demand(row.handle not in found and 0<row.type_index<=65535,"invalid target entry")
                found[int(row.handle)]=int(row.type_index)
            return found
        demand(status & 0xffffffff in (0xc0000004,0xc0000023,0x80000005),"target table query unavailable")
        size=max(size*2,needed.value)
    raise RuntimeError("target table exceeded bound")

class Trace:
    def __init__(self, out, mapping):
        self.out=out
        out.mkdir()
        self.mapping=mapping
        self.pid=None
        self.baseline=None

    def debug(self,pid,label,commands):
        demand(self.pid==pid,"debugger PID changed")
        command="; ".join(commands+[".echo PN_TRACE_DONE","qd"])
        # No prompt/credential information, no process dump or system ETL.
        result=subprocess.run([os.environ["CDB_EXE"],"-p",str(pid),"-c",command],
            stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=90,text=True,errors="replace")
        (self.out/(label+".txt")).write_text(result.stdout,encoding="utf-8")
        demand(result.returncode==0 and "PN_TRACE_DONE" in result.stdout,label+" incomplete")
        return result.stdout

    def start(self,pid,process_handle):
        demand(self.pid is None,"trace already started")
        self.pid=pid
        ui=Win32()
        demand(ui.process_id(process_handle)==pid,"foreign process handle")
        pre=own_table(process_handle)
        log=self.debug(pid,"enable",["!htrace -enable"])
        demand("Handle tracing enabled." in log,"tracing not enabled")
        time.sleep(.2)
        self.baseline=own_table(process_handle)
        dump(self.out/"start.json",dict(pid=pid,pre_attach_count=len(pre),post_attach_count=len(self.baseline),
             histogram=dict(Counter(self.mapping.get(x,"type:"+str(x)) for x in self.baseline.values()))))

    def finish(self,pid,process_handle):
        demand(self.pid==pid and self.baseline is not None and Win32().process_id(process_handle)==pid,"foreign target")
        final=own_table(process_handle)
        new={h:t for h,t in final.items() if self.baseline.get(h)!=t}
        removed={h:t for h,t in self.baseline.items() if final.get(h)!=t}
        demand(len(new)<=128,"unexpected number of candidate handles")
        commands=[]
        for h in sorted(new):
            commands.extend([".echo PN_HANDLE_"+format(h,"x"),"!htrace "+hex(h),"!handle "+hex(h)+" 1"])
        if not commands:
            commands=[".echo PN_NO_NEW_HANDLE_VALUES"]
        # Commands are in one attach for this target, not a global debugger.
        log=self.debug(pid,"final",commands+["!htrace -disable"])
        time.sleep(.2)
        after=own_table(process_handle)
        rows=[]
        for h,t in sorted(new.items()):
            # Only retain per-handle stacks for the target itself. The entire
            # trace text is separately held for independent raw readback.
            marker=re.escape("PN_HANDLE_"+format(h,"x"))
            match=re.search(r"(?m)^"+marker+r"\s*$",log)
            part=log[match.end():] if match else ""
            part=re.split(r"(?m)^PN_HANDLE_[0-9a-f]+\s*$",part,maxsplit=1)[0]
            blocks=re.split(r"(?m)^Handle\s*=\s*(?:0x)?[0-9a-fA-F]+\s*-\s*",part)
            frames=[]
            matched=False
            for block in blocks[1:]:
                if not block.startswith("OPEN"):
                    continue
                m=re.search(r"Process ID\s*=\s*0x([0-9a-fA-F]+)",block)
                if not m or int(m.group(1),16)!=pid:
                    continue
                frames=re.findall(r"(?m)^0x[0-9a-fA-F]+:\s*(.+)$",block)
                matched=bool(frames)
                break
            rows.append(dict(value=hex(h),type=self.mapping.get(t,"type:"+str(t)),still_same_type_after_debugger=after.get(h)==t,
                        target_open_stack=matched,frames=frames))
        result=dict(diagnostic_only=True,product_acceptance=False,pid=pid,baseline=len(self.baseline),
                    final_before_attach=len(final),final_after_detach=len(after),added=len(new),removed=len(removed),
                    rows=rows,unresolved=sum(not r["target_open_stack"] or not r["still_same_type_after_debugger"] for r in rows))
        dump(self.out/"stacks.json",result)
        print(json.dumps({k:v for k,v in result.items() if k!="rows"},sort_keys=True))

class AppTrace(RevisedCycles):
    def __init__(self,*args,trace):
        super().__init__(*args,steady=False)
        self.trace=trace

    def observe_resources(self,phase,index,sample):
        if phase=="cycle" and index in (50,100):
            pid=self.host.process.pid
            ui=Win32()
            handle=ui.open_process(0x00101410,False,pid)
            demand(handle and ui.process_id(handle)==pid,"diagnostic target handle unavailable")
            try:
                if index==50:self.trace.start(pid,handle)
                else:self.trace.finish(pid,handle)
            finally:
                ui.close_handle(handle)

def control_workload():
    # Use the exact existing native/custom workload with only the same fixed
    # 50 warm-up + 50 measured boundaries and trace hook. Each replacement
    # asserts a unique old snippet to prevent silently changing the scenario.
    source=Path(__file__).with_name("uia_fragment_contrast.py").read_text(encoding="utf-8")
    swaps=[
      ("def run(exe, out, arm, ui):","def run(exe, out, arm, ui, trace):"),
      ("for index in range(1,51):","for index in range(1,101):"),
      ("if index==26:","if index==76:"),
      ("curr=sample()\n                require", "curr=sample()\n                if index==50: trace.start(proc.pid,handle)\n                if index==100: trace.finish(proc.pid,handle)\n                require"),
      ("([1+N*50]*3+[0] if arm==\"custom\" else [0]*4)","([1+N*100]*3+[0] if arm==\"custom\" else [0]*4)"),
    ]
    for old,new in swaps:
        demand(source.count(old)==1,"control source changed: "+old)
        source=source.replace(old,new)
    scope={"__name__":"trace_control_diagnostic"}
    exec(compile(source,"trace_control_diagnostic.py","exec"),scope)
    return scope["run"],hashlib.sha256(source.encode()).hexdigest()

def main():
    ap=argparse.ArgumentParser()
    for name in ("exe","bank","control","out"):ap.add_argument(name,type=Path)
    ap.add_argument("commit")
    a=ap.parse_args()
    a.out.mkdir()
    before=calibrate_known_types()
    demand(before["status"]=="observed","calibration missing")
    mapping={v:k for k,v in before["types"].items()}
    run,control_sha=control_workload()
    dump(a.out/"binding.json",dict(diagnostic_only=True,product_acceptance=False,source=a.commit,
        app_sha256=hashlib.sha256(a.exe.read_bytes()).hexdigest(),
        control_sha256=hashlib.sha256(a.control.read_bytes()).hexdigest(),
        generated_workload_sha256=control_sha,calibration=before,warmup=50,measured=50))
    for arm in ("native","custom"):
        ev=run(a.control.resolve(),a.out/("workload-"+arm),arm,Win32(),Trace(a.out/("trace-"+arm),mapping))
        demand(ev["completed"] and ev["exit"]==0 and len(ev["cycles"])==100,"control workload incomplete")
    folder=a.out/"workload-pianino"
    folder.mkdir()
    ev=AppTrace(str(a.exe),str(a.bank),str(folder),a.commit,trace=Trace(a.out/"trace-pianino",mapping)).run_cycles()
    demand(ev["scenario_completed"] and ev["requested_cycles"]==100,"Pianino workload incomplete")
    after=calibrate_known_types()
    demand(before==after,"runner type mapping changed")
    dump(a.out/"complete.json",dict(diagnostic_only=True,product_acceptance=False,calibration_unchanged=True,
                                  workloads_completed=True,original_formula_passed=ev["original_formula_passed"]))
if __name__=="__main__":main()
