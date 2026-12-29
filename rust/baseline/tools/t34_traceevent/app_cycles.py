"""Read-only owned-process handle snapshots around unmodified 50-cycle T34 harness.
Raw numeric identities/QPC are private transient inputs only, never uploaded.
"""
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import json
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from diagnostic_close_cycles import Cycles
from diagnostic_handle_types import OwnedHandleTypes,Entry,MAX_BYTES,MAX_HANDLES
from accessibility_receipt import require

qpc=C.WinDLL("kernel32").QueryPerformanceCounter
qpc.argtypes=[C.POINTER(C.c_longlong)]
qpc.restype=W.BOOL
def clock():
    v=C.c_longlong()
    require(qpc(C.byref(v)),"QPC unavailable")
    return v.value

class TraceCycles(Cycles):
    def __init__(self,*args):
        super().__init__(*args)
        self.snapshots=[]
    def observe_resources(self,phase,index,sample):
        if not ((phase=="cycle" and index in (4,5,6,48,49,50)) or phase=="after_final_exit"):
            return
        handle=self.ui.open_process(0x00101410,False,self.host.process.pid)
        require(handle and self.ui.process_id(handle)==self.host.process.pid,"snapshot not owned")
        try:
            probe=OwnedHandleTypes(handle)
            size=32768
            while size<=MAX_BYTES:
                data=C.create_string_buffer(size)
                needed=W.DWORD()
                before=clock()
                status=probe.query(handle,51,data,size,C.byref(needed))
                after=clock()
                if status==0:
                    prefix=2*C.sizeof(C.c_size_t)
                    count=C.c_size_t.from_buffer(data).value
                    require(0<count<=MAX_HANDLES and prefix+count*C.sizeof(Entry)<=size and needed.value<=size,"snapshot bounds")
                    rows={}
                    for i in range(count):
                        item=Entry.from_buffer(data,prefix+i*C.sizeof(Entry))
                        require(item.handle not in rows and 0<item.type_index<=65535,"snapshot identity/type")
                        rows[int(item.handle)]=int(item.type_index)
                    self.snapshots.append(dict(phase=phase,index=index,start=before,end=after,
                        strict_count=sample["handles"],actual_count=count,handles=rows))
                    return
                require(status&0xffffffff in (0xc0000004,0xc0000023,0x80000005),"snapshot unavailable")
                size=max(size*2,needed.value)
            raise ValueError("snapshot capacity")
        finally:
            self.ui.close_handle(handle)

def main():
    exe,bank,output,commit,identity=sys.argv[1:]
    proof=TraceCycles(exe,bank,output,commit)
    try:
        proof.run_cycles()
    except Exception as exc:
        # Preserve the original strict FAIL; only the expected late resource
        # screen is admissible for attribution, not incomplete UIA semantics.
        if "T34 short repeated-close resource screen exceeded limits" not in str(exc):
            print("T34 workload failed before resource screen",type(exc).__name__)
            raise SystemExit(2)
    e=proof.evidence
    require(len(e["cycles"])==50 and e["process_exit"]==0 and len(proof.snapshots)==7,"not complete original 50 cycles")
    require(all(x["owner_enabled"] and x["panel_destroyed"] for x in e["cycles"]),"owner/modal parity")
    require(all(x["providers"]["disconnect_failed"]==0 and x["providers"]["retired"]==0 and x["providers"]["created"]-x["providers"]["dropped"]==x["providers"]["registry"] for x in e["cycles"]),"provider accounting")
    require(sum(x["owner_guard_checked"] and x["stale_close_checked"] for x in e["cycles"])==5,"guard coverage")
    require(len({x["client_pid"] for x in e["cycles"]})==2,"two client switch")
    Path(identity).write_text(json.dumps(dict(pid=e["process"]["pid"],snapshots=proof.snapshots)),encoding="utf-8")
    print(json.dumps(dict(actual_cycles=50,clean_exit=0,strict_pass=e["passed"],
      resource=e["resources"],providers=e["cycles"][-1]["providers"],snapshots=len(proof.snapshots),
      count_agreement=sum(x["strict_count"]==x["actual_count"] for x in proof.snapshots)),
      sort_keys=True))
if __name__=="__main__":
    main()
