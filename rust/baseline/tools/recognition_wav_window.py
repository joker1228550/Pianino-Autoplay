#!/usr/bin/env python3
"""Actual queue companion and Windows button proof; fixed writer fixture, no inference."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

import dettato_fifo_stock_playback as stock
import dettato_fifo_archive_export as wav
import dettato_eval as ev

ID="00000000000000000000000000000088"
require=ev.require


def run(exe,*args,ok=True):
    r=subprocess.run([str(exe),*map(str,args)],capture_output=True,timeout=120,check=False)
    require((r.returncode==0)==ok,"Unexpected companion result: "+r.stderr.decode("utf-8",errors="replace"))
    return r.stdout.decode("utf-8")


def snapshot(root):
    return {str(p.relative_to(root)):ev.digest(p) for p in sorted(root.rglob("*"))
            if p.is_file()}


def measure(target,portable,fixtures,evidence,os_name):
    evidence.mkdir()
    target=target.resolve()
    suffix=".exe" if os_name=="windows-2022" else ""
    profile=target/("pianino-profile"+suffix)
    bank=target/"bank.bin"
    with bank.open("xb") as stream:
        stream.write(stock.bank_bytes(portable))
    cases=[]
    for name,notes in (("Multiport",21),("Drums",2)):
        root=fixtures/name
        before=snapshot(root)
        verified=run(profile,"--recognition-check-result",root,ID,1)
        data=dict(line.split("=",1) for line in verified.splitlines() if "=" in line)
        require(int(data["notes"])==notes,"Wrong fixture note count")
        digest,outcome=data["result.sha256"],data["outcome.sha256"]
        output=evidence/(name+"-classic.wav")
        args=("--recognition-export-wav",root,ID,1,digest,output,"classic",outcome)
        receipt=run(profile,*args)
        expected=(f"status=exported-wav\njob={ID}\nattempt=1\nresult.sha256={digest}\n"
                  f"receipt.sha256={outcome}\ntone=classic\nrender=full-midi\n"
                  "encoding=pcm16-stereo-44100\ninput-audio=excluded\nactivation=none\n")
        require(receipt==expected,"Unexpected export binding")
        frames=(output.stat().st_size-44)//4
        actual=wav.inspect_wav(output,frames)
        run(profile,*args,ok=False)
        require(wav.inspect_wav(output,frames)==actual,"Existing WAV replaced")
        stale=evidence/(name+"-stale.wav")
        run(profile,"--recognition-export-wav",root,ID,1,digest,stale,"classic","0"*64,ok=False)
        require(not stale.exists() and not stale.with_suffix(".wav.partial").exists(),"Stale result published")
        require(snapshot(root)==before,"Ready queue files changed")
        row=dict(case=name,notes=notes,receipt=receipt,wav=actual,unchanged=True,overwrite_refused=True)
        if os_name=="windows-2022":
            import recognition_window as native
            gui=evidence/(name+"-native.wav")
            with native.Window(target/"pianino-neon.exe") as window:
                window.set(native.ROOT,root)
                window.click(native.CONNECT)
                window.wait(lambda: window.enabled(native.VERIFY),"Ready attempt selected")
                window.click(native.VERIFY)
                window.wait(lambda: window.enabled(native.EXPORT),"Verified MIDI")
                window.set(native.OUTPUT,gui)
                window.wait(lambda: window.text(native.EXPORT)=="Экспорт WAV" and window.enabled(native.EXPORT),
                            "Explicit WAV action")
                row["geometry"]=window.geometry()
                window.click(native.EXPORT)
                window.wait(lambda: "WAV сохранён:" in window.text(native.STATUS),"Actual WAV completion",60)
                require(gui.is_file() and wav.inspect_wav(gui,frames)==actual,"Native action exported different PCM")
                row["native_window"]=window.capture(evidence/(name+"-window.png"))
                row["native_pcm_exact"]=True
            require(snapshot(root)==before,"Native action changed Ready")
            gui.unlink()
        output.unlink()
        cases.append(row)
    require(ev.digest(bank)==stock.BANK_SHA,"Bundled bank changed")
    report=dict(schema="pianino-recognition-queue-wav-v1",os=os_name,
                cases=cases,source_inference=False,physical_accepted=False,release_accepted=False)
    ev.write_json(evidence/"result.json",report)
    print("RECOGNITION_QUEUE_WAV_PASS",json.dumps(report,ensure_ascii=False),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("target","portable","fixtures","evidence"):
        p.add_argument("--"+name,type=Path,required=True)
    p.add_argument("--os",required=True,choices=("ubuntu-24.04","windows-2022"))
    a=p.parse_args()
    measure(a.target,a.portable,a.fixtures,a.evidence,a.os)
