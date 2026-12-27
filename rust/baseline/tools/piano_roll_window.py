#!/usr/bin/env python3
"""Two-note owned-window pointer/keyboard editor and pending-close recovery proof.

Usage: python -B piano_roll_window.py EXE BANK OUTPUTDIR COMMIT [--standalone]
All pointer messages target the verified owned HWND; no physical input/audio,
global OS settings or replacement frames are used.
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

from accessibility_receipt import parse_json, require, tree
from accessibility_window import Client
from accessibility_versions_fixture import decode_version
from appearance_receipt import origin
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from draft_recovery_receipt import session_pin
from draft_transfer_inputs import inventory as font_inventory
from piano_roll_receipt import (ROOT, SCHEMA, SUBDIR, CI, FLAGS, METRICS, ROLL_KEYS,
    FRAMES, fixture_bytes, sources, geometry, project, pending, expected_edits,
    expected_roll, verify, negative_controls, PITCH_ZOOM_STEPS, PITCH_VIEW_KEYS,
    PITCH_FRAMES, PITCH_REFUSALS)
from score_fragment_receipt import button, owned_surface


class Proof(NativeProof):
    def __init__(self,exe,bank,output,commit,*,standalone=False):
        self.exe,self.bank=(Path(p).resolve(strict=True) for p in (exe,bank))
        parent=Path(output).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}",commit),"roll exact commit required")
        self.output=parent/SUBDIR;self.output.mkdir()
        self.midi=self.output/"roll-fixture.mid";self.midi.write_bytes(fixture_bytes())
        self.ui,self.process,self.hwnd,self.client=Win32(),None,None,None
        self.waiting_for,self.expected="initialization",{}
        self.started=time.monotonic();self.pointer_point=None
        self.evidence=dict(schema=SCHEMA,commit=commit,exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),passed=False,cleanup_errors=[],
            controller_pid=os.getpid(),clean_exits=0,processes=[],process_exits=[],commands=[],
            observations=[],baselines=[],captures=[],files=[],pointer=[],keyboard=[],capture_cancellations=[],source_files=[],
            pitch_zoom=[],pitch_zoom_frames=[],
            main_window_bound=not standalone,origin="focused-inputs" if standalone else "main-window",
            **dict.fromkeys(FLAGS,False))
        self.evidence["fixture"]=self.file_row(self.midi)
        if standalone:
            raw=(parent.parent/"inputs.json").read_bytes();inputs=parse_json(raw)
            self.evidence["worker_sha256"]=sha256(self.exe.with_name("pianino-profile.exe").read_bytes()).hexdigest()
            require(font_inventory(self.exe.parent/"fonts")==inputs.get("fonts")
                and sha256((self.exe.parent/"WebView2Loader.dll").read_bytes()).hexdigest()==inputs.get("loader_sha256"),
                "roll prepared assets differ")
            name,key="focused-inputs.json","focused_inputs"
        else:
            raw=(parent/"window-check.json").read_bytes();name,key="parent-window-check.json","parent_proof"
        retained=self.output/name;retained.write_bytes(raw);self.evidence[key]=self.file_row(retained)
        origin(self.output,self.evidence,self.exe,self.bank,commit)
        names=sources();stream=subprocess.check_output(["git","cat-file","--batch"],
            input="".join(f"{commit}:{name}\n" for name in names).encode(),cwd=ROOT)
        cursor=0
        for name in names:
            end=stream.index(b"\n",cursor);header=stream[cursor:end].split()
            require(len(header)==3 and header[1]==b"blob","uncommitted roll source: "+name)
            size=int(header[2]);cursor=end+1;raw=stream[cursor:cursor+size];cursor+=size+1
            require(raw==(ROOT/name).read_bytes(),"uncommitted roll source: "+name)
            self.evidence["source_files"].append(dict(file=name,bytes=len(raw),sha256=sha256(raw).hexdigest()))
        require(cursor==len(stream),"roll source stream bound")

    @staticmethod
    def file_row(path):
        raw=path.read_bytes();return dict(file=path.name,bytes=len(raw),sha256=sha256(raw).hexdigest())

    def owned(self):
        require(self.process is not None and self.process.poll() is None and self.hwnd,"roll process exited")
        pid=W.DWORD()
        require(self.ui.pid(self.hwnd,C.byref(pid)) and pid.value==self.process.pid and self.ui.is_window(self.hwnd),
                "roll owned HWND changed")

    def roll(self,key):
        self.owned();return self.ui.message(self.hwnd,CI,key)

    def call(self,label,op,**args):
        self.waiting_for=label;return self.client.call(label,op,**args)

    def invoke(self,label,identity):
        # R2 commands may live in an expanded menu. A successful posted
        # transition is not evidence that its new action is already visible.
        self.snapshot(label+"_ready",lambda nodes:button(nodes,identity))
        self.owned()
        self.call(label,"invoke",id=identity)

    def launch(self,work,label,*,restore=False):
        work.mkdir(parents=True,exist_ok=True);self.work,self.label=work,label
        for name in ("Music","Versions"):(work/name).mkdir(exist_ok=True)
        self.target=self.midi.with_suffix(".pianino")
        self.recovered=work/"recovered.pianino"
        env={k:v for k,v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work/"LocalAppData"),APPDATA=str(work/"Roaming"),
            PIANINO_LIBRARY_DIR=str(work/"Music"),PIANINO_RECOVERY_DIR=str(work/"Versions"),
            PIANINO_DESKTOP_PROFILE=str(work/"desktop-settings.v1"),PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(work/"direct.bgra"),PIANINO_CLIENT_FRAME=str(work/"submitted.bgra"))
        if restore:env["PIANINO_RESTORE_PROJECT"]=str(self.recovered)
        self.process=subprocess.Popen([str(self.exe),"--ci","--extended-keys",str(self.bank),str(self.midi)],
            cwd=self.exe.parent,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        self.wait(lambda:bool(self.ui.find(self.process,MAIN_CLASS)),"roll window creation",25)
        windows=self.ui.find(self.process,MAIN_CLASS);require(len(windows)==1,"ambiguous roll HWND")
        self.hwnd=windows[0]
        self.wait(lambda:self.metric(695)==3 and self.metric(697)==1 and self.metric(690)==0
            and self.metric(70)==2,"roll startup destination and original note count",25)
        self.resize();self.ui.foreground(self.hwnd);self.owned()
        require(self.roll(0)==0 and self.ui.message(self.hwnd,0x8168,3)==0,"roll initial mode/palette")
        self.evidence["processes"].append(dict(label=label,ci=True,pid=self.process.pid,hwnd=int(self.hwnd)))
        if self.client is None:
            self.waiting_for="UIA client bootstrap"
            self.client=Client(self.output,self.evidence,startup_timeout=45)
        self.call(label+"_bind","bind",pid=self.process.pid,hwnd=int(self.hwnd))

    def snapshot(self,label,predicate=lambda n:True):
        for attempt in range(12):
            # Read-only owner telemetry dispatch also publishes current motion
            # geometry before the cross-process provider snapshot.
            self.roll(0)
            reply=self.call(f"{label}_snapshot_{attempt}","snapshot")
            nodes=tree(reply["result"],self.process.pid)
            owned_surface(nodes,dict(pid=self.process.pid,hwnd=int(self.hwnd)))
            try:
                if predicate(nodes):return nodes
            except ValueError:
                pass
            time.sleep(.025)
        raise ValueError("roll visible state did not settle: "+label)

    def observe(self,step,extra=None):
        expected=expected_roll(step)
        self.wait(lambda:all(self.roll(int(k))==v for k,v in expected.items())
            and all(self.metric(k)==v for k,v in (extra or {}).items()),step,expected=expected)
        if expected["0"]:
            predicate=lambda n:"roll.surface" in n
        elif step=="recovery_offer":predicate=lambda n:n.get("session.draft",{}).get("enabled") is True
        elif step in ("single_card","cancel0","cancel50","start_cancelled","invalid_cancelled","recovery_restored"):
            predicate=lambda n:"source.field.velocity" in n
        else:predicate=lambda n:"source.notes" in n
        nodes=self.snapshot(step,predicate);geometry(nodes)
        row=dict(step=step,pid=self.process.pid,hwnd=int(self.hwnd),command=len(self.evidence["commands"]),
            values={str(k):self.metric(k) for k in METRICS},roll={str(k):self.roll(k) for k in ROLL_KEYS},
            source_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            high_contrast=self.ui.message(self.hwnd,0x8168,3))
        require(row["values"]["0"]==row["values"]["43"]==0,"roll activated playback")
        self.evidence["observations"].append(row)
        if step in FRAMES:
            self.capture(step+".png");item=self.evidence["captures"][-1]
            item.update(step=step,command=row["command"],pid=self.process.pid,hwnd=int(self.hwnd),
                        bytes=(self.output/item["file"]).stat().st_size)
        return nodes

    def card(self,label):
        self.invoke(label+"_edit","source.action.edit")
        self.wait(lambda:self.metric(30)==2 and self.metric(61)==0,label+" single card")

    def open_roll(self,label,*,kind="move",snap=0):
        self.invoke(label+"_roll","source.action.piano-roll")
        self.wait(lambda:self.roll(0)==1,label+" modal")
        if kind!="move":
            self.call(label+"_kind","select",id="roll."+kind)
            self.wait(lambda:self.roll(3)==("move","start","end").index(kind),label+" mode")
        if snap:
            self.call(label+"_snap","select",id="roll.snap."+str(snap))
            self.wait(lambda:self.roll(4)==snap,label+" snap")
        # Read-only baseline before any gesture. The independent reader binds
        # pending/cancelled stages to this actual applied revision and history.
        self.snapshot(label+"_baseline",lambda n:"roll.surface" in n)
        self.evidence["baselines"].append(dict(label=label,pid=self.process.pid,hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]),values={str(k):self.metric(k) for k in METRICS},
            roll={str(k):self.roll(k) for k in ROLL_KEYS},source_sha256=sha256(self.midi.read_bytes()).hexdigest()))

    def cancel(self,label):
        self.invoke(label+"_cancel","roll.cancel");self.wait(lambda:self.roll(0)==0,label+" roll cancelled")

    def group(self,label):
        self.invoke(label+"_selection","source.command.4352")
        self.wait(lambda:self.metric(60)==1 and self.metric(61)==0,label+" selection")
        self.invoke(label+"_all","selection.action.all")
        self.wait(lambda:self.metric(60)==2,label+" all original IDs")
        self.invoke(label+"_edit","selection.action.edit")
        self.wait(lambda:self.metric(30)==2 and self.metric(61)==1,label+" group card")

    def message(self,label,message,point,wp):
        self.owned();x,y=point;require(-32768<=x<=32767 and -32768<=y<=32767,"roll pointer coordinate bound")
        value=(x&0xffff)|((y&0xffff)<<16)
        self.ui.message(self.hwnd,message,wp,value)
        self.evidence["pointer"].append(dict(label=label,message=message,point=[x,y],wp=wp,
            pid=self.process.pid,hwnd=int(self.hwnd),command=len(self.evidence["commands"]),physical=False))

    def owned_key(self,label,key):
        self.owned();self.key(key)
        self.evidence["keyboard"].append(dict(label=label,key=key,pid=self.process.pid,hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]),physical=False))

    def drag(self,label,dx,dy,*,release=True,motion_step=None):
        nodes=self.snapshot(label+"_target",lambda n:"roll.note.0.0" in n)
        rx,ry,_,_=nodes["pianino.studio"]["bounds"]
        x,y,w,h=nodes["roll.note.0.0"]["bounds"]
        start=(int(x-rx+w/2),int(y-ry+h/2));end=(start[0]+dx,start[1]+dy)
        self.message(label+"_down",0x201,start,1)
        self.wait(lambda:self.roll(1)==1,label+" actual capture")
        self.message(label+"_move",0x200,end,1)
        if motion_step:self.observe(motion_step,{42:0,38:0,61:0})
        if release:
            self.message(label+"_up",0x202,end,0);self.wait(lambda:self.roll(1)==0,label+" release")
        return start,end

    def actual_foreground(self, target, expected_pid, label):
        """Wait for the real cross-thread foreground transition, not a return code."""
        self.owned()
        target = int(target)
        pid = W.DWORD()
        require(self.ui.is_window(target) and self.ui.pid(target, C.byref(pid))
                and pid.value == expected_pid, "foreground target is not owned")
        started = time.monotonic()
        last = 0.
        requests = 0
        def observed():
            nonlocal last, requests
            if self.ui.get_foreground() == target:
                return True
            now = time.monotonic()
            if requests < 8 and now-last >= .2:
                # SetForegroundWindow is asynchronous across input queues.
                # A false return alone is not evidence of failure or success.
                self.ui.foreground(target)
                requests += 1
                last = now
            return False
        self.wait(observed, label, seconds=4)
        self.owned()
        require(self.ui.get_foreground() == target and self.ui.is_window(target)
                and self.ui.pid(target, C.byref(pid)) and pid.value == expected_pid,
                "foreground changed after observation")
        return dict(hwnd=target, pid=expected_pid, requests=requests,
                    elapsed_ms=round((time.monotonic()-started)*1000))

    def cancel_capture(self,kind):
        self.drag(kind,12,-7,release=False)
        row=dict(kind=kind,pid=self.process.pid,hwnd=int(self.hwnd),before=self.roll(1))
        if kind=="escape":self.owned_key("escape",27)
        elif kind=="resize":
            self.resize(940,560);self.wait(lambda:self.roll(1)==0,"resize released owned capture")
            self.resize();row["sizes"]=[[940,560],[880,520]]
        else:
            create=self.ui.user.CreateWindowExW
            create.restype=W.HWND;create.argtypes=(W.DWORD,W.LPCWSTR,W.LPCWSTR,W.DWORD,C.c_int,C.c_int,
                C.c_int,C.c_int,W.HWND,W.HMENU,W.HINSTANCE,C.c_void_p)
            destroy=self.ui.user.DestroyWindow;destroy.restype=W.BOOL;destroy.argtypes=(W.HWND,)
            window=create(0,"STATIC","Pianino owned focus probe",0x10cf0000,40,40,230,110,None,None,None,None)
            require(window,"cannot create owned focus probe")
            try:
                pid=W.DWORD();require(self.ui.pid(window,C.byref(pid)) and pid.value==os.getpid(),"focus probe owner")
                row["outbound_focus"]=self.actual_foreground(window,pid.value,"focus probe foreground")
                self.wait(lambda:self.roll(1)==0,"OS focus loss released capture")
                row.update(auxiliary_pid=pid.value,auxiliary_hwnd=int(window),observed_foreground=int(self.ui.get_foreground()))
                require(row["observed_foreground"]==int(window),"focus probe lost foreground prematurely")
                # The actual excursion and cancellation are proven above.
                # Request return while the controller still owns foreground;
                # if Windows posts activation asynchronously, observe it
                # after the temporary window is destroyed.
                self.ui.foreground(self.hwnd)
            finally:require(destroy(window),"owned focus probe cleanup failed")
            row["inbound_focus"]=self.actual_foreground(self.hwnd,self.process.pid,"owned roll foreground restored")
            row["returned_foreground"]=int(self.ui.get_foreground())
        self.wait(lambda:self.roll(1)==0,kind+" capture cancelled")
        row["after"]=self.roll(1);self.evidence["capture_cancellations"].append(row)
        self.observe(kind+"_preserved",{42:0,38:0,61:1})

    def save(self,step,path=None):
        path=self.target if path is None else path
        self.invoke(step+"_save","source.action.save")
        def saved():
            try:return self.metric(37)==1 and project(path.read_bytes())["edits"]==expected_edits(step)
            except (OSError,ValueError,AssertionError):return False
        self.wait(saved,step+" actual saved bytes",25)
        output=self.output/(step+".pianino");output.write_bytes(path.read_bytes())
        self.evidence["files"].append(dict(step=step,**self.file_row(output)))
        self.observe(step)

    def apply(self,label):
        self.invoke(label+"_apply","roll.apply")
        self.wait(lambda:self.roll(0)==0 and self.metric(30)==1,label+" explicit Apply",25)

    def pitch_zoom(self):
        for step, action, expected in PITCH_ZOOM_STEPS:
            if action is not None:
                self.invoke(step + "_action", action)
            self.wait(lambda: tuple(self.roll(key) for key in PITCH_VIEW_KEYS) == expected,
                      step + " viewport", expected=dict(zip(PITCH_VIEW_KEYS, expected)))
            self.snapshot(step, lambda nodes: "roll.note.0.0" in nodes)
            row = dict(step=step, pid=self.process.pid, hwnd=int(self.hwnd),
                       command=len(self.evidence["commands"]),
                       view=[self.roll(key) for key in PITCH_VIEW_KEYS],
                       values={str(key): self.metric(key) for key in METRICS},
                       roll={str(key): self.roll(key) for key in ROLL_KEYS},
                       source_sha256=sha256(self.midi.read_bytes()).hexdigest())
            self.evidence["pitch_zoom"].append(row)
            if step in PITCH_FRAMES:
                self.capture(step + ".png")
                frame = self.evidence["captures"].pop()
                frame.update(step=step, command=row["command"], pid=self.process.pid,
                             hwnd=int(self.hwnd), bytes=(self.output / frame["file"]).stat().st_size)
                self.evidence["pitch_zoom_frames"].append(frame)
            if step == "pitch_baseline":
                self.call("pitch_keep", "keep", key="old-pitch-zoom", id="roll.pitch-zoom.out")
            if step == "pitch_close":
                reply = self.call("pitch_stale", "retained-invoke", key="old-pitch-zoom", allow_error=True)
                require(reply.get("ok") is False and reply.get("error") ==
                        "System.Windows.Automation.ElementNotAvailableException", "pitch stale provider accepted")
            refused = ("pitch_min_refused",) if step == "pitch_close" else (
                ("pitch_max_refused", "pitch_lower_refused", "pitch_higher_refused")
                if step == "pitch_full" else ())
            for label in refused:
                reply = self.call(label, "invoke", id=PITCH_REFUSALS[label], allow_error=True)
                require(reply.get("ok") is False and reply.get("error") ==
                        "System.Windows.Automation.ElementNotEnabledException", "pitch limit accepted")

    def close(self):
        self.owned();row=dict(label=self.label,pid=self.process.pid,code=0)
        super().close();self.evidence["process_exits"].append(row)

    def retain_recovery(self):
        session=self.work/"Music/studio.pns";pin=session_pin(session.read_bytes())
        matches=[]
        for path in (self.work/"Versions").glob("*.pnversion"):
            decoded=decode_version(path.read_bytes())
            if decoded["digest"]==pin["digest"] and decoded["reason"]==3:matches.append((path,decoded))
        require(len(matches)==1 and matches[0][1]["reason"]==3,"roll close did not pin one exact protected version")
        path,value=matches[0];decoded=pending(value["payload"])
        require((decoded["offset"],decoded["transpose"],decoded["length"])==(61,1,0)
            and decoded["selected"]==[[0,0],[0,1]],"roll close persisted wrong operation")
        retained=self.output/"pending-close.pnversion";retained.write_bytes(path.read_bytes())
        self.evidence["pending_version"]=self.file_row(retained)
        retained=self.output/"pending-close.pns";retained.write_bytes(session.read_bytes())
        self.evidence["pending_session"]=self.file_row(retained)
        return value["payload"]

    def failure_state(self):
        state=dict(step=self.waiting_for,expected=self.expected,child_exit=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:state.update(pid=self.process.pid,hwnd=int(self.hwnd),roll={str(k):self.roll(k) for k in ROLL_KEYS},
                values={str(k):self.metric(k) for k in METRICS})
            except Exception as error:state["readback_error"]=f"{type(error).__name__}: {error}"
        return state

    def run(self,work):
        self.launch(work,"edit")
        self.invoke("source_more","workspace.more")
        self.invoke("source_open","studio.source");self.wait(lambda:self.metric(30)==1,"source open")
        self.card("single");self.observe("single_card",{38:0,42:0})
        self.open_roll("single");self.observe("roll_open",{38:0,42:0,61:0})
        self.drag("snap0",0,-7,motion_step="motion0");self.observe("pending0",{38:0,42:0,61:1})
        self.call("retain_roll_apply","keep",id="roll.apply",key="old-roll-apply")
        self.cancel("snap0");self.observe("cancel0",{38:0,42:0,61:0})
        reply=self.call("stale_roll_apply","retained",key="old-roll-apply",allow_error=True)
        require(reply.get("ok") is False and reply.get("error")=="System.Windows.Automation.ElementNotAvailableException","stale roll Apply was accepted")
        self.open_roll("snap50",snap=50);self.drag("snap50",0,-7);self.observe("pending50",{38:0,42:0,61:1})
        self.cancel("snap50");self.observe("cancel50",{38:0,42:0,61:0})
        self.open_roll("snap100",snap=100);self.drag("snap100",0,-7);self.observe("pending100",{38:0,42:0,61:1})
        self.pitch_zoom()
        reply=self.call("mode_change_refused","select",id="roll.start",allow_error=True)
        require(reply.get("ok") is False and reply.get("error")=="System.Windows.Automation.ElementNotEnabledException","pending mode change was accepted")
        self.drag("repeat_forward",12,0);self.observe("repeat_forward",{38:0,42:0,61:1})
        self.drag("repeat_back",-12,0);self.observe("repeat_back",{38:0,42:0,61:1})
        self.owned_key("keyboard_forward",0x27);self.observe("keyboard_forward",{38:0,42:0,61:1})
        self.owned_key("keyboard_back",0x25);self.observe("keyboard_back",{38:0,42:0,61:1})
        for kind in ("escape","focus","resize"):self.cancel_capture(kind)
        self.apply("snap100");self.save("applied100")
        self.invoke("single_undo","source.action.undo");self.wait(lambda:self.metric(42)==0 and self.metric(38)==0,"single one Undo")
        self.save("undo100")
        self.invoke("single_redo","source.action.redo");self.wait(lambda:self.metric(42)==1,"single Redo")
        self.save("redo100")
        self.group("group");self.open_roll("group");self.drag("group",24,-7)
        self.observe("group_pending",{42:1,60:2,61:1});self.apply("group");self.save("group_applied")
        self.invoke("group_undo","source.action.undo");self.wait(lambda:self.metric(42)==1,"group one Undo")
        self.save("group_undone")
        self.card("start");self.open_roll("start",kind="start");self.drag("start",12,0)
        self.observe("start_pending",{42:1,61:1});self.cancel("start");self.observe("start_cancelled",{42:1,61:0})
        self.open_roll("end",kind="end");self.drag("end",24,0)
        self.observe("end_pending",{42:1,61:1});self.apply("end");self.save("end_applied")
        self.invoke("end_undo","source.action.undo");self.wait(lambda:self.metric(34)==600,"end one Undo")
        self.save("end_undone")
        self.card("invalid");self.open_roll("invalid",kind="start");self.drag("invalid",400,0)
        self.observe("invalid_refused",{42:1,61:0});self.cancel("invalid");self.observe("invalid_cancelled",{42:1,61:0})
        self.invoke("invalid_card_cancel","source.action.back");self.wait(lambda:self.metric(30)==1,"ordinary source returned")
        self.group("recovery");self.open_roll("recovery");self.drag("recovery",12,-7)
        self.observe("recovery_pending",{42:1,60:2,61:1});self.close()
        payload=self.retain_recovery()
        self.launch(work,"restart",restore=True)
        self.invoke("recovery_music","studio.music");self.wait(lambda:self.metric(190)==1,"recovery Music")
        self.invoke("recovery_offer_open","library.action.session");self.observe("recovery_offer",{281:1})
        self.invoke("recovery_restore","session.draft")
        self.wait(lambda:self.metric(30)==2 and self.metric(61)==1 and self.metric(38)==0,"restored unapplied group",25)
        require(self.recovered.read_bytes()==payload,"recovered pending bytes changed")
        retained=self.output/"recovery_restored.pianino";retained.write_bytes(payload)
        self.evidence["files"].append(dict(step="recovery_restored",**self.file_row(retained)))
        self.observe("recovery_restored",{42:1,60:2,61:1,38:0})
        self.invoke("recovered_apply","source.action.apply");self.wait(lambda:self.metric(30)==1 and self.metric(42)==2,"recovered explicit Apply")
        self.save("recovery_applied",self.recovered)
        self.invoke("recovered_undo","source.action.undo");self.wait(lambda:self.metric(42)==1 and self.metric(38)==0,"recovered one Undo")
        self.save("recovery_undone",self.recovered);self.close()
        require(self.midi.read_bytes()==fixture_bytes(),"pointer editing changed source MIDI")
        self.evidence["fixture_after_sha256"]=sha256(self.midi.read_bytes()).hexdigest()
        self.client.finish();self.client=None;self.evidence["passed"]=True


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("exe","bank","output","commit"):parser.add_argument(name)
    parser.add_argument("--standalone",action="store_true");args=parser.parse_args()
    proof=Proof(args.exe,args.bank,args.output,args.commit,standalone=args.standalone)
    with tempfile.TemporaryDirectory(prefix="pianino-roll-") as directory:
        try:proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"]=f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"]=proof.failure_state();raise
        finally:
            if proof.client is not None:
                try:proof.client.cleanup()
                except Exception as error:proof.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
            if proof.process is not None and proof.process.poll() is None:
                try:proof.process.kill();proof.process.wait(timeout=10)
                except Exception as error:proof.evidence["cleanup_errors"].append(f"process: {type(error).__name__}: {error}")
            proof.evidence["duration_ms"]=round((time.monotonic()-proof.started)*1000)
            (proof.output/"check.json").write_text(json.dumps(proof.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    result=verify(proof.output,proof.exe,proof.bank,args.commit,require_main_window=not args.standalone)
    result["negative_controls"]=negative_controls(proof.output,proof.exe,proof.bank,args.commit)
    (proof.output/"readback.json").write_text(json.dumps(result,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(result,ensure_ascii=False))


if __name__=="__main__":main()
