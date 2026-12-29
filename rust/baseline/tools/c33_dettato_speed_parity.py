"""Diagnostic speed/parity on C33: original-weight synthetic audio, never release."""
import argparse, hashlib, json, os, shutil, time, wave
from pathlib import Path
import dettato_eval as ev
import dettato_long_queue as long
from dettato_queue_acceptance import command,values
from c33_dettato_uninterrupted import PRODUCT,PORTABLE,WORKER
require=ev.require
SECONDS=48
COUNT=3
FRAMES=SECONDS*44100
ARMS=("generic-1","avx2-1","avx2-2","generic-2")

def make_source(path):
    phrase=path.parent/"phrase.wav"
    ev.fixture(phrase,44100,32,long.truth()[:6])
    with wave.open(str(phrase),"rb") as f: raw=f.readframes(32*44100)
    with wave.open(str(path),"wb") as out:
        out.setparams((1,2,44100,0,"NONE","not compressed"))
        out.writeframes(raw+raw[:16*44100*2])
    return long.pcm_digest(path,FRAMES)

def run(archive,avx,work,evidence):
    from portable_stock import stage_portable
    require(ev.digest(archive)==PORTABLE,"wrong C33 package")
    work.mkdir(); evidence.mkdir()
    stage_portable(archive,work/"bundle",PRODUCT)
    generic=work/"bundle/pianino-profile.exe"
    require(ev.digest(generic)==WORKER,"wrong exact worker")
    require(avx.is_file() and ev.digest(avx)!=WORKER,"missing distinct specialist")
    source=work/"source.wav"; pcm=make_source(source); src=ev.digest(source)
    models=long.models_at(work,evidence); rows=[]
    for label in ARMS:
        folder=evidence/label; folder.mkdir()
        worker=avx if label.startswith("avx2") else generic
        root=work/label
        def call(name,*args,code=0):
            return command(folder,name,[worker,*args],code=code,timeout=300)[0]
        call("init","--recognition-dettato-audio-init",root)
        plan=values(call("plan","--recognition-range-plan",root,source,0,SECONDS*1000000))
        require(plan["engine"]=="dettato-native" and plan["samples"]==str(FRAMES) and plan["source.sha256"]==src,"wrong source plan")
        job=plan["plan.sha256"][:32]
        call("add","--recognition-range-add",root,job,source,plan["plan.sha256"],0,SECONDS*1000000)
        d=root/"jobs"/job; cache=d/"dettato-checkpoints"
        require(long.pcm_digest(d/"input.wav",FRAMES)==pcm,"wrong job PCM")
        stats=long.owned(folder,"worker",[worker,"--recognition-dettato-run-checkpoint",root,job,1,models],time.monotonic()+1800)
        log=(folder/"worker.stdout.txt").read_text(encoding="utf8")
        actual=[x for x in log.splitlines() if x.startswith("stage=segment;")]
        require(actual==[f"stage=segment;done={i};total={COUNT};source=computed" for i in range(1,COUNT+1)] and values(log).get("status")=="ready","wrong actual context progress")
        manifest,blocks=long.inventory(cache)
        require(len(blocks)==COUNT,"incomplete checkpoints")
        outcome=values(call("result","--recognition-check-result",root,job,1));midi=d/"attempts/00000001/transcription.mid"
        require(outcome["status"]=="verified" and outcome["samples"]==str(FRAMES) and ev.digest(midi)==outcome["result.sha256"],"unverified native result")
        shutil.copyfile(midi,folder/"result.mid")
        shutil.copytree(cache,folder/"checkpoints")
        ev.verify_models(models)
        require(ev.digest(source)==src and long.pcm_digest(source,FRAMES)==pcm,"source mutated")
        row=dict(arm=label,worker_sha256=ev.digest(worker),input=pcm,source_sha256=src,measurement=stats,blocks=blocks,midi_sha256=ev.digest(midi),notes=len(ev.inspect_native_smf(midi.read_bytes(),SECONDS)["notes"]))
        rows.append(row);ev.write_json(folder/"receipt.json",row)
    ev.write_json(evidence/"run.json",dict(product=PRODUCT,portable=PORTABLE,seconds=SECONDS,rows=rows,diagnostic_only=True,production_accepted=False))
    readback(evidence)

