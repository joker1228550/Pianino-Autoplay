"""Isolated UIA-client GC contrast, NOT product acceptance."""
import json,sys,time
import diagnostic_close_cycles as close
import diagnostic_export_window as export
from accessibility_window import Client
from portable_mixed_soak import Resources
from diagnostic_handle_types import OwnedHandleTypes, calibrate_known_types
class GcClient(Client):
    script="c33_accessibility_client_gc.ps1"
close.Client=GcClient
export.Client=GcClient
class GcCycles(close.Cycles):
    def __init__(self,*args):
        super().__init__(*args)
        self.gc_report=dict(diagnostic_only=True,strict_T34_accepted=False,product_unmodified=True,client_gc=True,calibration=calibrate_known_types(),samples=[])
    def observe_resources(self,phase,index,sample):
        if phase!="cycle":return
        assert self.client is not None and self.client.process.poll() is None
        r=self.client.call("diagnostic_gc_"+str(index),"diagnostic-client-gc")
        assert "before_bytes" in r["result"] and "after_bytes" in r["result"]
        time.sleep(.15)
        self.owned()
        h=self.ui.open_process(0x00101410,False,self.host.process.pid)
        assert h and self.ui.process_id(h)==self.host.process.pid
        try:
            row=dict(index=index,pid=self.host.process.pid,client_pid=self.client.process.pid,
                     before=sample,after=dict(**Resources(h).sample(),handle_types=OwnedHandleTypes(h).sample()),
                     client_memory=r["result"])
            self.gc_report["samples"].append(row)
            (self.output/"client-gc-contrast.json").write_text(json.dumps(self.gc_report,indent=2),encoding="utf-8")
        finally:self.ui.close_handle(h)
if __name__=="__main__":
    run=GcCycles(*sys.argv[1:5])
    print(json.dumps(run.run_cycles(),sort_keys=True))
