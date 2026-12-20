#!/usr/bin/env python3
"""Actual Windows UIA routes against explicitly synthetic sound-take fixtures.

No device is opened, no user audio is captured, and no model is loaded.
The real companion inspects, recovers, and refuses an unavailable model.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import re
import struct
import subprocess
import time

from accessibility_window import Client
from browser_window import Win32
from diagnostic_export_window import Proof as Common, get_window, get_id, get_style
import recognition_window as native
from audio_diagnostics_receipt import (ROOT, SCHEMA, CLASS, CI, SIZE, IDS, SUBDIR, FLAGS,
    require, digest, inventory, row, sources, verify)


def fixture(root, ident, state):
    folder = root / ident; folder.mkdir()
    endpoint = digest(b"explicitly synthetic output; never an actual device")
    (folder / "capture.lock").write_bytes(b"PIANINO-AUDIO-LEASE-1\n")
    (folder / "capture.pending").write_text(f"PIANINO-AUDIO-PENDING-1\nid={ident}\nseconds=1\nendpoint.sha256={endpoint}\n", encoding="utf-8", newline="\n")
    if state == "interrupted": return
    pcm = b"\x64\0\x64\0" * 44100
    wav = b"RIFF"+struct.pack("<I",len(pcm)+36)+b"WAVEfmt "+struct.pack("<IHHIIHH",16,1,2,44100,176400,4,16)+b"data"+struct.pack("<I",len(pcm))+pcm
    meta = (json.dumps(dict(Schema=1,SyntheticFixture=True,AnalysisRun=False,Id=ident,
        Origin="CI packet fixture; not WASAPI or physical evidence"), separators=(",",":"))+"\n").encode()
    sender = "PIANINO-AUDIO-SENDER-1\ncoverage=p09-owned-musical-input\nlost=0\n"
    for pitch, qpc in ((60,200000),(64,2200000),(67,4200000)):
        sender += f"note=1,{pitch},1,{qpc}\nnote=1,{pitch},0,{qpc+100000}\n"
    sender = sender.encode()
    receipt = (f"PIANINO-AUDIO-CAPTURE-1\nid={ident}\nseconds=1\nendpoint.sha256={endpoint}\n"
        f"termination=finished\nstarted-qpc=90000\nended-qpc=10100000\nwave.sha256={digest(wav)}\n"
        f"metadata.sha256={digest(meta)}\nsender.sha256={digest(sender)}\nframes=44100\npackets=1\n"
        "inserted=0\noverlap=0\ndiscontinuities=0\ntimestamp-errors=0\ntruncated=0\nfirst-qpc=100000\n"
        "leading=0\ntrailing=0\nclipped=0\nuser-stopped=0\nfailed=0\nlimit-reached=1\n").encode()
    for name, raw in (("capture.wav",wav),("take.json",meta),("sender.manifest",sender),("capture.staged",receipt)):
        (folder/name).write_bytes(raw)
    if state != "unpublished": (folder/"capture.receipt").write_bytes(receipt)
    if state == "stale_midi": (folder/"heard.mid").write_bytes(b"unbound stale MIDI fixture\n")
    if state == "corrupt": (folder/"capture.wav").write_bytes(wav[:-4])


class Panel(native.Window):
    def __init__(self, proof, hwnd):
        self.proof, self.hwnd, self.process = proof, hwnd, proof.host.process
        self.layout_dpi, self.clicks = None, 0

    def metric(self, key): return self.message(self.hwnd, CI, key)

    def geometry(self):
        self.proof.owned(); r=W.RECT()
        require(native.get_client(self.hwnd,C.byref(r)) and native.get_dpi(self.hwnd)==96
                and (r.right,r.bottom)==SIZE, "audio actual native size/DPI")
        return dict(client=list(SIZE),dpi=96)


class Proof(Common):
    def __init__(self, exe, bank, output, commit):
        self.exe,self.bank=(Path(p).resolve(strict=True) for p in (exe,bank)); self.worker=self.exe.with_name("pianino-profile.exe")
        self.output=Path(output).resolve(strict=True)/SUBDIR;self.output.mkdir()
        self.ui,self.host,self.panel,self.client=Win32(),None,None,None
        self.handle,self.started=None,time.monotonic()
        require(re.fullmatch(r"[0-9a-f]{40}",commit),"audio exact commit required")
        self.evidence=dict(schema=SCHEMA,commit=commit,passed=False,cleanup_errors=[],**dict.fromkeys(FLAGS,False),
            exe_sha256=digest(self.exe.read_bytes()),worker_sha256=digest(self.worker.read_bytes()),bank_sha256=digest(self.bank.read_bytes()),
            source_files=[],commands=[],observations=[],captures=[])
        names=sources();raw=subprocess.check_output(["git","cat-file","--batch"],cwd=ROOT,timeout=25,input="".join(f"{commit}:{n}\n" for n in names).encode())
        cursor=0
        for name in names:
            end=raw.index(b"\n",cursor);header=raw[cursor:end].split();require(len(header)==3 and header[1]==b"blob","audio uncommitted source")
            size,cursor=int(header[2]),end+1;data=raw[cursor:cursor+size];cursor+=size+1
            require(data==(ROOT/name).read_bytes(),"audio changed source: "+name);self.evidence["source_files"].append(row(name,data))
        require(cursor==len(raw),"audio source closure bound")
        folder=self.output/"fixtures";folder.mkdir()
        self.fixtures={name:(str(i)*32) for i,name in enumerate(("recorded","unpublished","stale_midi","interrupted","corrupt"),1)}
        for name,ident in self.fixtures.items(): fixture(folder,ident,name)
        self.evidence["fixtures"]=self.fixtures;self.evidence["fixture_before"]=inventory(folder)

    def wait(self, test, label, seconds=20):
        end=time.monotonic()+seconds
        while time.monotonic()<end:
            self.owned()
            if test():return
            time.sleep(.025)
        raise ValueError("audio native timeout: "+label+": "+(self.panel.text(119) if self.panel else ""))

    def launch(self):
        self.host=native.HostedWindow(self.exe,self.bank,self.output/"running-studio-profile",open_queue=False)
        self.handle=self.ui.open_process(0x00101000,False,self.host.process.pid);require(self.handle,"audio original process handle")
        image,count=C.create_unicode_buffer(32768),W.DWORD(32768)
        require(self.ui.process_image(self.handle,0,image,C.byref(count)) and Path(image.value).resolve(strict=True)==self.exe,"audio process image")
        self.evidence["process"]=dict(pid=self.host.process.pid,hwnd=int(self.host.main),ci=True,image_sha256=digest(Path(image.value).read_bytes()))
        self.client=Client(self.output,self.evidence,startup_timeout=45)
        self.call("home_bind","bind",hwnd=int(self.host.main),pid=self.host.process.pid)
        self.call("controls","invoke",id="home.controls");self.wait(lambda:self.host.metric(120)==1,"ordinary settings")
        self.call("search","invoke",id="controls.find");self.call("query","set-value",id="controls.find",text="проверка звучания")
        self.wait(lambda:self.host.metric(135)==1 and self.host.metric(137)==9,"unique sound diagnostic result")
        self.call("open","invoke",id="controls.open-audio-diagnostics")
        def locate():
            values=self.ui.find(self.host.process,CLASS)
            if len(values)==1:
                self.panel=Panel(self,values[0]);return all(native.child(values[0],i) for i in IDS)
            return False
        self.wait(locate,"modeless audio diagnostics window")
        self.call("audio_bind","bind-native-settings",hwnd=int(self.panel.hwnd),pid=self.host.process.pid)

    def observe(self, step, stage):
        self.wait(lambda:self.panel.metric(1)==stage and self.panel.metric(2)==0,step)
        geo=self.panel.geometry();ids=[];hwnd=get_window(self.panel.hwnd,5)
        while hwnd:
            require(len(ids)<40,"audio native child bound");ids.append(get_id(hwnd));hwnd=get_window(hwnd,2)
        require(sorted(ids)==sorted(IDS),"audio child inventory")
        point=W.POINT();require(native.client_to_screen(self.panel.hwnd,C.byref(point)),"audio native origin")
        controls={}
        for ident in IDS:
            hwnd=self.panel.control(ident);pid,rect=W.DWORD(),W.RECT()
            require(self.ui.pid(hwnd,C.byref(pid)) and self.ui.get_rect(hwnd,C.byref(rect)),"audio native control observation")
            controls[str(ident)]=dict(hwnd=int(hwnd),pid=pid.value,visible=bool(self.ui.visible(hwnd)),enabled=bool(self.ui.enabled(hwnd)),
                text=self.panel.text(ident),rect=[rect.left-point.x,rect.top-point.y,rect.right-point.x,rect.bottom-point.y])
            if ident==113: controls[str(ident)]["read_only"]=bool(get_style(hwnd,-16)&0x800)
        self.call(step+"_snapshot","snapshot")
        self.evidence["observations"].append(dict(step=step,stage=stage,pid=self.host.process.pid,hwnd=int(self.panel.hwnd),
            owner_hwnd=int(get_window(self.panel.hwnd,4)),owner_enabled=bool(self.ui.enabled(self.host.main)),pending=self.panel.metric(2),
            endpoint_count=self.panel.metric(5),engine_selection=self.panel.message(self.panel.control(114),0x147),
            **geo,controls=controls,command=len(self.evidence["commands"]),frame=self.host.metric(0),audition=self.host.metric(43)))
        if step in ("opened","recorded","recovered"):
            path=self.output/(step+".png");self.panel.capture(path);self.evidence["captures"].append(dict(step=step,image=self.file_row(path)))

    def select(self, name):
        self.action(name+"_source",103,self.output/"fixtures"/self.fixtures[name])

    def native(self):
        self.launch();self.observe("opened",0)
        self.select("recorded");self.action("inspect_recorded",110);self.observe("recorded",6)
        self.select("unpublished");self.observe("source_changed",0)
        self.action("inspect_unpublished",110);self.observe("unpublished",6)
        self.action("recover",111);self.observe("recovered",6)
        for name in ("stale_midi","interrupted"):
            self.select(name);self.action("inspect_"+name,110);self.observe(name,6)
        self.select("corrupt");self.action("inspect_corrupt",110);self.observe("corrupt_refused",8)
        self.select("recorded");self.action("inspect_before_analysis",110)
        self.wait(lambda:self.panel.metric(1)==6 and self.panel.metric(2)==0,"verified capture before explicit analysis")
        self.action("missing_model",115,self.output/"missing-models");self.action("analyze",117);self.observe("analysis_failed",8)
        hwnd=self.panel.hwnd;self.action("close",118);self.wait(lambda:not self.ui.is_window(hwnd),"audio clean close")
        self.client.finish();self.client=None;self.host.close();self.evidence["process_exit"]=self.host.process.returncode

    def run(self):
        try:
            self.native();self.evidence["fixture_after"]=inventory(self.output/"fixtures");self.evidence["passed"]=True
            (self.output/"check.json").write_text(json.dumps(self.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
            result=verify(self.output,self.exe,self.worker,self.bank,self.evidence["commit"])
        except BaseException as error:
            self.evidence["passed"]=False;self.evidence["error"]=f"{type(error).__name__}: {error}";raise
        finally:
            if self.client:self.client.cleanup()
            if self.host:self.host.abort()
            if self.handle:self.ui.close_handle(self.handle)
            (self.output/"check.json").write_text(json.dumps(self.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
        return result


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    for key in ("exe","bank","output","commit"):p.add_argument(key)
    a=p.parse_args();print(json.dumps(Proof(a.exe,a.bank,a.output,a.commit).run(),sort_keys=True))
