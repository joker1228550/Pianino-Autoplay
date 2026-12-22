#!/usr/bin/env python3
"""Bounded legacy-text rules, history and restart proof on owned CI windows.

Usage: legacy_timing_window.py EXE BANK MIDI OUTPUTDIR COMMIT
No physical input, audio, game output, corpus scan or live recommendation import.
The ordinary editor, settings, publication and reopen paths remain production.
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
from legacy_timing_receipt import (
    BOUNDS, BUTTONS, CHARACTERS, CORRUPT, FILES, KEYS, LABELS, PANELS,
    PANEL_CLASS, PROFILE_ON, REVIEW_ON, ROOT, SCHEMA, SENTINEL, SOURCE,
    SOURCE_FILES, SUBDIR, decode_project, expected_editor, expected_rules, verify,
)

get_owner=native.api("GetWindow",W.HWND,W.HWND,W.UINT)
get_style=native.api("GetWindowLongPtrW",C.c_ssize_t,W.HWND,C.c_int)


class Panel(native.Window):
    def __init__(self,proof,hwnd):
        self.proof,self.hwnd,self.process=proof,hwnd,proof.process
        self.layout_dpi,self.clicks=None,0

    def geometry(self):
        ui=self.proof.ui
        rect,pid=W.RECT(),W.DWORD()
        require(ui.pid(self.hwnd,C.byref(pid)) and pid.value==self.process.pid
                and int(get_owner(self.hwnd,4) or 0)==int(self.proof.hwnd),"timing panel owner changed")
        require(ui.get_client(self.hwnd,C.byref(rect)) and (rect.right,rect.bottom)==(680,590)
                and ui.get_dpi(self.hwnd)==96,"timing panel geometry differs")
        return dict(client=[680,590],dpi=96)

    def metric(self,key,part=0):
        return self.proof.ui.message(self.hwnd,0x817e,key,part)

    def pauses(self):
        return {str(ord(c)):[self.metric(20,ord(c)),self.metric(21,ord(c))] for c in CHARACTERS}

    def read(self):
        self.geometry()
        ui=self.proof.ui
        klass=C.create_unicode_buffer(128)
        require(ui.class_name(self.hwnd,klass,len(klass)),"timing panel class disappeared")
        labels,pids,handles,bounds,enabled={},{},{},{},{}
        origin=W.POINT()
        require(native.client_to_screen(self.hwnd,C.byref(origin)),"timing panel origin missing")
        for ident in LABELS:
            control=ui.child(self.hwnd,ident)
            pid=W.DWORD()
            require(control and ui.pid(control,C.byref(pid)) and pid.value==self.process.pid,"foreign timing native control")
            labels[str(ident)],pids[str(ident)],handles[str(ident)]=ui.text(control),pid.value,int(control)
            if ident in BUTTONS:
                rect=W.RECT()
                require(ui.get_rect(control,C.byref(rect)),"timing control rectangle missing")
                bounds[str(ident)]=[rect.left-origin.x,rect.top-origin.y,rect.right-rect.left,rect.bottom-rect.top]
                enabled[str(ident)]=bool(ui.enabled(control))
        require(bounds=={str(i):value for i,value in BOUNDS.items()},"timing native layout changed")
        return dict(hwnd=int(self.hwnd),pid=self.process.pid,owner_hwnd=int(get_owner(self.hwnd,4) or 0),
            **{"class":klass.value},caption=ui.text(self.hwnd),client=[680,590],dpi=96,
            visible=bool(ui.visible(self.hwnd)),owner_enabled=bool(ui.enabled(self.proof.hwnd)),
            client_origin=[origin.x,origin.y],labels=labels,child_pids=pids,child_hwnds=handles,bounds=bounds,enabled=enabled,
            values={str(k):self.metric(k) for k in range(1,13)},pauses=self.pauses(),
            check=ui.message(ui.child(self.hwnd,1113),0xf0),style=get_style(ui.child(self.hwnd,1113),-16))


class Proof(NativeProof):
    def __init__(self,exe,bank,midi,output,commit,*,diagnostic_only=False):
        self.exe,self.bank,self.midi=(Path(path).resolve(strict=True) for path in (exe,bank,midi))
        parent=Path(output).resolve(strict=True)
        self.output=parent/SUBDIR
        require(not self.output.exists(),"timing proof output already exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}",commit),"timing exact commit required")
        self.ui,self.process,self.hwnd,self.panel,self.client=Win32(),None,None,None,None
        self.waiting_for,self.expected,self.started="initialization",{},time.monotonic()
        self.diagnostic_only=diagnostic_only
        main_raw=None if diagnostic_only else (parent/"window-check.json").read_bytes()
        if not diagnostic_only:
            main=parse_json(main_raw)
            require(main.get("schema")=="pianino.m1.window.v1" and main.get("passed") is True
                    and main.get("closed_cleanly") is True,"timing requires ordinary native parent proof")
        self.evidence=dict(schema=SCHEMA,commit=commit,passed=False,clean_exits=0,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),main_window_bound=not diagnostic_only,main_window_sha256=None if diagnostic_only else sha256(main_raw).hexdigest(),
            fixture_clocked_output=True,physical_input=False,physical_sound=False,physical_game=False,
            narrator_manual=False,production_acceptance=False,diagnostic_only=diagnostic_only,live_recommendation_claim=False,
            source_files=[],processes=[],process_exits=[],commands=[],observations=[],captures=[],files=[],keyboard=[])
        if not diagnostic_only:
            require(all(self.evidence[k]==main.get(k) for k in ("commit","exe_sha256","bank_sha256","midi_sha256")),"timing parent build differs")
        for name in SOURCE_FILES:
            raw=(ROOT/name).read_bytes()
            require(raw==subprocess.check_output(["git","show",f"{commit}:{name}"],cwd=ROOT),"uncommitted timing source: "+name)
            self.evidence["source_files"].append(dict(file=name,sha256=sha256(raw).hexdigest()))

    def prepare(self,work):
        self.work=work
        profile_dir=work/"LocalAppData/PianinoStudio/NeonPreview"
        profile_dir.mkdir(parents=True)
        self.profile=profile_dir/"legacy-timing-settings.v1"
        self.review=profile_dir/"settings-review.v1"
        self.writer=self.profile.with_name(self.profile.name+".writing")
        self.source=work/"source.autoplay"
        self.project=work/"editable-copy.pianino"
        self.review.write_bytes(REVIEW_ON)
        self.source.write_bytes(SOURCE)
        self.retain(self.source,"source.autoplay")
        self.retain(self.review,"review-on.v1")

    def launch(self,label,source):
        env={key:value for key,value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(self.work/"LocalAppData"),PIANINO_LEGACY_TIMING_PROFILE=str(self.profile),
            PIANINO_LIBRARY_DIR=str(self.work/"Music"),PIANINO_RECOVERY_DIR=str(self.work/"Versions"),
            PIANINO_COPY_PROJECT=str(self.project),PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(self.work/"direct.bgra"),PIANINO_CLIENT_FRAME=str(self.work/"submitted.bgra"))
        args=[str(self.exe),"--ci","--extended-keys",str(self.bank),str(source)]
        if self.diagnostic_only:
            env["RUST_BACKTRACE"]="1"
            self.native_stderr=self.output/f"{label}-native-stderr.txt"
            with self.native_stderr.open("wb") as stderr:
                self.process=subprocess.Popen(args,cwd=self.exe.parent,env=env,stdout=subprocess.DEVNULL,stderr=stderr)
        else:
            self.process=subprocess.Popen(args,cwd=self.exe.parent,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        self.label=label
        self.wait(lambda:bool(self.ui.find(self.process,MAIN_CLASS)),"timing owned main window",20)
        windows=self.ui.find(self.process,MAIN_CLASS)
        require(len(windows)==1,"ambiguous timing main window")
        self.hwnd=windows[0]
        self.wait(lambda:self.metric(695)==3 and self.metric(697)==1 and not self.metric(690),"timing document startup",20)
        self.resize()
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=label,pid=self.process.pid,hwnd=int(self.hwnd)))
        if self.client is None:
            self.client=Client(self.output,self.evidence)
        self.call("bind_"+label,"bind",hwnd=int(self.hwnd),pid=self.process.pid)

    def owned(self):
        require(self.process.poll() is None and self.ui.find(self.process,MAIN_CLASS)==[self.hwnd],"timing main ownership changed")

    def call(self,label,op,**kwargs):
        self.waiting_for=label
        return self.client.call(label,op,**kwargs)

    def invoke(self,label,identity,**kwargs):
        return self.call(label,"invoke",id=identity,**kwargs)

    def pauses(self):
        return {str(ord(c)):[self.metric(770,ord(c)),self.metric(771,ord(c))] for c in CHARACTERS}

    def observe(self,step):
        expected,pauses=expected_editor(step)
        def reached():
            return all(self.metric(k)==v for k,v in expected.items()) and self.pauses()==pauses and (
                step not in PANELS or (self.panel is not None
                and {str(k):self.panel.metric(k) for k in range(1,13)}==PANELS[step][0]
                and self.panel.pauses()==PANELS[step][1]))
        self.wait(reached,step,20,expected)
        self.owned()
        row=dict(step=step,process=self.label,pid=self.process.pid,hwnd=int(self.hwnd),
            ms=int((time.monotonic()-self.started)*1000),values={str(k):self.metric(k) for k in KEYS},
            pauses=self.pauses(),owner_enabled=bool(self.ui.enabled(self.hwnd)),
            profile_sha256=sha256(self.profile.read_bytes()).hexdigest() if self.profile.exists() else None,
            writer_sha256=sha256(self.writer.read_bytes()).hexdigest() if self.writer.exists() else None,
            source_sha256=sha256(self.source.read_bytes()).hexdigest(),panel=self.panel.read() if self.panel else None)
        if self.panel:
            response=self.call(step+"_checkbox","node",id="1113")
            row["uia_command"]=len(self.evidence["commands"])
            require(response["result"]["toggle"]==row["panel"]["check"],"timing UIA/native checkbox mismatch")
        self.evidence["observations"].append(row)
        return row

    def open_panel(self,step):
        require(self.panel is None and self.ui.enabled(self.hwnd),"timing owner unavailable")
        self.invoke(step+"_open","source.text.timing")
        self.wait(lambda:len(self.ui.find(self.process,PANEL_CLASS))==1,"timing native panel opened")
        self.panel=Panel(self,self.ui.find(self.process,PANEL_CLASS)[0])
        self.call(step+"_bind","bind-native-settings",hwnd=int(self.panel.hwnd),pid=self.process.pid)
        return self.observe(step)

    def close_panel(self,label):
        hwnd=self.panel.hwnd
        self.invoke(label+"_cancel","1116")
        self.wait(lambda:not self.ui.is_window(hwnd) and self.ui.enabled(self.hwnd),"timing Cancel restores owner")
        self.panel=None
        self.call(label+"_main","bind",hwnd=int(self.hwnd),pid=self.process.pid)

    def append(self,label,character):
        self.owned()
        require(self.panel is None and self.ui.enabled(self.hwnd) and self.metric(160)==1,"timing text target unavailable")
        self.call(label+"_focus","focus",id="source.text")
        self.key(0x23)
        self.ui.message(self.hwnd,0x102,ord(character),1)
        self.evidence["keyboard"].append(dict(label=label,process=self.label,pid=self.process.pid,hwnd=int(self.hwnd),
            messages=[[0x100,0x23],[0x101,0x23],[0x102,ord(character)]],physical=False))

    def frame(self,name):
        observation=self.evidence["observations"][-1]
        if self.panel:
            row=self.panel.capture(self.output/name)
            row.update(capture="PrintWindow/owned native legacy timing",dpi=96)
            self.evidence["captures"].append(row)
            hwnd=self.panel.hwnd
        else:
            super().capture(name)
            row=self.evidence["captures"][-1]
            hwnd=self.hwnd
        row.update(step=observation["step"],pid=self.process.pid,hwnd=int(hwnd),bytes=(self.output/name).stat().st_size)

    def retain(self,path,name):
        require(name in FILES and not (self.output/name).exists(),"duplicate/unknown timing retained file")
        super().retain(path,name)

    def close(self):
        require(self.panel is None,"timing modal still open on close")
        pid,label=self.process.pid,self.label
        super().close()
        self.evidence["process_exits"].append(dict(label=label,pid=pid,code=0))

    def run(self,work):
        self.prepare(work)
        self.launch("ordinary",self.source)
        self.invoke("source_open","studio.source")
        self.observe("source_ready")
        self.call("legacy_entry","node",id="source.action.legacy-text")
        self.invoke("legacy_edit","source.action.legacy-text")
        self.observe("legacy_open")
        self.call("timing_entry","node",id="source.text.timing")
        self.frame("legacy-editor.png")
        self.open_panel("cancel_ready")
        self.invoke("cancel_nudge","1109")
        self.observe("cancel_nudged")
        self.close_panel("cancel")
        self.observe("cancelled")
        require(not self.profile.exists(),"timing Cancel created preference")

        self.open_panel("invalid_ready")
        self.call("invalid_zero","set-value",id="1101",text="0")
        self.invoke("invalid_apply","1115")
        self.observe("invalid_normal")
        self.call("normal_restore","set-value",id="1101",text="55")
        self.invoke("review_import","1114")
        self.observe("review_imported")
        self.invoke("rules_slower","1109")
        self.observe("rules_nudged")
        self.call("pause_character","set-value",id="1104",text="?")
        self.call("pause_milliseconds","set-value",id="1105",text="120")
        self.invoke("pause_set","1106")
        self.observe("pause_added")
        self.frame("legacy-rules-draft.png")
        self.writer.write_bytes(SENTINEL)
        self.invoke("writer_apply","1115")
        self.observe("save_refused")
        require(not self.profile.exists() and self.writer.read_bytes()==SENTINEL,"timing refused Apply changed profile/writer")
        self.retain(self.writer,"writer.v1")
        # This scenario alone owns these exact sentinel bytes. Application
        # recovery never deletes an unidentified concurrent/abandoned writer.
        self.writer.unlink()
        self.invoke("rules_commit","1115")
        self.observe("rules_applied")
        self.frame("legacy-rules-applied.png")
        require(self.profile.read_bytes()==PROFILE_ON,"timing preference publication differs")
        self.retain(self.profile,"saved-on.v1")
        self.close_panel("applied")
        self.observe("panel_closed")

        self.append("append_note","q")
        self.observe("text_appended")
        for step,identity in (("undo_text","undo"),("undo_rules","undo"),("redo_rules","redo"),("redo_text","redo")):
            self.invoke(step+"_action","source.text."+identity)
            self.observe(step)
        self.invoke("draft_save_as","source.text.save-as")
        self.observe("draft_saved")
        self.retain(self.project,"draft-save.pianino")
        draft=decode_project(self.project.read_bytes())
        require(draft["rules"]==expected_rules() and not draft["active"],"timing Save As changed active/original rules")
        self.invoke("text_apply","source.text.apply")
        self.observe("text_applied")
        self.invoke("active_save","source.action.save")
        self.wait(lambda:self.metric(760)==1,"timing saved active can reopen")
        self.invoke("active_reopen","source.action.legacy-text")
        self.wait(lambda:self.metric(160)==1,"timing applied draft reopened")
        self.invoke("active_resume_save","source.text.save")
        self.observe("applied_saved")
        self.retain(self.project,"applied-save.pianino")
        applied=self.project.read_bytes()
        self.close()

        self.launch("valid_restart",self.project)
        self.observe("valid_restart")
        require(self.project.read_bytes()==applied,"timing valid reopen rewrote project")
        self.frame("legacy-editor-restored.png")
        self.append("append_invalid","[")
        self.invoke("invalid_draft_save","source.text.save")
        self.observe("invalid_saved")
        self.retain(self.project,"invalid-save.pianino")
        invalid=self.project.read_bytes()
        require(decode_project(invalid)["active"]==decode_project(applied)["active"],"timing invalid draft replaced last good")
        self.close()

        self.launch("invalid_restart",self.project)
        self.observe("invalid_restart")
        require(self.project.read_bytes()==invalid,"timing invalid reopen rewrote project")
        self.frame("legacy-invalid-draft.png")
        self.profile.write_bytes(CORRUPT)
        self.retain(self.profile,"corrupt-before.v1")
        self.open_panel("corrupt_ready")
        self.frame("legacy-corrupt-settings.png")
        response=self.invoke("corrupt_apply_refused","1115",allow_error=True)
        require(response.get("ok") is False and response.get("hresult")==-2147220992,"timing corrupt Apply was enabled")
        self.observe("corrupt_refused")
        self.close_panel("corrupt")
        self.observe("corrupt_cancelled")
        require(self.profile.read_bytes()==CORRUPT and self.project.read_bytes()==invalid,"timing corrupt settings changed document/profile")
        self.retain(self.profile,"corrupt-after.v1")
        self.close()

        self.launch("midi",self.midi)
        self.invoke("midi_source_open","studio.source")
        self.observe("midi_source")
        self.call("midi_source_tree","snapshot")
        self.close()
        require(self.source.read_bytes()==SOURCE and self.review.read_bytes()==REVIEW_ON,"timing changed original/review bytes")
        self.retain(self.source,"source-after.autoplay")
        self.client.finish()
        self.evidence["files"].sort(key=lambda row:FILES.index(row["file"]))

    def failure_state(self):
        state=dict(step=self.waiting_for,expected=self.expected,child_exit_code=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(values={str(k):self.metric(k) for k in KEYS},pauses=self.pauses(),
                    panel=self.panel.read() if self.panel else None,window_title=self.ui.text(self.hwnd),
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
    parser.add_argument("--diagnostic-only",action="store_true")
    args=parser.parse_args()
    proof=work=None
    try:
        proof=Proof(args.exe,args.bank,args.midi,args.output,args.commit,diagnostic_only=args.diagnostic_only)
        work=tempfile.TemporaryDirectory(prefix="pianino-legacy-timing-")
        proof.run(Path(work.name))
        proof.evidence["passed"]=True
        (proof.output/"check.json").write_text(json.dumps(proof.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
        if not args.diagnostic_only:
            summary=verify(proof.output,proof.exe,args.commit)
            print("PIANINO_LEGACY_TIMING_PASS "+json.dumps(summary,ensure_ascii=False))
        else:
            print("PIANINO_LEGACY_TIMING_DIAGNOSTIC_COMPLETE (not acceptance)")
    except BaseException as error:
        if proof is not None:
            proof.evidence["passed"]=False
            proof.evidence["failure"]=dict(error=f"{type(error).__name__}: {error}",**proof.failure_state())
            if args.diagnostic_only and hasattr(proof,"native_stderr"):
                try:
                    proof.evidence["failure"]["native_stderr_tail"]=proof.native_stderr.read_bytes()[-16000:].decode("utf-8",errors="replace")
                except OSError:
                    pass
            print("PIANINO_LEGACY_TIMING_FAILURE "+json.dumps(proof.evidence["failure"],ensure_ascii=False),flush=True)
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
