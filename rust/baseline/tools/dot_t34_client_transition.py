"""Exact 50-cycle search-only UIA comparison with/without midpoint client Quit.
Pure diagnostics: unchanged provider, no native modal, no T34 acceptance.
"""
import json
from pathlib import Path
import sys
import time
from dot_t34_isolation import Isolation
from diagnostic_export_window import CLASS
from portable_mixed_soak import Resources,resource_summary
from diagnostic_handle_types import OwnedHandleTypes,calibrate_known_types
from accessibility_receipt import require

class Matched(Isolation):
    def __init__(self,*args,restart,midpoint=None):
        super().__init__(*args,arm="uia-search")
        self.restart=restart
        self.midpoint=midpoint

    def run_matched(self):
        self.launch_base()
        handle=self.ui.open_process(0x00101410,False,self.host.process.pid)
        require(handle and self.ui.process_id(handle)==self.host.process.pid,"owned resource observer")
        try:
            resources=Resources(handle);types=OwnedHandleTypes(handle)
            def sample():
                self.owned()
                return dict(**resources.sample(),handle_types=types.sample(),
                    providers={name:self.host.metric(984+i) for i,name in enumerate(
                    ("created","dropped","disconnected","disconnect_failed","registry","retired","last_error"))})
            def concise(v):
                return dict(handles=v["handles"],user=v["user_objects"],gdi=v["gdi"],
                     private_bytes=v["private_bytes"],handle_types=v["handle_types"],providers=v["providers"])
            self.evidence["baseline"]=sample()
            transition={}
            schedule={}
            for index in range(1,51):
                if index==26:
                    origin=time.monotonic()
                    def at(label):
                        offset=round((time.monotonic()-origin)*1000)
                        transition[label]=dict(elapsed_ms=offset,**concise(sample()))
                        schedule[label]=offset
                    at("before")
                    if self.restart:
                        self.client.finish()
                        self.client=None
                        at("post_quit")
                        time.sleep(.15)
                        at("post_quit_quiet")
                        folder=self.output/"client-2";folder.mkdir()
                        self.evidence["client2"]=dict(commands=[])
                        self.new_client(folder,self.evidence["client2"])
                        at("new_helper_ready_unbound")
                        time.sleep(.15)
                        at("new_helper_quiet150")
                        time.sleep(.35)
                        at("new_helper_quiet500")
                    else:
                        require(self.midpoint and set(self.midpoint)=={
                          "before","post_quit","post_quit_quiet","new_helper_ready_unbound",
                          "new_helper_quiet150","new_helper_quiet500"},"restart timeline required")
                        for label in ("post_quit","post_quit_quiet","new_helper_ready_unbound",
                                      "new_helper_quiet150","new_helper_quiet500"):
                            remaining=origin+self.midpoint[label]/1000-time.monotonic()
                            if remaining>0:time.sleep(remaining)
                            at(label)
                            require(abs(schedule[label]-self.midpoint[label])<=250,"matched quiet sample timing drift")
                        require(self.client.process.poll() is None,"continuous helper exited at transition")
                    require(self.host.metric(120)==1 and self.host.metric(133)==0 and not self.ui.find(self.host.process,CLASS),
                            "same quiet owner state after transition")
                self.owned()
                require(self.ui.enabled(self.host.main) and self.host.metric(120)==1 and self.host.metric(133)==0,
                        "initial settled owner")
                self.find_uia(index)
                self.evidence["actual_searches"]+=1
                self.call(f"cancel_{index}","invoke",id="controls.cancel")
                self.wait(lambda:self.host.metric(120)==1 and self.host.metric(133)==0,
                          "embedded search returned")
                require(self.client.process.poll() is None and self.ui.enabled(self.host.main)
                        and not self.ui.find(self.host.process,CLASS),"search-only no-modal owner")
                time.sleep(.15)
                row=sample()
                require(self.ui.enabled(self.host.main) and not self.ui.find(self.host.process,CLASS),"settled no-modal")
                self.evidence["cycles"].append(row)
            self.evidence["resource"]=resource_summary(self.evidence["cycles"])
            # Same post-measurement guard as prior isolation arm; not counted.
            self.find_uia(51)
            self.call("retain_result","keep",id="controls.open-diagnostics",key="stale-search")
            self.call("guard_cancel","invoke",id="controls.cancel")
            self.wait(lambda:self.host.metric(133)==0,"stale search return")
            response=self.client.call("stale_retained","retained",allow_error=True,key="stale-search")
            require(response.get("ok") is False and "ElementNotAvailableException" in str(response),"stale result available")
            require(not self.ui.find(self.host.process,CLASS) and self.ui.enabled(self.host.main),"stale result created modal")
            final_transition={"before_quit":concise(sample())}
            start=time.monotonic()
            self.client.finish();self.client=None
            final_transition["quit_elapsed_ms"]=round((time.monotonic()-start)*1000)
            final_transition["after_quit"]=concise(sample())
            time.sleep(.15);final_transition["quiet150"]=concise(sample())
            time.sleep(.35);final_transition["quiet500"]=concise(sample())
            self.host.close()
            require(self.host.process.returncode==0,"clean exit")
            require(len(self.evidence["cycles"])==50 and self.evidence["actual_searches"]==50,"50 actual cycles")
            require(len(set(self.client_ids))==(2 if self.restart else 1),"helper process geometry")
            final=self.evidence["cycles"][-1]["providers"]
            require(final["disconnect_failed"]==0 and final["retired"]==0
                    and final["created"]-final["dropped"]==final["registry"],"provider accounting")
            return dict(arm="midpoint-restart" if self.restart else "continuous-helper",
              actual_cycles=50,actual_searches=50,actual_modals=0,external_clients=len(self.client_ids),
              stale_custom_result=True,clean_exit=0,resource=self.evidence["resource"],
              providers_final=final,midpoint=transition,midpoint_schedule_ms=schedule,
              final_transition=final_transition,
              cycle25=concise(self.evidence["cycles"][24]),cycle26=concise(self.evidence["cycles"][25]),
              first_settled=concise(self.evidence["cycles"][5]),last_settled=concise(self.evidence["cycles"][-1]),
              production_acceptance=False)
        finally:
            self.ui.close_handle(handle)

def main():
    exe,bank,root,commit=sys.argv[1:]
    root=Path(root)
    calibration=calibrate_known_types()
    require(calibration["status"]=="observed","same-run calibrated handle types")
    print(json.dumps(dict(calibration=calibration)),flush=True)
    schedule=None
    for restart in (True,False):
        folder=root/("restart" if restart else "continuous");folder.mkdir()
        p=Matched(exe,bank,folder,commit,restart=restart,midpoint=schedule)
        try:
            result=p.run_matched()
            print(json.dumps(result,sort_keys=True),flush=True)
            if restart:schedule=result["midpoint_schedule_ms"]
        finally:
            if p.client:p.client.cleanup()
            if p.host:p.host.abort()
            if p.handle:p.ui.close_handle(p.handle)
if __name__=="__main__":
    main()
