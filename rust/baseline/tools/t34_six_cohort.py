#!/usr/bin/env python3
"""Private bounded C37 cohort capture; NOT T34 acceptance.
Uses only owned ProcessHandleInformation(51), no duplicated target handles,
no system-wide enumeration. Raw slot identities never leave runner.
"""
import ctypes as C
from ctypes import wintypes as W
import json,sys
from pathlib import Path
from collections import Counter
import diagnostic_close_cycles_v2 as prior
from diagnostic_handle_types import OwnedHandleTypes,Entry,MAX_BYTES,MAX_HANDLES,calibrate_known_types
from accessibility_receipt import require

kernel=C.WinDLL("kernel32",use_last_error=True)
qpc=kernel.QueryPerformanceCounter
qpc.argtypes=[C.POINTER(C.c_longlong)]
qpc.restype=W.BOOL
def now():
    t=C.c_longlong()
    require(qpc(C.byref(t)), "QPC unavailable")
    return t.value

def own_calibration(cal):
    def api(n,args,res=W.HANDLE):
        f=getattr(kernel,n);f.argtypes=args;f.restype=res
        return f
    close=api("CloseHandle",[W.HANDLE],W.BOOL)
    pid=api("GetCurrentProcessId",[],W.DWORD)()
    tid=api("GetCurrentThreadId",[],W.DWORD)()
    funcs=[("Event",lambda:api("CreateEventW",[C.c_void_p,W.BOOL,W.BOOL,W.LPCWSTR])(None,False,False,None))]*3
    funcs.extend([
       ("IoCompletion",lambda:api("CreateIoCompletionPort",[W.HANDLE,W.HANDLE,C.c_size_t,W.DWORD])(C.c_void_p(-1),None,0,1)),
       ("Thread",lambda:api("OpenThread",[W.DWORD,W.BOOL,W.DWORD])(0x40,False,tid)),
       ("Timer",lambda:api("CreateWaitableTimerW",[C.c_void_p,W.BOOL,W.LPCWSTR])(None,False,None))])
    operations=[];live=[]
    try:
        for name,f in funcs:
            start=now();h=f();end=now()
            require(h and h!=C.c_void_p(-1).value,"own calibration create failed")
            live.append((name,int(h)))
            operations.append(dict(create=True,handle=int(h),type=cal["types"][name],start=start,end=end))
        while live:
            name,h=live.pop();start=now();ok=close(h);end=now()
            require(ok,"own calibration close failed")
            operations.append(dict(create=False,handle=h,type=cal["types"][name],start=start,end=end))
    finally:
        for _,h in live:close(h)
    return dict(pid=pid,operations=operations)

class SameSnapshot(OwnedHandleTypes):
    last=None
    def sample(self):
        size=32768
        while size<=MAX_BYTES:
            data=C.create_string_buffer(size);needed=W.DWORD()
            start=now()
            status=self.query(self.handle,51,data,size,C.byref(needed))
            end=now()
            if status==0:
                prefix=2*C.sizeof(C.c_size_t);count=C.c_size_t.from_buffer(data).value
                require(0<count<=MAX_HANDLES and prefix+count*C.sizeof(Entry)<=size and needed.value<=size,"cohort snapshot bounds")
                slots={}
                for i in range(count):
                    v=Entry.from_buffer(data,prefix+i*C.sizeof(Entry))
                    require(v.handle not in slots and 0<v.type_index<=65535,"invalid owned slot/type")
                    slots[int(v.handle)]=int(v.type_index)
                self.__class__.last=dict(start=start,end=end,slots=slots)
                values=Counter(str(v) for v in slots.values())
                return dict(status="observed",count=count,by_type=dict(sorted(values.items(),key=lambda p:int(p[0]))))
            require(status&0xffffffff in (0xc0000004,0xc0000023,0x80000005),"owned snapshot unavailable")
            size=max(size*2,needed.value)
        raise ValueError("owned snapshot capacity")

class Cohort(prior.RevisedCycles):
    def __init__(self,*args):
        super().__init__(*args,steady=True)
        self.measured=400
        self.count=450
        self.snapshots=[]
    def observe_resources(self,phase,index,sample):
        if phase!="cycle":return
        snap=SameSnapshot.last
        require(snap is not None and len(snap["slots"])==sample["handle_types"]["count"],"sample binding")
        self.snapshots.append(dict(index=index,handles=sample["handles"],user=sample["user_objects"],**snap))

def main():
    exe,bank,out,commit,identity=sys.argv[1:]
    cal=calibrate_known_types()
    require(cal["status"]=="observed","known type calibration missing")
    control=own_calibration(cal)
    prior.OwnedHandleTypes=SameSnapshot
    proof=Cohort(exe,bank,out,commit)
    result=proof.run_cycles()
    report=proof.evidence
    rows=report["cycles"];snaps=proof.snapshots
    require(len(rows)==len(snaps)==450 and report["process_exit"]==0 and report["client_exit"]==0,"bounded route incomplete")
    require(len({r["client_pid"] for r in rows})==len({r["pid"] for r in rows})==1,"continuous owner/client changed")
    require(all(r["panel_destroyed"] and r["owner_enabled"] and r["providers"]["created"]-r["providers"]["dropped"]==r["providers"]["registry"]==13
        and r["providers"]["retired"]==r["providers"]["disconnect_failed"]==r["providers"]["last_error"]==0 for r in rows),"owner/provider invariant")
    require(calibrate_known_types()==cal,"calibration changed")
    required=Counter({cal["types"]["Event"]:3,cal["types"]["IoCompletion"]:1,cal["types"]["Thread"]:1,cal["types"]["Timer"]:1})
    candidates=[]
    for a,b in zip(snaps,snaps[1:]):
        sign=b["handles"]-a["handles"]
        if abs(sign)!=6 or b["user"]-a["user"]!=sign//6:continue
        counts=Counter(b["slots"].values());counts.subtract(a["slots"].values())
        if {k:v for k,v in counts.items() if v} != {k:v*(sign//6) for k,v in required.items()}:continue
        candidates.append(dict(before=a["index"],after=b["index"],sign=sign//6))
    Path(identity).write_text(json.dumps(dict(pid=rows[0]["pid"],cal=cal,control=control,snapshots=snaps,candidates=candidates)),encoding="utf-8")
    print(json.dumps(dict(stage="six_cohort_capture",bounded_cycles=450,owner_guards=sum(r["owner_guard_checked"] for r in rows),
        stale_guards=sum(r["stale_close_checked"] for r in rows),clean_exit=True,snapshots=len(snaps),candidates=candidates,
        snapshot_count_agreement=sum(len(s["slots"])==s["handles"] for s in snaps),diagnostic_only=True,production_acceptance=False)))
if __name__=="__main__":main()
