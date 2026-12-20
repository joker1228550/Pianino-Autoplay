#!/usr/bin/env python3
"""Owned native Sound/output selector and actual MIDI worker trace proof.

Usage: python -B midi_output_window.py EXE BANK OUTPUTDIR COMMIT [--standalone]
Only real UIA patterns perform product actions. The --ci ports are distinct
diagnostic identities and cannot be opened through the physical WinMM adapter.
The MIDI trace message is read-only; no clock or playback event is injected.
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
from midi_output_receipt import (ROOT, SCHEMA, TRACE_SCHEMA, SUBDIR, CI, RATE,
    FLAGS, METRICS, SOUND, STEPS, FRAMES, TRACE_KINDS, MESSAGES, NEGATIVE, SNAPSHOT_ATTEMPTS,
    fixture_bytes, sources, snapshot_reply, view_contract, trace_contract, verify, negative_controls)


class Proof(NativeProof):
    def __init__(self,exe,bank,output,commit,*,standalone=False):
        self.exe,self.bank=(Path(p).resolve(strict=True) for p in (exe,bank))
        parent=Path(output).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}",commit),"MIDI proof requires an exact commit")
        self.output=parent/SUBDIR; self.output.mkdir()
        self.midi=self.output/"midi-output-fixture.mid"; self.midi.write_bytes(fixture_bytes())
        self.ui,self.process,self.hwnd,self.client=Win32(),None,None,None
        self.waiting_for,self.expected="initialization",{}
        self.started=time.monotonic()
        self.evidence=dict(schema=SCHEMA,commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            worker_sha256=sha256(self.exe.with_name("pianino-profile.exe").read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            fonts=font_inventory(self.exe.parent/"fonts"),
            loader_sha256=sha256((self.exe.parent/"WebView2Loader.dll").read_bytes()).hexdigest(),
            passed=False,cleanup_errors=[],clean_exits=0,processes=[],process_exits=[],
            commands=[],observations=[],captures=[],source_files=[],
            main_window_bound=not standalone,diagnostic_worker_only=True,
            origin="focused-inputs" if standalone else "main-window",**dict.fromkeys(FLAGS,False))
        self.evidence["fixture"]=self.file_row(self.midi)
        if standalone:
            raw=(parent.parent/"inputs.json").read_bytes(); inputs=parse_json(raw)
            require(inputs.get("fonts")==self.evidence["fonts"]
                    and inputs.get("loader_sha256")==self.evidence["loader_sha256"],
                    "MIDI prepared assets differ")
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
            require(len(header)==3 and header[1]==b"blob","MIDI source is not committed: "+name)
            size=int(header[2]); cursor=end+1; raw=stream[cursor:cursor+size]; cursor+=size+1
            require(raw==(ROOT/name).read_bytes(),"MIDI uncommitted source: "+name)
            self.evidence["source_files"].append(dict(file=name,bytes=len(raw),sha256=sha256(raw).hexdigest()))
        require(cursor==len(stream),"MIDI source stream bound")

    @staticmethod
    def file_row(path):
        raw=path.read_bytes()
        return dict(file=path.name,bytes=len(raw),sha256=sha256(raw).hexdigest())

    def owned(self):
        require(self.process is not None and self.process.poll() is None and self.hwnd,
                "MIDI process has exited")
        pid=W.DWORD()
        require(self.ui.pid(self.hwnd,C.byref(pid)) and pid.value==self.process.pid
                and self.ui.is_window(self.hwnd),"MIDI HWND ownership changed")

    def probe(self,key,index=0):
        self.owned()
        return self.ui.message(self.hwnd,CI,key,index)

    def probes(self):
        return {str(key):self.probe(key) for key in (0,2,3,4,5,6,7)}

    def call(self,label,op,**args):
        self.waiting_for=label
        return self.client.call(label,op,**args)

    def invoke(self,label,identifier):
        self.call(label,"invoke",id=identifier)

    def negative(self,label,op,**args):
        response=self.call(label,op,allow_error=True,**args)
        require(response.get("ok") is False and response.get("error")==NEGATIVE[label],
                "MIDI retained/disabled action did not refuse: "+label)

    def launch(self,work,label,*,ci=True,song=True):
        work.mkdir(parents=True,exist_ok=True)
        self.work,self.label,self.ci=work,label,ci
        self.settings=(work/"desktop-settings.v1" if ci else
                       work/"LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1")
        env={k:v for k,v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work/"LocalAppData"),APPDATA=str(work/"Roaming"),
            PIANINO_DESKTOP_PROFILE=str(self.settings),PIANINO_LIBRARY_DIR=str(work/"Music"),
            PIANINO_RECOVERY_DIR=str(work/"Versions"),PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(work/"direct.bgra"),
            PIANINO_CLIENT_FRAME=str(work/"submitted.bgra"))
        args=[str(self.exe)]+(["--ci","--extended-keys"] if ci else [])+[str(self.bank)]+([str(self.midi)] if song else [])
        self.process=subprocess.Popen(args,cwd=self.exe.parent,env=env,
                                      stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        self.wait(lambda:bool(self.ui.find(self.process,MAIN_CLASS)),"MIDI owned window creation",25)
        windows=self.ui.find(self.process,MAIN_CLASS)
        require(len(windows)==1,"MIDI ambiguous owned window")
        self.hwnd=windows[0]
        if ci and song:
            # 695 is the loading destination (Startup=3); 70 counts score notes.
            self.wait(lambda:self.metric(695)==3 and self.metric(697)==1
                      and not self.metric(690) and self.metric(70)==4,
                      "MIDI synthetic document preparation",25,
                      expected={"695":3,"697":1,"690":0,"70":4})
        self.resize(); self.ui.foreground(self.hwnd); self.owned()
        self.evidence["processes"].append(dict(label=label,ci=ci,pid=self.process.pid,hwnd=int(self.hwnd)))
        if self.client is None: self.client=Client(self.output,self.evidence)
        self.call(label+"_bind","bind",pid=self.process.pid,hwnd=int(self.hwnd))

    def snapshot(self,step,predicate):
        for attempt in range(SNAPSHOT_ATTEMPTS):
            nodes=self.read_snapshot(step,attempt)
            if nodes is not None and predicate(nodes): return nodes
            time.sleep(.025)
        raise ValueError("MIDI visible state did not settle: "+step)

    def read_snapshot(self,step,attempt):
        self.owned()
        response=self.call(f"{step}_snapshot_{attempt}","snapshot",allow_error=True)
        # Opening the output picker enumerates devices asynchronously. A
        # replaced element invalidates an in-flight read, never a user action.
        # Both the failed read and its bounded successor remain in the log.
        if not snapshot_reply(response): return None
        return tree(response["result"],self.process.pid)

    def ready_sound(self,step):
        self.wait(lambda:self.sound(80)==1 and self.sound(81)==0 and self.sound(94)>0,
                  step+" prepared sound",25)
        return self.snapshot(step,lambda n:n.get("sound.apply",{}).get("enabled") is True)

    def next_output(self,label,cursor):
        self.invoke(label,"sound.output.next")
        self.wait(lambda:self.sound(95)==cursor,label+" output identity")
        self.snapshot(label,lambda n:n.get("sound.output.device",{}).get("help","").startswith(f"Выход {cursor+1} из 5."))

    def picker(self,prefix,index):
        self.invoke(prefix+"_sound","studio.sound"); self.ready_sound(prefix+"_sound")
        self.invoke(prefix+"_output","sound.output")
        self.snapshot(prefix+"_output",lambda n:"sound.output.next" in n)
        for at in range(index): self.next_output(f"{prefix}_next_{at}",at+1)

    def choose(self,label):
        self.snapshot(label+"_enabled",lambda n:n.get("sound.output.select",{}).get("enabled") is True)
        self.invoke(label,"sound.output.select"); self.ready_sound(label)

    def actual_trace(self,step,command,kind):
        expected=len(MESSAGES[kind])
        self.wait(lambda:self.probe(0)==expected and self.probe(2)==int(kind.endswith("stopped")),
                  step+" actual Session delivery",8)
        for _ in range(8):
            before=self.probes()
            require(before["0"]==expected and 0<=expected<=16384,"MIDI recorder count changed unexpectedly")
            messages=[self.probe(1,index) for index in range(expected)]
            end=self.probe(1,expected); after=self.probes()
            if before==after and end==-1:
                value=dict(schema=TRACE_SCHEMA,method="owned HWND readonly 0x8169",
                    step=step,command=command,pid=self.process.pid,hwnd=int(self.hwnd),
                    diagnostic=True,physical=False,values=after,messages=messages,end_probe=end)
                trace_contract(value,kind)
                path=self.output/(step+".midi-trace.json")
                path.write_text(json.dumps(value,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
                return after,self.file_row(path)
            time.sleep(.005)
        raise ValueError("MIDI actual trace did not stabilize")

    def observe(self,step):
        require(step==STEPS[len(self.evidence["observations"])],"MIDI observation order")
        last=None
        for attempt in range(SNAPSHOT_ATTEMPTS):
            nodes=self.read_snapshot(step,attempt)
            if nodes is None:
                last="UIA element retired during snapshot"; time.sleep(.025); continue
            row=dict(step=step,pid=self.process.pid,hwnd=int(self.hwnd),
                command=len(self.evidence["commands"]),
                values={str(k):self.metric(k) for k in METRICS} if self.ci else None,
                sound={str(k):self.sound(k) for k in SOUND} if self.ci else None,
                trace_probe=self.probes(),trace=None,settings=dict(exists=self.settings.exists()))
            try: view_contract(step,nodes,row)
            except (ValueError,AssertionError,KeyError) as error:
                last=error; time.sleep(.025); continue
            break
        else: raise ValueError(f"MIDI state {step} did not settle: {last}")
        kind=TRACE_KINDS.get(step)
        if kind: row["trace_probe"],row["trace"]=self.actual_trace(step,row["command"],kind)
        require(row["settings"]=={"exists":False},"MIDI selection unexpectedly persisted output")
        self.evidence["observations"].append(row)
        if step in FRAMES:
            self.capture(step+".png")
            item=self.evidence["captures"][-1]
            item.update(step=step,command=row["command"],pid=self.process.pid,hwnd=int(self.hwnd),
                        bytes=(self.output/item["file"]).stat().st_size)
        return nodes

    def close(self):
        self.owned(); row=dict(label=self.label,pid=self.process.pid,code=0)
        super().close(); self.evidence["process_exits"].append(row)

    def failure_state(self):
        state=dict(step=self.waiting_for,expected=self.expected,
                   child_exit=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(pid=self.process.pid,hwnd=int(self.hwnd),trace=self.probes(),
                    values={str(k):self.metric(k) for k in METRICS} if self.ci else None,
                    sound={str(k):self.sound(k) for k in SOUND} if self.ci else None)
            except Exception as error: state["readback_error"]=f"{type(error).__name__}: {error}"
        return state

    def run(self,work):
        self.launch(work,"document"); self.observe("initial_studio")
        self.invoke("open_sound","studio.sound"); self.ready_sound("first_pcm"); self.observe("pcm_ready")
        self.call("keep_pcm_apply","keep",id="sound.apply",key="pcm-apply")
        self.invoke("open_output","sound.output")
        self.snapshot("first_output",lambda n:"sound.output.next" in n)
        for at in range(3): self.next_output(f"first_next_{at}",at+1)
        self.observe("port0_empty")
        self.call("reserve_before_source","toggle",id="sound.output.channel.1"); self.observe("port0_channel")
        self.invoke("choose_source_zero","sound.output.source-next"); self.observe("port0_ready")
        self.call("keep_port_channel","keep",id="sound.output.channel.1",key="port-channel")
        self.negative("stale_pcm_apply","retained-invoke",key="pcm-apply"); self.observe("stale_apply_safe")
        self.next_output("second_same_name",4); self.observe("port1_reset")
        self.negative("stale_port_channel","retained-toggle",key="port-channel"); self.observe("stale_channel_safe")
        self.negative("disabled_channel","toggle",id="sound.output.channel.9"); self.observe("unsupported_safe")
        self.invoke("choose_source_one","sound.output.source-previous")
        self.snapshot("port1_source_chosen",lambda n:n.get("sound.output.source",{}).get("name")=="Исходный MIDI-порт 1 · 0 нот")
        self.call("reserve_second","toggle",id="sound.output.channel.1"); self.observe("port1_ready")
        self.invoke("cancel_picker","sound.output.cancel"); self.observe("picker_cancelled")
        self.invoke("reopen_output","sound.output")
        self.snapshot("cancel_output",lambda n:"sound.output.next" in n)
        for at in range(4): self.next_output(f"cancel_next_{at}",at+1)
        self.invoke("cancel_source_one","sound.output.source-previous")
        self.snapshot("cancel_source",lambda n:n.get("sound.output.source",{}).get("name")=="Исходный MIDI-порт 1 · 0 нот")
        self.call("cancel_reserve","toggle",id="sound.output.channel.1")
        self.choose("cancel_choose"); self.observe("cancel_draft")
        self.call("keep_cancel_apply","keep",id="sound.apply",key="cancel-apply")
        self.invoke("cancel_midi_draft","sound.cancel"); self.observe("midi_cancelled")
        self.negative("stale_cancelled_apply","retained-invoke",key="cancel-apply"); self.observe("stale_cancelled_safe")
        self.picker("actual",3)
        self.invoke("actual_source","sound.output.source-next")
        self.snapshot("actual_source",lambda n:n.get("sound.output.source",{}).get("name")=="Исходный MIDI-порт 0 · 0 нот")
        self.call("actual_reserve","toggle",id="sound.output.channel.1")
        self.choose("actual_choose"); self.observe("port0_selected")
        self.invoke("actual_apply","sound.apply"); self.observe("applied_no_start")
        self.invoke("start","studio.play")
        self.wait(lambda:self.metric(740)==2 and self.probe(0)==len(MESSAGES["initial"]),"MIDI actual start",15)
        self.observe("playing")
        self.invoke("pause","studio.pause"); self.wait(lambda:self.metric(740)==3,"MIDI pause cleanup")
        self.observe("paused")
        self.invoke("resume","studio.pause")
        self.wait(lambda:self.metric(740)==2 and self.probe(0)==len(MESSAGES["resumed"]),"MIDI resume reconstruction")
        self.observe("resumed")
        self.invoke("stop","studio.stop"); self.wait(lambda:self.metric(740)==4 and self.probe(2)==1,"MIDI stop close")
        self.observe("stopped")
        self.invoke("cue_sound","studio.sound"); self.ready_sound("cue_sound")
        self.invoke("cue_five","sound.later")
        self.wait(lambda:self.sound(84)==5*RATE,"MIDI first cue")
        self.snapshot("cue_five",lambda n:n.get("sound.position",{}).get("name")=="Старт MIDI 00:05.0")
        self.invoke("cue_ten","sound.later"); self.observe("cue_ready")
        self.invoke("cue_apply","sound.apply"); self.observe("cue_applied")
        self.invoke("cue_start","studio.play")
        self.wait(lambda:self.metric(740)==2 and self.metric(0)>=12*RATE and self.probe(0)==len(MESSAGES["cue"]),
                  "MIDI cue seed plus real later event",12)
        self.observe("cue_playing")
        self.invoke("cue_stop","studio.stop"); self.wait(lambda:self.metric(740)==4 and self.probe(2)==1,"MIDI cue stop")
        self.observe("cue_stopped")
        self.invoke("other_sound","studio.sound"); self.ready_sound("other_sound")
        self.invoke("other_output","sound.output")
        self.snapshot("other_output",lambda n:n.get("sound.output.device",{}).get("help","").startswith("Выход 4 из 5."))
        self.next_output("other_port",4)
        self.invoke("other_source","sound.output.source-previous")
        self.snapshot("other_source",lambda n:n.get("sound.output.source",{}).get("name")=="Исходный MIDI-порт 1 · 0 нот")
        self.call("other_reserve","toggle",id="sound.output.channel.1")
        self.choose("other_choose"); self.observe("second_ready")
        self.invoke("other_apply","sound.apply"); self.observe("second_applied")
        self.invoke("other_start","studio.play")
        self.wait(lambda:self.metric(740)==2 and self.probe(0)==len(MESSAGES["second"]),"MIDI exact second identity",15)
        self.observe("second_playing")
        self.invoke("other_stop","studio.stop"); self.wait(lambda:self.metric(740)==4 and self.probe(2)==1,"MIDI second stop")
        self.observe("second_stopped"); self.close()
        self.launch(work,"restart")
        self.invoke("restart_sound","studio.sound"); self.ready_sound("restart_sound"); self.observe("restart_pcm"); self.close()
        self.launch(work/"ordinary","ordinary",ci=False,song=False)
        self.observe("ordinary_home"); self.close()
        self.evidence["fixture_after_sha256"]=sha256(self.midi.read_bytes()).hexdigest()
        require(self.midi.read_bytes()==fixture_bytes(),"MIDI output altered its source")
        self.client.finish(); self.client=None; self.evidence["passed"]=True


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("exe","bank","output","commit"): parser.add_argument(name)
    parser.add_argument("--standalone",action="store_true"); args=parser.parse_args()
    proof=Proof(args.exe,args.bank,args.output,args.commit,standalone=args.standalone)
    with tempfile.TemporaryDirectory(prefix="pianino-midi-output-") as directory:
        try: proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"]=f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"]=proof.failure_state(); raise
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
