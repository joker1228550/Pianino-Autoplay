#!/usr/bin/env python3
"""Exercise actual closed native octave field, UIA and unchanged native popup."""
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import sys
import time
import traceback
from accessibility_window import Client
from browser_receipt import require
from studio_owner_workflow_window import Proof
from midi_import_settings_window import Panel, CLASS, MODE, OCTAVE, CANCEL
import recognition_window as win
from neon_dropdown_receipt import SCHEMA, read

class ComboInfo(C.Structure):
    _fields_ = [("size",W.DWORD),("item",W.RECT),("button",W.RECT),("state",W.DWORD),
                ("combo",W.HWND),("edit",W.HWND),("list",W.HWND)]

get_info = win.api("GetComboBoxInfo", W.BOOL, W.HWND, C.POINTER(ComboInfo))

class Dropdown(Proof):
    def run(self):
        work = self.output.parent / "owned-dropdown"
        work.mkdir()
        (work / "Music").mkdir()
        profile = work / "midi-import-settings.v1"
        self.extra_environment = {"PIANINO_MIDI_IMPORT_PROFILE":str(profile)}
        self.evidence.update(schema=SCHEMA,route="dropdown",settings_unwritten=False)
        self.launch(work,work/"desktop-settings.v1")
        self.evidence["pid"] = self.process.pid
        self.client = Client(self.output,self.evidence,startup_timeout=45)
        self.call("studio-bind","bind",pid=self.process.pid,hwnd=int(self.hwnd))
        self.invoke("studio.controls")
        self.until("controls",lambda r:"controls.find" in r)
        self.invoke("controls.find")
        self.call("search","set-value",id="controls.find",text="импорт октава")
        self.until("search result",lambda r:"controls.open-midi-import" in r)
        self.invoke("controls.open-midi-import")
        self.wait(lambda:len(self.ui.find(self.process,CLASS))==1,"actual native MIDI import")
        hwnd=self.ui.find(self.process,CLASS)[0]
        panel=Panel(self.process,hwnd)
        self.call("native-bind","bind-native-settings",pid=self.process.pid,hwnd=int(hwnd))
        control=panel.control(OCTAVE)
        def selected():
            return panel.message(control,0x147)
        def info():
            value=ComboInfo()
            value.size=C.sizeof(value)
            require(get_info(control,C.byref(value)) and value.combo==control and value.list,
                    "Native combo ownership")
            return value
        def capture(name):
            value=info()
            origin,box=W.POINT(),W.RECT()
            require(win.client_to_screen(hwnd,C.byref(origin)) and win.get_rect(control,C.byref(box)),
                    "Actual closed field coordinates")
            l,t=box.left-origin.x,box.top-origin.y
            a=value.button
            row=panel.capture(self.output/name)
            row["arrow"]=[l+a.left,t+a.top,l+a.right,t+a.bottom]
            self.evidence["captures"].append(row)
        if not panel.enabled(OCTAVE):
            panel.click(MODE)
            self.wait(lambda:panel.enabled(OCTAVE),"manual draft octave enabled")
        self.call("focus-octave","focus",id=str(OCTAVE))
        node=self.call("octave-native-node","node",id=str(OCTAVE))["result"]
        require(node["control_type"]==50003 and 10005 in node["patterns"] and node["focused"],
                "Real native ComboBox focus/ExpandCollapse")
        self.evidence["selection_before"]=selected()
        require(0<=selected()<6,"Unexpected initial fixture octave")
        capture("dropdown-initial.png")
        for msg,flags in ((0x100,1),(0x101,1|(1<<30)|(1<<31))):
            require(self.ui.post(control,msg,0x28,flags),"Native owned arrow key")
        self.wait(lambda:selected()==self.evidence["selection_before"]+1,"Native selection changed")
        self.evidence["selection_after"]=selected()
        self.evidence["draft_octave"]=panel.message(hwnd,0x817b,4)
        require(self.evidence["draft_octave"]==selected()-3,"Draft differs from native selection")
        capture("dropdown-selected.png")
        panel.message(control,0x14f,1)
        self.wait(lambda:panel.message(control,0x157)!=0,"actual native popup")
        value=info()
        pid=W.DWORD()
        require(win.window_pid(value.list,C.byref(pid)) and pid.value==self.process.pid
                and win.is_visible(value.list),"Popup escaped actual native owner")
        self.evidence.update(popup_open=True,popup_pid=pid.value)
        panel.message(control,0x14f,0)
        self.wait(lambda:panel.message(control,0x157)==0,"native popup closed")
        self.evidence["popup_closed"]=True
        panel.click(MODE)
        self.wait(lambda:not panel.enabled(OCTAVE),"Automatic draft disables field")
        capture("dropdown-disabled.png")
        panel.click(CANCEL)
        self.wait(lambda:not self.ui.is_window(hwnd),"native Cancel")
        require(not profile.exists(),"Cancel wrote octave profile")
        self.evidence["settings_unwritten"]=True
        self.call("studio-rebind","bind",pid=self.process.pid,hwnd=int(self.hwnd))
        self.invoke("controls.cancel")
        self.until("return Studio",lambda r:"studio.game" in r)
        self.idle("unchanged local source")
        self.client.finish()
        self.client=None
        self.close()
        self.evidence["passed"]=True

if __name__=="__main__":
    proof=Dropdown(*sys.argv[1:],"performance")
    try:
        proof.run()
    except BaseException:
        proof.evidence["failure"]=traceback.format_exc()
        raise
    finally:
        if proof.client is not None:
            proof.client.cleanup()
        if proof.process is not None and proof.process.poll() is None:
            proof.process.kill()
            proof.process.wait(timeout=10)
        (proof.output/"dropdown.json").write_text(json.dumps(proof.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(read(proof.output,proof.evidence["commit"],proof.exe),sort_keys=True))
