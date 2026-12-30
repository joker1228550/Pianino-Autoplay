"""Two exact-product T34 diagnostic arms, not acceptance and not a product change.
A: ordinary native keyboard/pointer/standard-button route; no test UIA client.
B: genuine external UIA settings search without constructing diagnostics modal.
Both use fresh processes, 50 settled cycles, same fixed resource screen.
"""
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import sys
import time
from diagnostic_close_cycles import Cycles
from diagnostic_export_window import Panel, CLASS, IDS
from diagnostic_search import find_diagnostics
from accessibility_window import Client
from accessibility_receipt import require
import recognition_window as native
from portable_mixed_soak import Resources, resource_summary
from diagnostic_handle_types import OwnedHandleTypes,calibrate_known_types

class Isolation(Cycles):
    def __init__(self,*args,arm):
        super().__init__(*args)
        self.arm=arm
        self.command_limit=256
        self.client_ids=[]
        self.evidence["cycles"]=[]
        self.evidence["guard_count"]=0
        self.evidence["actual_searches"]=0
        self.evidence["actual_modals"]=0

    def launch_base(self):
        self.journal_root=self.output/"owned-runtime"
        self.journal_root.mkdir()
        self.host=native.HostedWindow(self.exe,self.bank,self.output/"running-studio-profile",
                      open_queue=False,diagnostics_dir=self.journal_root)
        self.handle=self.ui.open_process(0x00101000,False,self.host.process.pid)
        require(self.handle and self.ui.process_id(self.handle)==self.host.process.pid,"owned process absent")
        image,count=C.create_unicode_buffer(32768),W.DWORD(32768)
        require(self.ui.process_image(self.handle,0,image,C.byref(count))
                and Path(image.value).resolve(strict=True)==self.exe,"exact image path")
        if self.arm=="native-modal":
            # Home's ordinary tab order: 8 navigation entries then actions
            # 0..6; Controls is action 4. Fresh App.focus is None.
            for _ in range(13):
                self.host.tap(9)
            self.host.tap(13)
            self.wait(lambda:self.host.metric(120)==1,"ordinary keyboard Controls")
        else:
            self.new_client(self.output,self.evidence)
            self.call("home_bind","bind",hwnd=int(self.host.main),pid=self.host.process.pid)
            self.call("home_controls","invoke",id="home.controls")
            self.wait(lambda:self.host.metric(120)==1,"ordinary UIA Controls")
        require(self.host.metric(133)==0,"search initially not focused")

    def new_client(self,folder,evidence):
        self.client=Client(folder,evidence,startup_timeout=45)
        self.client_ids.append(self.client.process.pid)

    def find_native(self):
        width,height=self.host.logical_size()
        # Exact source canvas/shortcuts.rs Find normal rectangle
        # (w-400,73,223,34). Initial scale 100; logical size same layout.
        require(width>=850 and height>=500,"ordinary client geometry")
        self.host.click_main(width-290,90)
        self.wait(lambda:self.host.metric(133)==1,"ordinary pointer Find")
        for c in "диагностика отчёт":
            self.host.message(self.host.main,0x102,ord(c),1)
        self.wait(lambda:self.host.metric(133)==1 and self.host.metric(135)==1
                  and self.host.metric(137)==8,"ordinary typed unique diagnostics result")

    def find_uia(self,index):
        self.call(f"bind_{index}","bind",hwnd=int(self.host.main),pid=self.host.process.pid)
        find_diagnostics(self.call,self.wait,self.host.metric,
          find_label=f"find_{index}",query_label=f"query_{index}")

    def native_modal(self,index):
        self.host.tap(13)
        def locate():
            windows=self.ui.find(self.host.process,CLASS)
            if len(windows)!=1:return False
            self.panel=Panel(self,windows[0])
            return all(native.child(windows[0],ident) for ident in IDS)
        self.wait(locate,"ordinary native diagnostics open")
        self.wait(lambda:int(self.panel.metric(2))==0,"idle native diagnostics")
        self.panel.geometry()
        panel=self.panel.hwnd
        require(panel!=self.host.main and not self.ui.enabled(self.host.main),"modal owner not disabled")
        if index%10==0:
            self.ui.message(self.host.main,0x10)
            self.owned()
            require(self.ui.is_window(panel) and not self.ui.enabled(self.host.main),"owner close bypass")
            self.ui.message(panel,0x80f2,0,0)
            self.owned()
            require(self.ui.is_window(panel) and not self.ui.enabled(self.host.main),"stale close bypass")
            self.evidence["guard_count"]+=1
        # Real Win32 BUTTON (existing Window.click -> BM_CLICK).
        self.panel.click(114)
        self.wait(lambda:not self.ui.is_window(panel) and bool(self.ui.enabled(self.host.main)),
                  "native panel destroyed and owner restored")
        require(not self.ui.find(self.host.process,CLASS),"stale native dialog")
        self.evidence["actual_modals"]+=1
        require(self.host.metric(120)==1 and self.host.metric(133)==0,"settings search returned")
        self.panel=None

    def run(self):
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
            self.evidence["baseline"]=sample()
            active=self.evidence
            transition={}
            for index in range(1,51):
                if self.arm=="uia-search" and index==26:
                    transition["before_exit"]=sample()
                    self.client.finish();self.client=None
                    transition["after_exit"]=sample()
                    folder=self.output/"client-2";folder.mkdir()
                    active=dict(commands=[])
                    self.evidence["client2"]=active
                    self.new_client(folder,active)
                    transition["after_new_client"]=sample()
                self.owned()
                require(self.ui.enabled(self.host.main) and self.host.metric(120)==1 and self.host.metric(133)==0,
                        "initial settled owner state")
                if self.arm=="native-modal":
                    self.find_native()
                    self.evidence["actual_searches"]+=1
                    self.native_modal(index)
                else:
                    self.find_uia(index)
                    self.evidence["actual_searches"]+=1
                    self.call(f"cancel_{index}","invoke",id="controls.cancel")
                    self.wait(lambda:self.host.metric(120)==1 and self.host.metric(133)==0,
                              "embedded UIA search returned to Settings")
                    require(self.client.process.poll() is None and self.ui.enabled(self.host.main)
                            and not self.ui.find(self.host.process,CLASS),"UIA search-only modal exclusion")
                time.sleep(.15)
                self.owned()
                row=sample()
                require(self.ui.enabled(self.host.main) and not self.ui.find(self.host.process,CLASS),"settled no-modal")
                self.evidence["cycles"].append(row)
            self.evidence["resource"]=resource_summary(self.evidence["cycles"])
            # One post-measurement retained-provider stale guard; it is not
            # mixed into the 50 measured resource observations.
            if self.arm=="uia-search":
                self.find_uia(51)
                self.call("retain_result","keep",id="controls.open-diagnostics",key="stale-search")
                self.call("guard_cancel","invoke",id="controls.cancel")
                self.wait(lambda:self.host.metric(133)==0,"stale search return")
                response=self.client.call("stale_retained","retained",allow_error=True,key="stale-search")
                require(response.get("ok") is False and "ElementNotAvailableException" in str(response),
                        "old search result still available after retirement")
                require(not self.ui.find(self.host.process,CLASS) and self.ui.enabled(self.host.main),"stale result created modal")
                self.evidence["stale_custom_result"]=True
                transition["before_final_exit"]=sample()
                self.client.finish();self.client=None
                transition["after_final_exit"]=sample()
            self.evidence["transition"]=transition
            self.host.close()
            require(self.host.process.returncode==0,"clean exit")
            self.evidence["clean_exit"]=0
            require(len(self.evidence["cycles"])==50 and self.evidence["actual_searches"]==50,"50 actual cycles")
            if self.arm=="native-modal":
                require(self.evidence["actual_modals"]==50 and self.evidence["guard_count"]==5 and not self.client_ids,
                        "native modal route/guard/client isolation")
            else:
                require(self.evidence["actual_modals"]==0 and len(set(self.client_ids))==2 and self.evidence["stale_custom_result"],
                        "UIA search route/guard/client isolation")
            final=self.evidence["cycles"][-1]["providers"]
            require(final["disconnect_failed"]==0 and final["retired"]==0
                    and final["created"]-final["dropped"]==final["registry"],"provider accounting")
            return dict(arm=self.arm,actual_cycles=50,actual_searches=50,actual_modals=self.evidence["actual_modals"],
              modal_guards=self.evidence["guard_count"],stale_custom_result=self.evidence.get("stale_custom_result",False),
              external_clients=len(self.client_ids),clean_exit=0,resource=self.evidence["resource"],
              providers_before=self.evidence["baseline"]["providers"],providers_final=final,
              types_first=self.evidence["cycles"][5]["handle_types"],types_final=self.evidence["cycles"][-1]["handle_types"],
              client_transition={k:dict(handles=v["handles"],user=v["user_objects"],providers=v["providers"]) for k,v in transition.items()},
              production_acceptance=False)
        finally:
            self.ui.close_handle(handle)

def main():
    exe,bank,root,commit=sys.argv[1:]
    root=Path(root)
    calibration=calibrate_known_types()
    require(calibration["status"]=="observed","same-run handle calibration")
    print(json.dumps(dict(calibration=calibration)),flush=True)
    for arm in ("native-modal","uia-search"):
        folder=root/arm;folder.mkdir()
        proof=Isolation(exe,bank,folder,commit,arm=arm)
        try:
            output=proof.run()
            print(json.dumps(output,ensure_ascii=False,sort_keys=True),flush=True)
        finally:
            if proof.client:proof.client.cleanup()
            if proof.host:proof.host.abort()
            if proof.handle:proof.ui.close_handle(proof.handle)
            # No raw/UIA/private fixture evidence uploaded.
if __name__=="__main__":
    main()