def readback(evidence):
    run=ev.read_json(evidence/"run.json")
    require(run["product"]==PRODUCT and run["portable"]==PORTABLE and run["seconds"]==SECONDS and run["diagnostic_only"] is True and run["production_accepted"] is False,"wrong run identity")
    rows=run["rows"];require([r["arm"] for r in rows]==list(ARMS),"wrong order")
    expected=[dict(model=n,revision=r,file=f,bytes=s,sha256=h) for n,r,f,s,h in ev.pinned_files()]
    require(ev.read_json(evidence/"weights.json")==expected,"wrong model lock")
    for row in rows:
        folder=evidence/row["arm"]
        require(ev.read_json(folder/"receipt.json")==row and ev.read_json(folder/"worker.measurement.json")==row["measurement"],"per-arm receipt differs")
        _,blocks=long.inventory(folder/"checkpoints")
        require(blocks==row["blocks"] and len(blocks)==COUNT and ev.digest(folder/"result.mid")==row["midi_sha256"],"wrong actual result")
        require(row["notes"]==len(ev.inspect_native_smf((folder/"result.mid").read_bytes(),SECONDS)["notes"]),"wrong note count")
        log=(folder/"worker.stdout.txt").read_text(encoding="utf8")
        require([x for x in log.splitlines() if x.startswith("stage=segment;")]==[f"stage=segment;done={i};total={COUNT};source=computed" for i in range(1,COUNT+1)] and values(log).get("status")=="ready","wrong actual progress")
        s=row["measurement"];require(s["exit_code"]==0 and s["forced_exit"] is False and s["wall_ns"]>0 and s["cpu_ns"]>=0 and s["peak_bytes"]>0,"invalid actual measurement")
    require(rows[0]["worker_sha256"]==rows[3]["worker_sha256"]==WORKER and rows[1]["worker_sha256"]==rows[2]["worker_sha256"]!=WORKER,"worker identity differs")
    require(len({r["input"] for r in rows})==len({r["source_sha256"] for r in rows})==1,"inputs differ")
    # Whole checkpoint headers include target identity; compare complete
    # payload and PCM hashes, the actual MIDI bytes and note count instead.
    def sig(r):return [(b["pcm_sha256"],b["payload_sha256"],b["bytes"]) for b in r["blocks"]]
    parity=all(sig(r)==sig(rows[0]) and (evidence/r["arm"]/"result.mid").read_bytes()==(evidence/ARMS[0]/"result.mid").read_bytes() for r in rows)
    base=(rows[0]["measurement"]["wall_ns"]+rows[3]["measurement"]["wall_ns"])/2
    cand=(rows[1]["measurement"]["wall_ns"]+rows[2]["measurement"]["wall_ns"])/2
    report=dict(parity=parity,ratio=cand/base,wall_seconds={r["arm"]:r["measurement"]["wall_ns"]/1e9 for r in rows},memory_bytes={r["arm"]:r["measurement"]["peak_bytes"] for r in rows},cpu_seconds={r["arm"]:r["measurement"]["cpu_ns"]/1e9 for r in rows},candidate_for_further_research=parity and cand/base<=.83,full_T18_accepted=False,production_accepted=False)
    ev.write_json(evidence/"independent-summary.json",report)
    print(json.dumps(report,sort_keys=True),flush=True)

if __name__=="__main__":
    p=argparse.ArgumentParser();s=p.add_subparsers(dest="mode",required=True);r=s.add_parser("run")
    for key in ("archive","avx","work","evidence"):r.add_argument(key,type=lambda s:Path(s).resolve())
    q=s.add_parser("readback");q.add_argument("evidence",type=Path)
    a=p.parse_args()
    if a.mode=="run":run(a.archive,a.avx,a.work,a.evidence)
    else:readback(a.evidence)
