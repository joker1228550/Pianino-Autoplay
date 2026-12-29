"""Observe delayed resource release after actual final UIA Quit; no debugger or threshold waiver."""
import json,sys,time
from diagnostic_close_cycles import Cycles
from portable_mixed_soak import Resources
from diagnostic_handle_types import OwnedHandleTypes,calibrate_known_types
class IdleCycles(Cycles):
    def observe_resources(self,phase,index,sample):
        if phase!="after_final_exit":return
        assert index==self.count and self.client is None
        h=self.ui.open_process(0x00101410,False,self.host.process.pid)
        assert h and self.ui.process_id(h)==self.host.process.pid
        start=time.monotonic()
        out=self.output/"idle-after-final-quit.json"
        report=dict(diagnostic_only=True,strict_T34_accepted=False,pid=self.host.process.pid,calibration=calibrate_known_types(),original_after_exit=sample,samples=[])
        try:
            resources=Resources(h);types=OwnedHandleTypes(h)
            for target in (0,1,2,5,10,20,30,60,90,120):
                time.sleep(max(0,start+target-time.monotonic()))
                self.owned()
                assert self.client is None
                row=dict(target_seconds=target,actual_ms=round((time.monotonic()-start)*1000),pid=self.host.process.pid,**resources.sample(),handle_types=types.sample())
                report["samples"].append(row)
                out.write_text(json.dumps(report,indent=2),encoding="utf-8")
        finally:self.ui.close_handle(h)
if __name__=="__main__":
    assert len(sys.argv) in (5,6) and (len(sys.argv)==5 or sys.argv[5]=='--steady')
    print(json.dumps(IdleCycles(*sys.argv[1:5],steady=len(sys.argv)==6).run_cycles(),sort_keys=True))
