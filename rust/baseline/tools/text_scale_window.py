#!/usr/bin/env python3
"""Owned-window 100/110/125% reflow, explicit Save/Cancel and restart proof.

Usage: python -B text_scale_window.py EXE BANK OUTPUTDIR COMMIT [--standalone]
Only the visible Controls/search/appearance route changes settings. The fixture
is ten synthetic notes; no OS text setting, physical input or audio is used.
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
from appearance_receipt import origin
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from draft_transfer_inputs import inventory as font_inventory
from text_scale_receipt import (ROOT, SCHEMA, SUBDIR, CI, FLAGS, METRICS, STAGES,
                                fixture_bytes, sources, geometry, glyph_contract,
                                font_files, verify, negative_controls)


class Proof(NativeProof):
    def __init__(self,exe,bank,output,commit,*,standalone=False):
        self.exe,self.bank=(Path(p).resolve(strict=True) for p in (exe,bank))
        parent=Path(output).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}",commit),"text-scale exact commit required")
        self.output=parent/SUBDIR; self.output.mkdir()
        self.midi=self.output/"text-scale-fixture.mid"; self.midi.write_bytes(fixture_bytes())
        self.ui,self.process,self.hwnd,self.client=Win32(),None,None,None
        self.waiting_for,self.expected="initialization",{}
        self.started=time.monotonic()
        self.evidence=dict(schema=SCHEMA,commit=commit,exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),passed=False,cleanup_errors=[],
            clean_exits=0,processes=[],process_exits=[],commands=[],observations=[],captures=[],
            source_files=[],main_window_bound=not standalone,
            origin="focused-inputs" if standalone else "main-window",**dict.fromkeys(FLAGS,False))
        self.evidence["fixture"]=self.file_row(self.midi)
        self.evidence["fonts"]=font_files(self.exe)
        if standalone:
            raw=(parent.parent/"inputs.json").read_bytes(); inputs=parse_json(raw)
            self.evidence["worker_sha256"]=sha256(self.exe.with_name("pianino-profile.exe").read_bytes()).hexdigest()
            require(font_inventory(self.exe.parent/"fonts") == inputs.get("fonts")
                    and sha256((self.exe.parent/"WebView2Loader.dll").read_bytes()).hexdigest() == inputs.get("loader_sha256"),
                    "text-scale prepared assets differ")
            name,key="focused-inputs.json","focused_inputs"
        else:
            raw=(parent/"window-check.json").read_bytes(); name,key="parent-window-check.json","parent_proof"
        retained=self.output/name; retained.write_bytes(raw); self.evidence[key]=self.file_row(retained)
        origin(self.output,self.evidence,self.exe,self.bank,commit)
        names=sources()
        stream=subprocess.check_output(["git","cat-file","--batch"],
            input="".join(f"{commit}:{name}\n" for name in names).encode(),cwd=ROOT)
        cursor=0
        for name in names:
            end=stream.index(b"\n",cursor); header=stream[cursor:end].split()
            require(len(header)==3 and header[1]==b"blob","uncommitted text-scale source: "+name)
            size=int(header[2]); cursor=end+1
            raw=stream[cursor:cursor+size]; cursor+=size+1
            require(raw==(ROOT/name).read_bytes(),"uncommitted text-scale source: "+name)
            self.evidence["source_files"].append(dict(file=name,bytes=len(raw),sha256=sha256(raw).hexdigest()))
        require(cursor==len(stream),"text-scale source stream bound")

    @staticmethod
    def file_row(path):
        raw=path.read_bytes()
        return dict(file=path.name,bytes=len(raw),sha256=sha256(raw).hexdigest())

    def owned(self):
        require(self.process is not None and self.process.poll() is None and self.hwnd,
                "text-scale process has exited")
        pid=W.DWORD()
        require(self.ui.pid(self.hwnd,C.byref(pid)) and pid.value==self.process.pid
                and self.ui.is_window(self.hwnd),"text-scale window ownership changed")

    def appearance(self,key):
        self.owned()
        return self.ui.message(self.hwnd,CI,key)

    def call(self,label,op,**args):
        self.waiting_for=label
        return self.client.call(label,op,**args)

    def launch(self,work,label,*,song=False):
        work.mkdir(parents=True,exist_ok=True)
        self.work,self.label=work,label
        self.settings=work/"LocalAppData/PianinoStudio/NeonPreview/appearance-settings.v1"
        env={k:v for k,v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work/"LocalAppData"),APPDATA=str(work/"Roaming"),
            PIANINO_DESKTOP_PROFILE=str(work/"desktop-settings.v1"),PIANINO_LIBRARY_DIR=str(work/"Music"),
            PIANINO_RECOVERY_DIR=str(work/"Versions"),PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(work/"direct.bgra"),PIANINO_CLIENT_FRAME=str(work/"submitted.bgra"),
            PIANINO_TEXT_LAYOUT=str(work/"text-layout.json"))
        args=[str(self.exe),"--ci","--extended-keys",str(self.bank)]+([str(self.midi)] if song else [])
        self.process=subprocess.Popen(args,cwd=self.exe.parent,env=env,
                                      stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        self.wait(lambda:bool(self.ui.find(self.process,MAIN_CLASS)),"text-scale window creation",25)
        windows=self.ui.find(self.process,MAIN_CLASS)
        require(len(windows)==1,"ambiguous owned text-scale window")
        self.hwnd=windows[0]
        if song:
            # 695 identifies Startup; the separate score metric 70 counts notes.
            self.wait(lambda:self.metric(695)==3 and self.metric(697)==1
                      and not self.metric(690) and self.metric(70)==10,
                      "text-scale synthetic document",25,
                      expected={"695":3,"697":1,"690":0,"70":10})
        else:
            self.wait(lambda:self.metric(315)==1,"text-scale empty Home",15)
        require(self.appearance(0)==1,"text-scale CI protocol absent")
        self.resize(); self.ui.foreground(self.hwnd); self.owned()
        self.evidence["processes"].append(dict(label=label,ci=True,pid=self.process.pid,hwnd=int(self.hwnd)))
        if self.client is None: self.client=Client(self.output,self.evidence,startup_timeout=45)
        self.call(label+"_bind","bind",pid=self.process.pid,hwnd=int(self.hwnd))

    def snapshot(self,step,predicate):
        for attempt in range(30):
            response=self.call(f"{step}_snapshot_{attempt}","snapshot")
            nodes=tree(response["result"],self.process.pid)
            if predicate(nodes): return nodes
            time.sleep(.025)
        raise ValueError("text-scale visible state did not settle: "+step)

    def observe(self,step):
        spec=next(s for s in STAGES if s[0]==step)
        _,page,percent,file_percent,capture=spec
        scope={"home":1,"studio":2,"source":3,"appearance":0}[page]
        expected={31:percent,32:percent if scope else 100,33:scope,
                  34:125 if page=="appearance" else 0,35:int(page=="appearance"),36:int(page=="appearance")}
        self.wait(lambda:all(self.appearance(k)==v for k,v in expected.items()),step,expected=expected)
        def visible(nodes):
            if page=="appearance": return nodes.get("appearance.scales",{}).get("selection")==["appearance.scale.125"]
            if page=="home": return "home.controls" in nodes
            if page=="studio": return "studio.play" in nodes
            return "source.notes" in nodes and nodes["source.notes"].get("scroll",{}).get("vertical_percent")==(
                    100 if step=="source_125_scrolled" else 0)
        nodes=self.snapshot(step,visible)
        geometry(nodes,page,percent)
        settings=dict(exists=False)
        if self.settings.exists():
            raw=self.settings.read_bytes(); retained=self.output/(step+".settings.bin"); retained.write_bytes(raw)
            settings=dict(exists=True,**self.file_row(retained))
        require((not settings["exists"] and file_percent is None) or
                (file_percent is not None and self.settings.read_bytes()==b"PNAPPR1\0"+bytes((file_percent,))),
                "text-scale settings transition differs")
        command=len(self.evidence["commands"])
        row=dict(step=step,pid=self.process.pid,hwnd=int(self.hwnd),command=command,
                 appearance={str(k):self.appearance(k) for k in expected},
                 values={str(k):self.metric(k) for k in METRICS},settings=settings,layout=None)
        require(row["values"]["0"]==row["values"]["43"]==0,"text-scale activated playback")
        self.evidence["observations"].append(row)
        if capture:
            layout_path=self.work/"text-layout.json"; layout_path.unlink(missing_ok=True)
            self.capture(step+".png")
            item=self.evidence["captures"][-1]
            item.update(step=step,command=command,pid=self.process.pid,hwnd=int(self.hwnd),
                        bytes=(self.output/item["file"]).stat().st_size)
            if scope:
                raw=layout_path.read_bytes()
                retained=self.output/(step+".layout.json"); retained.write_bytes(raw)
                row["layout"]=dict(capture=step+".png",**self.file_row(retained))
                glyph_contract(raw,nodes,page,percent)
            else:
                require(not layout_path.exists(),"unsupported panel produced main layout receipt")
        return nodes

    def settings_choice(self,prefix,page,percent,*,cancel=False):
        self.call(prefix+"_controls","invoke",id=page+".controls")
        self.snapshot(prefix+"_controls",lambda n:"controls.find" in n)
        self.call(prefix+"_find","invoke",id="controls.find")
        self.snapshot(prefix+"_find",lambda n:n.get("controls.find",{}).get("value")=="")
        self.call(prefix+"_query","set-value",id="controls.find",text="масштаб текст")
        self.snapshot(prefix+"_query",lambda n:"controls.open-appearance" in n)
        self.call(prefix+"_open","invoke",id="controls.open-appearance")
        self.snapshot(prefix+"_open",lambda n:"appearance.save" in n)
        self.call(prefix+"_choose","select",id=f"appearance.scale.{percent}")
        self.snapshot(prefix+"_choose",lambda n:n.get("appearance.scales",{}).get("selection")==[f"appearance.scale.{percent}"])
        self.wait(lambda:self.appearance(34)==percent,prefix+" draft")
        if cancel: self.observe("cancel_draft_125")
        self.call(prefix+"_finish","invoke",id="appearance.cancel" if cancel else "appearance.save")
        self.snapshot(prefix+"_finished",lambda n:"controls.cancel" in n and "appearance.save" not in n)
        self.call(prefix+"_return","invoke",id="controls.cancel")
        self.snapshot(prefix+"_returned",lambda n:page+".controls" in n)

    def close(self):
        self.owned(); row=dict(label=self.label,pid=self.process.pid,code=0)
        super().close(); self.evidence["process_exits"].append(row)

    def failure_state(self):
        value=dict(step=self.waiting_for,expected=self.expected,
                   child_exit=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                value.update(pid=self.process.pid,hwnd=int(self.hwnd),
                    appearance={str(k):self.appearance(k) for k in range(31,37)},
                    values={str(k):self.metric(k) for k in METRICS})
            except Exception as error: value["readback_error"]=f"{type(error).__name__}: {error}"
        return value

    def run(self,work):
        self.launch(work,"home")
        self.observe("home_100")
        self.settings_choice("cancel","home",125,cancel=True)
        self.observe("home_cancelled_100")
        self.settings_choice("home110","home",110); self.observe("home_110")
        self.settings_choice("home125","home",125); self.observe("home_125")
        self.close()
        self.launch(work,"document",song=True); self.observe("studio_125")
        self.call("source125_open","invoke",id="studio.source"); self.observe("source_125")
        self.call("source125_bottom","scroll-percent",id="source.notes",horizontal=-1,vertical=100)
        self.observe("source_125_scrolled")
        self.call("source125_top","scroll-percent",id="source.notes",horizontal=-1,vertical=0)
        self.observe("source_125_restored")
        self.call("source125_close","invoke",id="source.action.back")
        self.snapshot("source125_closed",lambda n:"studio.controls" in n)
        self.settings_choice("studio110","studio",110); self.observe("studio_110")
        self.call("source110_open","invoke",id="studio.source"); self.observe("source_110")
        self.call("source110_close","invoke",id="source.action.back")
        self.snapshot("source110_closed",lambda n:"studio.controls" in n)
        self.settings_choice("studio100","studio",100); self.observe("studio_100")
        self.call("source100_open","invoke",id="studio.source"); self.observe("source_100")
        self.close()
        self.launch(work,"restart"); self.observe("restart_100"); self.close()
        self.evidence["fixture_after_sha256"]=sha256(self.midi.read_bytes()).hexdigest()
        require(self.midi.read_bytes()==fixture_bytes(),"text-scale changed synthetic MIDI")
        self.client.finish(); self.client=None
        self.evidence["passed"]=True


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("exe","bank","output","commit"): parser.add_argument(name)
    parser.add_argument("--standalone",action="store_true")
    args=parser.parse_args()
    proof=Proof(args.exe,args.bank,args.output,args.commit,standalone=args.standalone)
    with tempfile.TemporaryDirectory(prefix="pianino-text-scale-") as directory:
        try: proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"]=f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"]=proof.failure_state()
            raise
        finally:
            if proof.client is not None:
                try: proof.client.cleanup()
                except Exception as error: proof.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
            if proof.process is not None and proof.process.poll() is None:
                try: proof.process.kill(); proof.process.wait(timeout=10)
                except Exception as error: proof.evidence["cleanup_errors"].append(f"process: {type(error).__name__}: {error}")
            proof.evidence["duration_ms"]=round((time.monotonic()-proof.started)*1000)
            (proof.output/"check.json").write_text(json.dumps(proof.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    result=verify(proof.output,proof.exe,proof.bank,args.commit,require_main_window=not args.standalone)
    result["negative_controls"]=negative_controls(proof.output,proof.exe,proof.bank,args.commit)
    (proof.output/"readback.json").write_text(json.dumps(result,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(result,ensure_ascii=False))


if __name__=="__main__": main()
