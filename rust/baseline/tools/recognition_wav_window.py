#!/usr/bin/env python3
"""Actual queue companion and Windows button proof; fixed writer fixture, no inference."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import time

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


def cancel_proof(profile, target, root, evidence, os_name):
    before = snapshot(root)
    data = dict(line.split("=",1) for line in run(
        profile,"--recognition-check-result",root,ID,1).splitlines() if "=" in line)
    require(int(data["notes"])==64,"Wrong long fixture")
    output = evidence/"cancel.wav"
    stage = output.with_suffix(".wav.partial")
    args = [str(profile),"--recognition-export-wav-cancellable",str(root),ID,"1",
            data["result.sha256"],str(output),"classic",data["outcome.sha256"]]
    # Closing before authorization must not start rendering.
    early=subprocess.run(args,input=b"",capture_output=True,timeout=30)
    require(early.returncode!=0 and "Операция отменена" in early.stderr.decode("utf-8")
            and not output.exists() and not stage.exists(),"Pre-start cancellation failed")
    # Observe the actual second-pass partial, not a guessed sleep duration.
    child=subprocess.Popen(args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    try:
        child.stdin.write(b"S")
        child.stdin.flush()
        deadline=time.monotonic()+180
        while not stage.exists():
            require(child.poll() is None and time.monotonic()<deadline,"No live partial WAV")
            time.sleep(.002)
        child.stdin.close()
        child.stdin=None
        stdout,stderr=child.communicate(timeout=60)
        require(child.returncode!=0 and not stdout
                and "Операция отменена" in stderr.decode("utf-8")
                and not output.exists() and not stage.exists(),"In-flight cancellation not clean")
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=15)
    require(snapshot(root)==before,"Cancellation altered Ready attempt")
    row=dict(prestart_cancelled=True,inflight_partial_observed=True,partial_removed=True,
             no_output=True,ready_unchanged=True)
    if os_name=="windows-2022":
        import recognition_window as native
        with native.Window(target/"pianino-neon.exe") as window:
            window.set(native.ROOT,root)
            window.click(native.CONNECT)
            window.wait(lambda:window.enabled(native.VERIFY),"Long Ready selected")
            window.click(native.VERIFY)
            window.wait(lambda:window.enabled(native.EXPORT),"Long Ready verified")
            window.set(native.OUTPUT,output)
            window.wait(lambda:window.text(native.EXPORT)=="Экспорт WAV","Explicit long WAV")
            window.click(native.EXPORT)
            window.wait(lambda:stage.exists() and window.enabled(native.CANCEL),"Live partial and Cancel",180)
            window.click(native.CANCEL)
            window.wait(lambda:"Экспорт WAV отменён" in window.text(native.STATUS),"Confirmed cancellation",60)
            require(not output.exists() and not stage.exists(),"UI cancellation left output")
            row["native_window"]=window.capture(evidence/"cancel-window.png")
            row["native_cancel_confirmed"]=True
            require(window.enabled(native.EXPORT),"Ready retry not available")
        require(snapshot(root)==before,"Native cancellation altered Ready attempt")
    # On a short fixture, a completed receipt must win over EOF sent later.
    # Existing non-cancellable export is independently checked in measure().
    return row


def measure(target,portable,fixtures,evidence,os_name,cancel_fixture=None):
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
        verified_path=evidence/(name+"-verified.wav")
        verified_receipt=run(profile,"--recognition-export-wav-verified",root,ID,1,digest,verified_path,"classic",outcome)
        pcm=(f'wav.frames={frames}\nwav.bytes={actual["bytes"]}\nwav.peak={actual["peak"]}\n'
             f'wav.nonzero-samples={actual["nonzero_samples"]}\nwav.sha256={actual["sha256"]}\n')
        require(verified_receipt==expected+pcm+"readback=verified-before-publication\n",
                "Actual readback receipt differs from independent reader")
        require(wav.inspect_wav(verified_path,frames)==actual,"Readback changed rendered bytes")
        require(run(profile,"--recognition-check-wav",verified_path,pcm)
                =="status=verified-wav\n"+pcm+"writes=none\n","Detached readback failed")
        original=verified_path.read_bytes()
        bad=evidence/(name+"-modified.wav")
        # Invert one nonzero, non-minimal sample. Keep geometry, abs peak
        # and nonzero count unchanged: only exact digest detects the mutation.
        altered=bytearray(original)
        for i in range(44,len(altered),2):
            value=int.from_bytes(altered[i:i+2],"little",signed=True)
            if value:
                altered[i:i+2]=(-value).to_bytes(2,"little",signed=True)
                break
        require(altered!=original,"Missing nonzero sample")
        bad.write_bytes(altered)
        run(profile,"--recognition-check-wav",bad,pcm,ok=False)
        require(bad.read_bytes()==altered,"Detached check wrote to damaged file")
        bad.unlink()
        bad.write_bytes(original[:-1])
        run(profile,"--recognition-check-wav",bad,pcm,ok=False)
        bad.unlink()
        run(profile,"--recognition-check-wav",verified_path,pcm.replace("wav.frames=","wav.frames=0"),ok=False)
        require(verified_path.read_bytes()==original,"Readback altered verified WAV")
        row["pcm_readback"]=dict(actual_receipt_exact=True,detached_verified=True,
                                 same_stats_changed_digest_refused=True,truncation_refused=True,
                                 noncanonical_receipt_refused=True)
        verified_path.unlink()
        output.unlink()
        cases.append(row)
    require(ev.digest(bank)==stock.BANK_SHA,"Bundled bank changed")
    report=dict(schema="pianino-recognition-queue-wav-v1",os=os_name,
                cases=cases,source_inference=False,physical_accepted=False,release_accepted=False)
    if cancel_fixture is not None:
        report["cancellation"]=cancel_proof(profile,target,cancel_fixture,evidence,os_name)
    ev.write_json(evidence/"result.json",report)
    print("RECOGNITION_QUEUE_WAV_PASS",json.dumps(report,ensure_ascii=False),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("target","portable","fixtures","evidence"):
        p.add_argument("--"+name,type=Path,required=True)
    p.add_argument("--os",required=True,choices=("ubuntu-24.04","windows-2022"))
    p.add_argument("--cancel-fixture",type=Path)
    a=p.parse_args()
    measure(a.target,a.portable,a.fixtures,a.evidence,a.os,a.cancel_fixture)
