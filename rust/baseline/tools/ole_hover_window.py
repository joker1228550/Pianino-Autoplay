#!/usr/bin/env python3
"""Owned Windows window + registered OLE target callbacks (synthetic IDataObject).
No Explorer, physical input, real composition, or operating-system setting is used.
"""
import argparse
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import time

from accessibility_receipt import require
from accessibility_window import Client
from browser_window import MAIN_CLASS
from text_scale_window import Proof as TextProof

CI=0x83a1

def tone(pitch):
    # Original isolated MIDI test note: no musical recording or song input.
    track=bytes((0,0x90,pitch,80,0x83,0x60,0x80,pitch,0,0,0xff,0x2f,0))
    return b"MThd"+struct.pack(">IHHH",6,0,1,480)+b"MTrk"+struct.pack(">I",len(track))+track

def focus(nodes):
    return tuple(sorted(k for k,v in nodes.items() if v.get("focused")))

class Proof(TextProof):
    def launch(self,work,label,*,song=False):
        work.mkdir(parents=True,exist_ok=True)
        self.work,self.label=work,label
        self.settings=work/"LocalAppData/PianinoStudio/NeonPreview/appearance-settings.v1"
        self.settings.parent.mkdir(parents=True,exist_ok=True)
        # Prove the accept cue is semantic and remains visible with reduced motion.
        self.settings.with_name("motion-settings.v1").write_bytes(b"PNMOTN1\0\x01")
        drop=work/"Drop"; drop.mkdir(exist_ok=True)
        (drop/"Этюд 🎵.mid").write_bytes(tone(60))
        (drop/"Компактный.mid").write_bytes(tone(64))
        (drop/"Unsupported.example").write_bytes(b"not a musical file")
        folder=drop/"Моя папка 🎹"; folder.mkdir(exist_ok=True)
        (folder/"Synthetic.mid").write_bytes(tone(67))
        (drop/"Соло.mid").write_bytes(tone(69))
        env={k:v for k,v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work/"LocalAppData"),APPDATA=str(work/"Roaming"),
            PIANINO_DESKTOP_PROFILE=str(work/"desktop-settings.v1"),PIANINO_LIBRARY_DIR=str(work/"Music"),
            PIANINO_RECOVERY_DIR=str(work/"Versions"),PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(work/"direct.bgra"),PIANINO_CLIENT_FRAME=str(work/"submitted.bgra"),
            PIANINO_TEXT_LAYOUT=str(work/"text-layout.json"),PIANINO_DROP_DIR=str(drop))
        args=[str(self.exe),"--ci","--extended-keys",str(self.bank)]+([str(self.midi)] if song else [])
        self.process=subprocess.Popen(args,cwd=self.exe.parent,env=env,
                                      stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        self.wait(lambda:bool(self.ui.find(self.process,MAIN_CLASS)),"OLE window creation",25)
        windows=self.ui.find(self.process,MAIN_CLASS)
        require(len(windows)==1,"ambiguous owned OLE window")
        self.hwnd=windows[0]
        if song:
            self.wait(lambda:self.metric(695)==3 and self.metric(697)==1
                      and not self.metric(690) and self.metric(70)==10,"synthetic document",25)
        else:
            self.wait(lambda:self.metric(315)==1,"empty Home",15)
        self.resize(); self.ui.foreground(self.hwnd); self.owned()
        require(self.appearance(37)==1,"reduced motion fixture not applied")
        self.evidence["processes"].append(dict(label=label,ci=True,pid=self.process.pid,hwnd=int(self.hwnd)))
        if self.client is None: self.client=Client(self.output,self.evidence)
        self.call(label+"_bind","bind",pid=self.process.pid,hwnd=int(self.hwnd))

    def capture(self,name):
        # Cache::submitted uses create_new for the text-layout receipt. Follow
        # the existing text-scale proof's fresh-destination contract; one
        # successful native request per frame, never retry a capture.
        layout=self.work/"text-layout.json"
        layout.unlink(missing_ok=True)
        super().capture(name)
        if layout.exists():
            retained=self.output/(name+".layout.json")
            require(not retained.exists(),"duplicate layout capture")
            retained.write_bytes(layout.read_bytes())

    def failure_state(self):
        state=super().failure_state()
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state["drop_hover"]={str(k):self.hover(k) for k in (6,7,8,9)}
                state["library"]={str(k):self.metric(k) for k in (190,191,198,790,791,792,793)}
            except Exception as error:
                state["drop_hover_read_error"]=f"{type(error).__name__}: {error}"
        return state

    def hover(self,op,zone=0):
        self.owned()
        return self.ui.message(self.hwnd,CI,op,zone)

    def index_bytes(self):
        path=self.work/"Music/music.pnlib"
        return path.read_bytes() if path.exists() else None

    def idle(self,stage,zone,expected,before):
        count,busy=(191,198) if zone==1 else (791,793)
        require(self.metric(count)==expected and self.metric(busy)==0,stage+" unexpected import")
        require(self.index_bytes()==before,stage+" index changed")
        require(self.metric(0)==self.metric(43)==0,stage+" playback changed")
        self.evidence["observations"].append(dict(stage=stage,zone=zone,count=expected,cue=self.hover(6),live=self.hover(7)))

    def registered(self,stage):
        self.wait(lambda:self.hover(8)==1 and self.hover(7)==1 and self.hover(9)==0,stage+" one live registered target",10)

    def cue_node(self,stage,zone,accepted,expected,original_focus,before):
        expected_cue=(1 if accepted else 2) if zone==1 else (3 if accepted else 4)
        self.wait(lambda:self.hover(6)==expected_cue,stage+" semantic cue")
        ident="screen.status" if zone==1 else "studio.compact.drop-status"
        nodes=self.snapshot(stage,lambda n:ident in n and (
            ("Отпустите" if accepted else "не поддерживается") in n[ident]["name"]))
        require(focus(nodes)==original_focus,stage+" focus changed")
        self.idle(stage,zone,expected,before)

    def clear_node(self,stage,zone,expected,original_focus,before):
        self.wait(lambda:self.hover(6)==0,stage+" cue cleared")
        if zone==1:
            nodes=self.snapshot(stage,lambda n:"screen.status" in n and
                "Отпустите" not in n["screen.status"]["name"] and "не поддерживается" not in n["screen.status"]["name"])
        else:
            nodes=self.snapshot(stage,lambda n:"studio.compact.drop-status" not in n)
        require(focus(nodes)==original_focus,stage+" focus changed")
        self.idle(stage,zone,expected,before)

    def exercise(self,zone,expected):
        prefix="full" if zone==1 else "compact"
        count,busy=(191,198) if zone==1 else (791,793)
        self.registered(prefix)
        before=self.index_bytes()
        initial=self.snapshot(prefix+"_initial",lambda n:("library.action.back" if zone==1 else "studio.compact") in n)
        original_focus=focus(initial)
        sel=self.metric(194 if zone==1 else 792)
        require(self.hover(1,zone)==1,prefix+" valid native DragEnter effect")
        self.cue_node(prefix+"_before_drop",zone,True,expected,original_focus,before)
        self.capture(prefix+"_hover.png")
        # The posted legacy pathway must not duplicate an active OLE gesture.
        require(self.ui.message(self.hwnd,0x8157,1,0)==1,prefix+" synthetic legacy message")
        self.cue_node(prefix+"_legacy_suppressed",zone,True,expected,original_focus,before)
        # Leaving the actual library region clears the cue, no source is read
        # or queued; an outside-document route may preserve its own COPY effect.
        require(self.hover(5,4)==0,prefix+" outside client accepted")
        self.clear_node(prefix+"_outside",zone,expected,original_focus,before)
        if zone==2:
            require(self.hover(5,3)==1,"outside compact keeps existing document copy route")
            self.clear_node(prefix+"_document_region",zone,expected,original_focus,before)
        require(self.hover(5,zone)==1,prefix+" return into region")
        self.cue_node(prefix+"_returned",zone,True,expected,original_focus,before)
        self.ui.message(self.hwnd,0x100,27,0)
        self.clear_node(prefix+"_escape",zone,expected,original_focus,before)
        require(self.hover(4,zone)==0,prefix+" cancelled gesture committed")
        self.idle(prefix+"_cancelled_drop",zone,expected,before)
        require(self.hover(2,zone)==0,prefix+" unsupported native DragEnter accepted")
        self.cue_node(prefix+"_unsupported",zone,False,expected,original_focus,before)
        require(self.hover(3,zone)==0,prefix+" DragLeave return")
        self.clear_node(prefix+"_leave",zone,expected,original_focus,before)
        require(self.hover(10,zone)==1,prefix+" local folder/mixed names hover")
        self.cue_node(prefix+"_folder_mixed",zone,True,expected,original_focus,before)
        require(self.hover(3,zone)==0,prefix+" folder leave")
        self.clear_node(prefix+"_folder_left",zone,expected,original_focus,before)
        require(self.hover(1,zone)==1,prefix+" valid re-enter")
        self.cue_node(prefix+"_second_enter",zone,True,expected,original_focus,before)
        require(self.hover(4,zone)==1,prefix+" valid native Drop refused")
        self.wait(lambda:self.metric(count)==expected+1 and self.metric(busy)==0,prefix+" one committed import",15)
        self.wait(lambda:self.hover(6)==0,prefix+" post drop cleared")
        require(self.index_bytes()!=before,prefix+" persisted index did not change")
        self.registered(prefix+"_rearmed")
        after=self.index_bytes()
        require(self.hover(4,zone)==0,prefix+" second Drop without Enter was accepted")
        self.idle(prefix+"_exactly_one",zone,expected+1,after)
        if zone==2:
            require(self.metric(792)==sel,"compact import changed existing selection")
        else:
            require(self.metric(194)==sel,"full import changed selected position")
        self.capture(prefix+"_after.png")

    def run(self,work):
        self.evidence["schema"]="pianino.ole-hover.native.v1"
        self.launch(work,"home")
        self.call("home_library","invoke",id="home.music")
        self.snapshot("full_open",lambda n:"library.action.back" in n)
        self.exercise(1,0)
        self.call("full_back","invoke",id="library.action.back")
        self.snapshot("home_again",lambda n:"home.music" in n)
        self.wait(lambda:self.hover(8)==0 and self.hover(7)==0 and self.hover(9)==1,"released target on close")
        # Explicitly count our own COM target ownership during repeated open/close.
        # This is not the unrelated strict T34 whole-process resource acceptance.
        for i in range(12):
            self.call(f"cycle{i}_open","invoke",id="home.music")
            self.snapshot(f"cycle{i}_open",lambda n:"library.action.back" in n)
            self.registered(f"cycle{i}")
            self.call(f"cycle{i}_close","invoke",id="library.action.back")
            self.snapshot(f"cycle{i}_home",lambda n:"home.music" in n)
            self.wait(lambda:self.hover(8)==0 and self.hover(7)==0,f"cycle{i} released")
        self.evidence["registration_cycles"]=12
        # Home (not registered) must still open the existing single-file
        # WM_DROPFILES route, then the compact region registers normally.
        require(self.ui.message(self.hwnd,0x8157,1,0)==1,"legacy Home file drop")
        self.wait(lambda:self.metric(70)==1 and self.metric(790)==1,"legacy opens synthetic document",15)
        self.snapshot("compact_open",lambda n:"studio.compact" in n)
        self.exercise(2,1)
        self.close()
        self.client.finish(); self.client=None
        self.evidence["passed"]=True

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for n in ("exe","bank","output","commit"): parser.add_argument(n)
    a=parser.parse_args()
    proof=Proof(a.exe,a.bank,a.output,a.commit,standalone=True)
    with tempfile.TemporaryDirectory(prefix="pianino-ole-hover-") as d:
        try: proof.run(Path(d))
        except BaseException as e:
            proof.evidence["failure"]=f"{type(e).__name__}: {e}"
            proof.evidence["failure_state"]=proof.failure_state()
            raise
        finally:
            if proof.client is not None: proof.client.cleanup()
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill(); proof.process.wait(timeout=10)
            proof.evidence["duration_ms"]=round((time.monotonic()-proof.started)*1000)
            (proof.output/"ole-hover-check.json").write_text(json.dumps(proof.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(dict(passed=True,registration_cycles=12,observations=proof.evidence["observations"]),ensure_ascii=False))

if __name__=="__main__": main()
