#!/usr/bin/env python3
"""Bounded real-window repeat proof. No force-Finished or physical output.

Usage: playback_repeat_window.py EXE BANK MIDI OUTPUTDIR COMMIT
The original MIDI argument binds the parent proof; two tiny retained MIDI files
belong solely to this scenario. All profile conflicts are owned fixture bytes.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from accessibility_window import Client
from accessibility_receipt import parse_json, require
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
import recognition_window as native
from playback_repeat_receipt import (
    BUTTONS, BUTTON_BOUNDS, CORRUPT, EXTRA_KEYS, FILES, HOLD_MS, MIDI_A, MIDI_B,
    PANEL_CAPTION, PANEL_CLASS, PANEL_EXPECTED, PANEL_LABELS, PLAYER_KEYS, PROFILE_OFF,
    PROFILE_ON, QUERY, REVIEW_OFF, REVIEW_ON, ROOT, SCHEMA, SENTINEL, SOURCE_FILES,
    SUBDIR, WHOLE, MIDDLE, library_files, panel_state, parent_regressions, verify,
)

get_owner = native.api("GetWindow", W.HWND, W.HWND, W.UINT)
get_style = native.api("GetWindowLongPtrW", C.c_ssize_t, W.HWND, C.c_int)


class GuiThreadInfo(C.Structure):
    _fields_=[("size",W.DWORD),("flags",W.DWORD),("active",W.HWND),("focus",W.HWND),
              ("capture",W.HWND),("menu",W.HWND),("move",W.HWND),("caret",W.HWND),("rect",W.RECT)]


gui_thread_info=native.api("GetGUIThreadInfo",W.BOOL,W.DWORD,C.POINTER(GuiThreadInfo))


class Panel(native.Window):
    def __init__(self, proof, hwnd):
        self.proof, self.hwnd, self.process = proof, hwnd, proof.process
        self.layout_dpi, self.clicks = None, 0

    def geometry(self):
        ui = self.proof.ui
        rect, pid = W.RECT(), W.DWORD()
        require(ui.pid(self.hwnd,C.byref(pid)) and pid.value==self.process.pid
                and int(get_owner(self.hwnd,4) or 0)==int(self.proof.hwnd), "repeat native owner changed")
        require(ui.get_client(self.hwnd,C.byref(rect)) and (rect.right,rect.bottom)==(680,430)
                and ui.get_dpi(self.hwnd)==96,"repeat native client geometry differs")
        return dict(client=[680,430],dpi=96)

    def metric(self,key):
        return self.proof.ui.message(self.hwnd,0x817d,key)

    def read(self):
        self.geometry()
        ui=self.proof.ui
        klass=C.create_unicode_buffer(128)
        require(ui.class_name(self.hwnd,klass,len(klass)),"repeat native class vanished")
        labels,pids,bounds,enabled,handles={},{},{},{},{}
        origin=W.POINT()
        require(native.client_to_screen(self.hwnd,C.byref(origin)),"repeat origin unavailable")
        for ident in PANEL_LABELS:
            control=ui.child(self.hwnd,ident)
            pid=W.DWORD()
            require(control and ui.pid(control,C.byref(pid)) and pid.value==self.process.pid,"foreign repeat child")
            labels[str(ident)],pids[str(ident)]=ui.text(control),pid.value
            handles[str(ident)]=int(control)
            if ident in BUTTONS:
                rect=W.RECT()
                require(ui.get_rect(control,C.byref(rect)),"repeat child bounds unavailable")
                bounds[str(ident)]=[rect.left-origin.x,rect.top-origin.y,rect.right-rect.left,rect.bottom-rect.top]
                enabled[str(ident)]=bool(ui.enabled(control))
        return dict(hwnd=int(self.hwnd),pid=self.process.pid,owner_hwnd=int(get_owner(self.hwnd,4) or 0),
            **{"class":klass.value},caption=ui.text(self.hwnd),client=[680,430],dpi=96,
            visible=bool(ui.visible(self.hwnd)),owner_enabled=bool(ui.enabled(self.proof.hwnd)),
            client_origin=[origin.x,origin.y],labels=labels,child_pids=pids,child_hwnds=handles,bounds=bounds,enabled=enabled,
            values={str(k):self.metric(k) for k in range(1,11)},
            check=ui.message(ui.child(self.hwnd,1001),0xf0),style=get_style(ui.child(self.hwnd,1001),-16))


class Proof(NativeProof):
    def __init__(self,exe,bank,midi,output,commit):
        self.exe,self.bank,self.midi=(Path(p).resolve(strict=True) for p in (exe,bank,midi))
        parent=Path(output).resolve(strict=True)
        self.output=parent/SUBDIR
        require(not self.output.exists(),"repeat output already exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}",commit),"repeat exact commit required")
        self.ui,self.process,self.hwnd,self.panel,self.client=Win32(),None,None,None,None
        self.waiting_for,self.expected,self.started="initialization",{},time.monotonic()
        main_raw=(parent/"window-check.json").read_bytes()
        main=parse_json(main_raw)
        parent_regressions(main)
        self.evidence=dict(schema=SCHEMA,commit=commit,passed=False,clean_exits=0,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),main_window_bound=True,
            main_window_sha256=sha256(main_raw).hexdigest(),fixture_clocked_output=True,
            physical_input=False,physical_sound=False,physical_game=False,narrator_manual=False,
            production_acceptance=False,diagnostic_only=False,forced_completion=False,queued_worker_race_claim=False,
            source_files=[],processes=[],process_exits=[],commands=[],observations=[],captures=[],files=[],
            keyboard=[],clicks=[],holds=[])
        require(all(self.evidence[k]==main.get(k) for k in ("commit","exe_sha256","bank_sha256","midi_sha256")),
                "repeat parent build differs")
        for name in SOURCE_FILES:
            raw=(ROOT/name).read_bytes()
            require(raw==subprocess.check_output(["git","show",f"{commit}:{name}"],cwd=ROOT),"uncommitted repeat source: "+name)
            self.evidence["source_files"].append(dict(file=name,sha256=sha256(raw).hexdigest()))

    def prepare(self,work):
        self.work=work
        self.profile_dir=work/"LocalAppData/PianinoStudio/NeonPreview"
        self.profile_dir.mkdir(parents=True)
        self.profile=self.profile_dir/"playback-settings.v1"
        self.review=self.profile_dir/"settings-review.v1"
        self.writer=self.profile.with_name(self.profile.name+".writing")
        self.review.write_bytes(REVIEW_ON)
        self.source_a=work/"source-a.mid"
        self.source_b=work/"source-b.mid"
        self.source_a.write_bytes(MIDI_A)
        self.source_b.write_bytes(MIDI_B)
        self.dropdir=work/"drops"
        self.dropdir.mkdir()
        (self.dropdir/"Этюд 🎵.mid").write_bytes(MIDI_B)
        self.library=work/"Music"
        for relative,raw in library_files().items():
            path=self.library/relative
            path.parent.mkdir(parents=True,exist_ok=True)
            path.write_bytes(raw)
        # Files are retained only from actual scenario input/output paths.
        self.retained={"source-a.mid":self.source_a,"source-b.mid":self.source_b,"review-on.v1":self.review,
                       "library-before.pnlib":self.library/"music.pnlib","queue-before.pnq":self.library/"queue.pnq"}
        for name in ("source-a.mid","source-b.mid","review-on.v1"):
            self.retain(self.retained[name],name)

    def launch(self,label,training=False):
        env={k:v for k,v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(self.work/"LocalAppData"),PIANINO_PLAYBACK_PROFILE=str(self.profile),
            PIANINO_LIBRARY_DIR=str(self.library),PIANINO_RECOVERY_DIR=str(self.work/"Versions"),
            PIANINO_OFFLINE_METADATA="1",PIANINO_DROP_DIR=str(self.dropdir),
            PIANINO_DIRECT_CLIENT_FRAME=str(self.work/"direct.bgra"),PIANINO_CLIENT_FRAME=str(self.work/"submitted.bgra"))
        args=[str(self.exe),"--ci","--extended-keys"]
        if training:
            args += ["--layout","studio","--part","easy"]
        args += [str(self.bank),str(self.source_a)]
        self.process=subprocess.Popen(args,cwd=self.exe.parent,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        self.label=label
        self.wait(lambda:bool(self.ui.find(self.process,MAIN_CLASS)),"repeat owned window",20)
        windows=self.ui.find(self.process,MAIN_CLASS)
        require(len(windows)==1,"ambiguous repeat window")
        self.hwnd=windows[0]
        self.wait(lambda:self.metric(695)==3 and self.metric(697)==1 and not self.metric(690),"repeat document startup",20)
        self.resize()
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=label,pid=self.process.pid,hwnd=int(self.hwnd)))
        if self.client is None:
            self.client=Client(self.output,self.evidence)
        self.call("bind_"+label,"bind",hwnd=int(self.hwnd),pid=self.process.pid)

    def owned(self):
        require(self.process.poll() is None and self.ui.find(self.process,MAIN_CLASS)==[self.hwnd],"repeat main ownership changed")

    def call(self,label,op,**kwargs):
        self.waiting_for=label
        return self.client.call(label,op,**kwargs)

    def invoke(self,label,identity):
        return self.call(label,"invoke",id=identity)

    def press(self,label,key,panel=False):
        self.owned()
        target=self.ui.child(self.panel.hwnd,1001) if panel else self.hwnd
        pid=W.DWORD()
        require(target and self.ui.pid(target,C.byref(pid)) and pid.value==self.process.pid,
                "repeat keyboard target belongs to another process")
        self.evidence["keyboard"].append(dict(label=label,key=key,target="panel" if panel else "main",
            control_id=1001 if panel else 0,pid=self.process.pid,main_hwnd=int(self.hwnd),hwnd=int(target),physical=False,
            message="PostMessage/WM_KEYDOWN/WM_KEYUP" if panel else "WM_KEYDOWN/WM_KEYUP"))
        if panel:
            for msg,flags in ((0x100,1),(0x101,1|(1<<30)|(1<<31))):
                require(self.ui.post(target,msg,key,flags),"repeat native key queue refused")
        else:
            super().key(key)

    def pointer(self,label,x,y):
        self.owned()
        self.evidence["clicks"].append(dict(label=label,x=x,y=y,pid=self.process.pid,hwnd=int(self.hwnd),physical=False))
        super().click(x,y)

    def player(self,selector=0):
        return {str(k):self.metric(k,selector) for k in PLAYER_KEYS}

    def observe(self,step,expected=None,selector=0,panel_expected=None,values=None,seconds=10):
        expected,values=expected or {},values or {}
        def reached():
            return (all(self.metric(k,selector)==v for k,v in expected.items())
                    and all(self.metric(k)==v for k,v in values.items())
                    and (panel_expected is None or all(self.panel.metric(k)==v for k,v in panel_expected.items())))
        self.wait(reached,step,seconds,dict(expected))
        self.owned()
        origin=W.POINT()
        require(native.client_to_screen(self.hwnd,C.byref(origin)),"repeat client origin unavailable")
        row=dict(step=step,process=self.label,pid=self.process.pid,hwnd=int(self.hwnd),
            client_origin=[origin.x,origin.y],
            window_title=self.ui.text(self.hwnd),
            ms=int((time.monotonic()-self.started)*1000),player=self.player(),audition=self.player(1),
            values={str(k):self.metric(k) for k in EXTRA_KEYS},owner_enabled=bool(self.ui.enabled(self.hwnd)),
            profile_sha256=sha256(self.profile.read_bytes()).hexdigest() if self.profile.exists() else None,
            source_a_sha256=sha256(self.source_a.read_bytes()).hexdigest(),
            source_b_sha256=sha256(self.source_b.read_bytes()).hexdigest(),panel=self.panel.read() if self.panel else None)
        if self.writer.exists():
            row["writer_sha256"]=sha256(self.writer.read_bytes()).hexdigest()
        if self.panel:
            response=self.call(step+"_checkbox","node",id="1001")
            row["uia_command"]=len(self.evidence["commands"])
            require(response["result"]["toggle"]==row["panel"]["check"],"repeat checkbox UIA/native mismatch")
            panel_state(row,PANEL_EXPECTED[step],self.process.pid,int(self.hwnd))
        self.evidence["observations"].append(row)
        return row

    def hold(self,first,last,milliseconds=HOLD_MS,selector=0,queue=False):
        before=self.evidence["observations"][-1]
        require(before["step"]==first,"repeat hold detached from observation")
        original=(before["values"]["215"],before["values"]["212"]) if queue else before["audition" if selector else "player"]
        started=time.monotonic()
        samples=0
        while (time.monotonic()-started)*1000 < milliseconds+25:
            self.owned()
            actual=(self.metric(215),self.metric(212)) if queue else self.player(selector)
            require(actual==original,"repeat advanced during pause/stop/finished hold: "+last)
            samples+=1
            time.sleep(.035)
        self.evidence["holds"].append(dict(**{"from":first,"to":last},minimum_ms=milliseconds,samples=samples,unchanged=True))
        return self.observe(last)

    def open_panel(self,step):
        require(self.panel is None and self.ui.enabled(self.hwnd),"repeat owner unavailable")
        self.invoke(step+"_controls","studio.controls")
        self.wait(lambda:self.metric(120)==1,"repeat controls open")
        self.invoke(step+"_find","controls.find")
        self.wait(lambda:self.metric(133)==1,"repeat search enabled")
        self.call(step+"_query","set-value",id="controls.find",text=QUERY)
        self.wait(lambda:self.metric(132)==0 and self.metric(135)==1 and self.metric(137)==5 and self.metric(139)==0,
                  "repeat setting search exact destination")
        self.invoke(step+"_open","controls.open-playback")
        self.wait(lambda:len(self.ui.find(self.process,PANEL_CLASS))==1,"repeat settings native open")
        self.panel=Panel(self,self.ui.find(self.process,PANEL_CLASS)[0])
        self.call(step+"_bind","bind-native-settings",hwnd=int(self.panel.hwnd),pid=self.process.pid)
        return self.observe(step,panel_expected={9:1 if step=="corrupt_ready" else 0})

    def close_panel(self,label):
        hwnd=self.panel.hwnd
        self.invoke(label+"_cancel","1005")
        self.wait(lambda:not self.ui.is_window(hwnd) and self.ui.enabled(self.hwnd),"repeat Cancel restores owner")
        self.panel=None
        self.call(label+"_main","bind",hwnd=int(self.hwnd),pid=self.process.pid)
        self.invoke(label+"_close_controls","controls.cancel")
        self.wait(lambda:self.metric(120)==0,"repeat controls closed")

    def frame(self,name):
        observation=self.evidence["observations"][-1]
        if self.panel:
            row=self.panel.capture(self.output/name)
            row.update(capture="PrintWindow/owned native repeat settings",dpi=96)
            self.evidence["captures"].append(row)
            hwnd=self.panel.hwnd
        else:
            super().capture(name)
            row=self.evidence["captures"][-1]
            hwnd=self.hwnd
        row.update(step=observation["step"],pid=self.process.pid,hwnd=int(hwnd),bytes=(self.output/name).stat().st_size)

    def retain(self,path,name):
        require(name in FILES and path.read_bytes()==FILES[name],"unexpected repeat retained bytes: "+name)
        require(not (self.output/name).exists(),"duplicate repeat evidence file")
        super().retain(path,name)

    def close(self):
        pid,label=self.process.pid,self.label
        super().close()
        self.evidence["process_exits"].append(dict(label=label,pid=pid,code=0))

    def natural(self,prefix,count=0,selector=0,bounds=WHOLE):
        word={0:"started",1:"cycle_one",2:"cycle_two",3:"cycle_three"}[count]
        return self.observe(prefix+"_"+word,{740:2,742:1,743:count,744:1,745:bounds[0],746:bounds[1]},selector)

    def run(self,work):
        self.prepare(work)
        self.launch("ordinary")
        self.observe("defaults",{740:0,741:0,742:0,747:0},values={748:0})
        self.invoke("data_controls","studio.controls")
        self.wait(lambda:self.metric(120)==1,"repeat Data controls")
        self.invoke("data_find","controls.find")
        self.wait(lambda:self.metric(133)==1,"repeat Data search")
        self.call("data_query","set-value",id="controls.find",text=QUERY)
        self.wait(lambda:self.metric(137)==5,"repeat search destination")
        self.invoke("data_exit_search","controls.cancel")
        self.wait(lambda:self.metric(133)==0,"repeat search exit")
        self.invoke("data_group","controls.group.13")
        self.wait(lambda:self.metric(134)==13,"repeat direct Data group")
        self.call("data_menu_node","node",id="controls.open-playback")
        self.observe("data_menu",values={120:1,133:0,134:13,139:0})
        self.frame("data-menu.png")
        self.invoke("data_close","controls.cancel")
        self.wait(lambda:self.metric(120)==0,"repeat Data menu closed")
        self.open_panel("legacy_review")
        self.call("keyboard_focus","focus",id="1001")
        self.press("keyboard_space",32,panel=True)
        self.observe("keyboard_on",panel_expected={3:1,5:1})
        self.press("keyboard_tab",9,panel=True)
        def tab_processed():
            pid=W.DWORD()
            thread=self.ui.pid(self.panel.hwnd,C.byref(pid))
            info=GuiThreadInfo()
            info.size=C.sizeof(info)
            return (pid.value==self.process.pid and gui_thread_info(thread,C.byref(info))
                    and info.focus==self.ui.child(self.panel.hwnd,1006))
        self.wait(tab_processed,"native repeat Tab reaches Reset")
        self.call("keyboard_tab_focus","node",id="1006")
        self.call("uia_toggle_off","toggle",id="1001")
        self.observe("uia_off",panel_expected={3:0,5:0})
        self.call("modal_main_bind","bind",hwnd=int(self.hwnd),pid=self.process.pid)
        response=self.call("modal_main_refused","invoke",id="controls.cancel",allow_error=True)
        require(response.get("ok") is False and response.get("hresult")==-2147220992,"disabled owner accepted Invoke")
        self.call("modal_panel_bind","bind-native-settings",hwnd=int(self.panel.hwnd),pid=self.process.pid)
        self.observe("modal_refused",values={120:1},panel_expected={3:0,9:0})
        self.invoke("legacy_import","1003")
        self.observe("legacy_draft",panel_expected={3:1,7:1})
        self.frame("legacy-draft.png")
        self.close_panel("legacy")
        self.observe("cancelled",{740:0,741:0},values={748:0})
        require(not self.profile.exists(),"repeat Cancel wrote profile")

        self.open_panel("save_ready")
        self.invoke("save_import","1003")
        self.observe("save_draft",panel_expected={3:1,7:1,9:0})
        self.writer.write_bytes(SENTINEL)
        self.invoke("blocked_save","1004")
        self.observe("save_refused",panel_expected={8:0,9:1})
        require(not self.profile.exists() and self.writer.read_bytes()==SENTINEL,"failed save changed owned conflict")
        self.retain(self.writer,"writer.v1")
        self.writer.unlink()
        self.invoke("successful_save","1004")
        self.observe("saved_on",panel_expected={3:1,4:1,8:1,9:0},values={748:1})
        self.retain(self.profile,"saved-on.v1")
        self.close_panel("saved")
        self.observe("before_start",{740:0,741:0,742:0,747:0},values={748:1})

        self.invoke("whole_play","studio.play")
        self.natural("whole")
        self.natural("whole",1)
        self.frame("whole-cycle.png")
        self.press("duplicate_f2",113)
        self.observe("duplicate_start",{740:2,742:1,744:1})
        self.press("whole_pause",114)
        self.observe("whole_paused",{740:3,744:1})
        self.hold("whole_paused","whole_pause_held",250)
        self.press("whole_resume",114)
        self.observe("whole_resumed",{740:2,744:1})
        self.natural("whole",2)
        self.profile.write_bytes(PROFILE_OFF)
        self.retain(self.profile,"saved-off.v1")
        self.observe("default_changed_live",{740:2,742:1,744:1},values={748:0})
        self.natural("whole",3)
        self.press("whole_stop",115)
        self.observe("stop_requested",{744:0})
        self.observe("whole_stopped",{740:4,744:0})
        self.hold("whole_stopped","whole_stop_held")
        self.invoke("off_play","studio.play")
        self.observe("off_started",{740:2,742:0,743:0,744:0})
        self.observe("off_finished",{740:5,742:0,743:1,744:0})
        self.hold("off_finished","off_held")

        self.open_panel("range_settings")
        self.call("range_toggle","toggle",id="1001")
        self.observe("range_draft",panel_expected={3:1,4:0,5:1,7:0})
        self.invoke("range_save","1004")
        self.observe("range_saved",panel_expected={3:1,4:1,8:1,9:0},values={748:1})
        self.close_panel("range")
        self.invoke("source_open","studio.source")
        self.wait(lambda:self.metric(30)==1,"source opened for captured selection")
        self.invoke("source_pick","source.command.4352")
        self.wait(lambda:self.metric(60)==1,"source selection opened")
        self.pointer("selection_clear",776,312)
        self.wait(lambda:self.metric(60)==0,"source selection cleared")
        self.pointer("selection_middle",55,203)
        self.observe("middle_selected",values={60:1,83:2,43:0})
        self.pointer("range_play",427,86)
        self.natural("range",selector=1,bounds=MIDDLE)
        self.natural("range",1,selector=1,bounds=MIDDLE)
        self.frame("selected-cycle.png")
        self.pointer("range_pause",552,86)
        self.observe("range_paused",{740:3,744:1},1)
        self.hold("range_paused","range_pause_held",250,selector=1)
        self.pointer("range_resume",552,86)
        self.observe("range_resumed",{740:2,744:1},1)
        self.natural("range",2,selector=1,bounds=MIDDLE)
        self.pointer("selection_all",776,268)
        self.observe("selection_changed",{740:-1},1,values={60:3,83:7,43:0})
        self.pointer("all_play",427,86)
        self.natural("all",selector=1)
        self.natural("all",1,selector=1)
        self.pointer("range_stop",654,86)
        self.observe("range_stopped",{740:-1},1,values={43:0})
        self.press("selection_back",27)
        self.wait(lambda:self.metric(60)==-1,"selection closed")
        self.press("source_back",27)
        self.wait(lambda:self.metric(30)==0,"source closed")
        self.invoke("replacement_play","studio.play")
        self.observe("replacement_started",{740:2,742:1,743:0,744:1})
        self.press("replacement_stop",115)
        self.observe("replacement_stopped",{744:0})
        # Stop cancels the generation immediately. The document command also
        # requires the owner to have published the worker's terminal phase;
        # it intentionally refuses while its ordinary Studio view is busy.
        # Wait on the existing read-only caption, never dispatch a fake timer.
        self.wait(lambda:self.metric(740)==4 and self.ui.text(self.hwnd)=="Pianino Studio | M1 | Stopped",
                  "stopped worker published by the ordinary Studio owner")
        self.observe("replacement_ready",{740:4,744:0})
        result=self.ui.message(self.hwnd,0x8157,1)
        self.evidence["document_drop"]=dict(pid=self.process.pid,hwnd=int(self.hwnd),message=0x8157,
            fixture=1,source_sha256=sha256(MIDI_B).hexdigest(),ordinary_dropfiles=True,
            ready_observation="replacement_ready",result=result)
        require(result==1,f"ordinary document drop refused: result={result}")
        self.observe("document_replaced",{740:0,741:0,742:0,747:0},values={70:2,71:72,30:0},seconds=20)
        self.hold("document_replaced","replacement_held")
        self.close()

        self.launch("restart")
        self.observe("restart_no_autoplay",{740:0,741:0,742:0,747:0},values={748:1})
        self.hold("restart_no_autoplay","restart_held")
        self.open_panel("reset_ready")
        self.invoke("reset_draft_action","1006")
        self.observe("reset_draft",panel_expected={3:0,4:1,5:1,7:0})
        self.close_panel("reset")
        self.observe("reset_cancelled",{740:0,741:0},values={748:1})
        self.open_panel("source_ready")
        self.invoke("source_import","1003")
        self.observe("source_draft",panel_expected={3:1,7:1,9:0})
        self.review.write_bytes(REVIEW_OFF)
        self.retain(self.review,"review-off.v1")
        self.invoke("changed_source_save","1004")
        self.observe("source_refused",panel_expected={7:1,8:0,9:1})
        self.frame("source-refused.png")
        require(self.profile.read_bytes()==PROFILE_ON and self.review.read_bytes()==REVIEW_OFF,"source-CAS changed files")
        self.close_panel("source")
        self.review.write_bytes(REVIEW_ON)
        self.open_panel("cas_ready")
        self.call("cas_toggle","toggle",id="1001")
        self.observe("cas_draft",panel_expected={3:0,5:1,9:0})
        self.profile.write_bytes(PROFILE_OFF)
        self.retain(self.profile,"competing-off.v1")
        self.invoke("competing_save","1004")
        self.observe("cas_refused",panel_expected={8:0,9:1},values={748:0})
        require(self.profile.read_bytes()==PROFILE_OFF,"current-CAS overwrote another revision")
        self.close_panel("cas")
        self.profile.write_bytes(CORRUPT)
        self.open_panel("corrupt_ready")
        self.frame("corrupt-settings.png")
        response=self.call("corrupt_toggle_refused","toggle",id="1001",allow_error=True)
        require(response.get("ok") is False and response.get("hresult")==-2147220992,"corrupt repeat checkbox accepted UIA Toggle")
        self.call("corrupt_cancel_focus","focus",id="1005")
        self.observe("corrupt_refused",panel_expected={2:0,3:-1,4:-1,9:1})
        self.close_panel("corrupt")
        self.observe("corrupt_cancelled",values={748:-1,749:1})
        self.retain(self.profile,"corrupt.v1")
        self.profile.write_bytes(PROFILE_ON)
        for name in ("queue-before.pnq","library-before.pnlib"):
            self.retain(self.retained[name],name)
        self.invoke("queue_library","studio.music")
        self.wait(lambda:self.metric(190)==1 and self.metric(191)==2,"repeat independent owned library")
        self.pointer("queue_open",735,32)
        self.observe("queue_ready",values={210:1,211:2,212:0,215:0,216:0,219:0})
        self.pointer("queue_play",780,472)
        self.observe("queue_first",values={212:1,215:2,216:0,219:0})
        self.observe("queue_second",values={212:2,215:2,216:0,219:0})
        self.observe("queue_finished",values={212:2,215:5,216:0,219:0})
        self.hold("queue_finished","queue_held",queue=True)
        require((self.library/"music.pnlib").read_bytes()==FILES["library-before.pnlib"],"queue changed library identity")
        self.press("queue_back",27)
        self.wait(lambda:self.metric(210)==0,"repeat queue closed")
        self.press("music_back",27)
        self.observe("queue_closed",values={190:0})
        self.close()

        self.launch("training",training=True)
        self.observe("training_ready",{740:0,741:0,742:0,747:0},values={748:1})
        self.invoke("training_play","studio.play")
        self.observe("training_started",{740:2,742:0,743:0,744:0})
        self.observe("training_finished",{740:5,742:0,743:1,744:0})
        self.hold("training_finished","training_held")
        self.close()
        self.client.finish()
        self.client=None
        require(self.profile.read_bytes()==PROFILE_ON and self.review.read_bytes()==REVIEW_ON,
                "repeat final profile/source changed")
        require(self.source_a.read_bytes()==MIDI_A and self.source_b.read_bytes()==MIDI_B
                and (self.dropdir/"Этюд 🎵.mid").read_bytes()==MIDI_B,"repeat changed MIDI originals")
        # Retention order is part of the public reader contract, independent of
        # the point at which each actual file was produced and copied.
        self.evidence["files"].sort(key=lambda r:list(FILES).index(r["file"]))

    def failure_state(self):
        state=dict(step=self.waiting_for,expected=self.expected,child_exit_code=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(player=self.player(),audition=self.player(1),values={str(k):self.metric(k) for k in EXTRA_KEYS},
                             panel=self.panel.read() if self.panel else None,window_title=self.ui.text(self.hwnd),
                             profile_exists=self.profile.exists(),
                             profile_sha256=sha256(self.profile.read_bytes()).hexdigest() if self.profile.exists() else None)
            except Exception as error:
                state["readback_error"]=str(error)
        if self.client is not None:
            state["uia_client_exit"]=self.client.process.poll()
            try:
                state["uia_stderr_tail"]=(self.output/"accessibility-client-stderr.txt").read_bytes()[-4096:].decode("utf-8",errors="replace")
            except OSError:
                pass
        return state


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("exe","bank","midi","output","commit"):
        parser.add_argument(name)
    args=parser.parse_args()
    proof=None
    work=None
    try:
        proof=Proof(args.exe,args.bank,args.midi,args.output,args.commit)
        # Keep fixture files alive through failure readback and process cleanup.
        # Otherwise a missing temporary profile misleadingly reads as default
        # false while reporting an earlier, unrelated native failure.
        work=tempfile.TemporaryDirectory(prefix="pianino-repeat-")
        proof.run(Path(work.name))
        proof.evidence["passed"]=True
        (proof.output/"check.json").write_text(json.dumps(proof.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
        summary=verify(proof.output,proof.exe,args.commit)
        print("PIANINO_PLAYBACK_REPEAT_PASS "+json.dumps(summary,ensure_ascii=False))
    except BaseException as error:
        if proof is not None:
            proof.evidence["passed"]=False
            proof.evidence["failure"]=dict(error=f"{type(error).__name__}: {error}",**proof.failure_state())
            print("PIANINO_PLAYBACK_REPEAT_FAILURE "+json.dumps(proof.evidence["failure"],ensure_ascii=False),flush=True)
        raise
    finally:
        if proof is not None:
            if proof.client is not None:
                proof.client.cleanup()
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill()
                proof.process.wait(timeout=10)
            (proof.output/"check.json").write_text(json.dumps(proof.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
        if work is not None:
            work.cleanup()


if __name__=="__main__":
    main()
