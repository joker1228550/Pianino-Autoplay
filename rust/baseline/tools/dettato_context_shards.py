#!/usr/bin/env python3
"""Compute disjoint FULL-source context sets with original native Dettato.
Independent assembly is an additional software diagnostic, not an uninterrupted
1800s acceptance or a production queue import.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil
import subprocess
import time
import wave

import dettato_eval as ev
import dettato_long_queue as long
from dettato_queue_acceptance import env

require = ev.require
GROUPS = ((0,15),(15,29),(29,43),(43,57),(57,71),(71,85),(85,99),(99,113))
MANIFEST = "context-proof.manifest"


def call(host,args,output,deadline):
    out = output.with_suffix(".stdout.txt")
    err = output.with_suffix(".stderr.txt")
    require(not out.exists() and not err.exists(),"Duplicate process")
    with out.open("xb") as stdout,err.open("xb") as stderr:
        p=subprocess.Popen([str(host),*map(str,args)],env=env(),stdout=stdout,stderr=stderr)
        try:
            while p.poll() is None:
                require(time.monotonic()<deadline,"Context proof wall deadline")
                time.sleep(.25)
        finally:
            if p.poll() is None:
                p.kill()
                p.wait(timeout=30)
    require(p.returncode==0,"Native proof refused: "+err.read_text(encoding="utf-8",errors="replace")[-2000:])
    return json.loads(out.read_text(encoding="utf-8")),err


def validate_blocks(path,first,end,source,total):
    manifest=(path/MANIFEST).read_bytes()
    require(0<len(manifest)<=4096,"Context manifest bound")
    text=manifest.decode("ascii")
    require(f"source.sha256={ev.digest(source)}\n" in text and f"segments={total}\n" in text
            and f"models.lock.sha256={ev.LOCK}\n" in text,"Wrong exact source/model geometry")
    require({p.name for p in path.iterdir()}=={MANIFEST,*[f"segment-{i:06}.pchk" for i in range(first,end)]},
            "Wrong partition members")
    rows=[]
    for i in range(first,end):
        p=path/f"segment-{i:06}.pchk"
        require(p.is_file() and not p.is_symlink() and p.stat().st_size<=long.MAX_BLOCK,"Invalid block")
        rows.append(long.block_record(p.read_bytes(),manifest,i))
    return manifest,rows


def shard(host,work,proof,group):
    work.mkdir(parents=True);proof.mkdir(parents=True)
    _,selected=long.make_sources(work)
    models=long.models_at(work,proof)
    first,end=GROUPS[group]
    begin=time.monotonic()
    status,trace=call(host,["--dettato-native-context-slice",models,selected,proof/"contexts",first,end],
                      proof/"process",begin+12600)
    require(status==dict(status="contexts-computed",first=first,end=end,total=long.SEGMENTS),
            "Wrong real partition receipt")
    manifest,rows=validate_blocks(proof/"contexts",first,end,selected,long.SEGMENTS)
    computed=[int(m[1]) for line in trace.read_text(encoding="utf-8").splitlines()
              if (m:=re.fullmatch(r"PN_CONTEXT_COMPUTED segment=(\d+) total=113",line))]
    require(computed==list(range(first+1,end+1)),"Not every actual context computed")
    ev.write_json(proof/"shard.json",dict(schema="pianino.context-shard.v1",group=group,
        source_sha256=ev.digest(selected),pcm_sha256=long.pcm_digest(selected,long.FRAMES),
        manifest_sha256=sha256(manifest).hexdigest(),host_sha256=ev.digest(host),
        model_lock=ev.LOCK,rows=rows,computed=computed,wall_seconds=time.monotonic()-begin,
        ordinary_uninterrupted=False,production_acceptance=False))
    print("PN_SHARD_COMPLETE",group,first,end,flush=True)


def join(host,work,proof,shards):
    work.mkdir(parents=True);proof.mkdir(parents=True)
    _,selected=long.make_sources(work)
    combined=work/"combined";combined.mkdir()
    receipts=[]
    common=None
    for group,(first,end) in enumerate(GROUPS):
        folder=shards/f"context-shard-{group}"
        report=ev.read_json(folder/"shard.json")
        require(report["group"]==group and report["model_lock"]==ev.LOCK
                and report["source_sha256"]==ev.digest(selected)
                and report["pcm_sha256"]==long.pcm_digest(selected,long.FRAMES)
                and report["production_acceptance"] is False,"Shard identity differs")
        manifest,rows=validate_blocks(folder/"contexts",first,end,selected,long.SEGMENTS)
        require(rows==report["rows"] and report["computed"]==list(range(first+1,end+1))
                and report["manifest_sha256"]==sha256(manifest).hexdigest(),"Shard result changed")
        if common is None:
            common=manifest
            (combined/MANIFEST).write_bytes(manifest)
        require(common==manifest,"Incompatible native partition manifests")
        for row in rows:
            name=f"segment-{row['index']:06}.pchk"
            with (combined/name).open("xb") as target:
                target.write((folder/"contexts"/name).read_bytes())
        receipts.extend(rows)
    require(len(receipts)==113 and sum(r["bytes"] for r in receipts)+len(common)<=long.MAX_TOTAL,
            "Incomplete or oversized context set")
    status,_=call(host,["--dettato-native-context-assemble",selected,combined,proof/"result.mid"],
                  proof/"assembly",time.monotonic()+300)
    notes=ev.inspect_native_smf((proof/"result.mid").read_bytes(),long.SECONDS)["notes"]
    require(status==dict(status="contexts-assembled",segments=113,notes=len(notes),inference_runs=0),
            "Wrong native assembly receipt")
    report=dict(schema="pianino.context-shards-1800s.v1",contexts=receipts,actual_contexts=113,
        source_sha256=ev.digest(selected),pcm_sha256=long.pcm_digest(selected,long.FRAMES),
        midi_sha256=ev.digest(proof/"result.mid"),metrics=ev.compare(long.truth(),notes),
        ordinary_uninterrupted=False,queue_resume_verified=False,release_accepted=False)
    ev.write_json(proof/"check.json",report)
    print("PN_CONTEXT_SHARDS_COMPLETE",json.dumps({k:v for k,v in report.items() if k!="contexts"}),flush=True)


def short(host,work,proof):
    work.mkdir(parents=True);proof.mkdir(parents=True)
    _,selected=long.make_sources(work)
    source=work/"short.wav"
    with wave.open(str(selected),"rb") as original,wave.open(str(source),"wb") as out:
        out.setparams((1,2,long.RATE,0,"NONE","not compressed"))
        out.writeframes(original.readframes(35*long.RATE))
    models=long.models_at(work,proof)
    until=time.monotonic()+7200
    status,_=call(host,["--dettato-native",models,source,proof/"ordinary.mid"],proof/"ordinary",until)
    require(status["status"]=="completed" and status["segments"]==3,"Ordinary control failed")
    combined=work/"combined";combined.mkdir()
    for first,end in ((2,3),(0,2)):
        path=work/f"partition-{first}"
        state,_=call(host,["--dettato-native-context-slice",models,source,path,first,end],
                     proof/f"slice-{first}",until)
        require(state==dict(status="contexts-computed",first=first,end=end,total=3),"Short shard receipt")
        manifest,rows=validate_blocks(path,first,end,source,3)
        if (combined/MANIFEST).exists():
            require((combined/MANIFEST).read_bytes()==manifest,"Short partition identity")
        else:
            (combined/MANIFEST).write_bytes(manifest)
        for row in rows:
            name=f"segment-{row['index']:06}.pchk"
            shutil.copyfile(path/name,combined/name)
    status,_=call(host,["--dettato-native-context-assemble",source,combined,proof/"assembled.mid"],
                  proof/"assemble",until)
    require(status["segments"]==3 and status["inference_runs"]==0
            and (proof/"ordinary.mid").read_bytes()==(proof/"assembled.mid").read_bytes(),
            "Partitioned inference changed actual full MIDI")
    # Refuse a missing or changed source context; never silently infer it.
    for case in ("missing","tampered"):
        clone=work/case
        shutil.copytree(combined,clone)
        path=clone/"segment-000001.pchk"
        if case=="missing": path.unlink()
        else:
            raw=bytearray(path.read_bytes());raw[-1]^=1;path.write_bytes(raw)
        out=proof/(case+".mid")
        result=subprocess.run([str(host),"--dettato-native-context-assemble",str(source),str(clone),str(out)],
                              capture_output=True,env=env(),timeout=120)
        require(result.returncode!=0 and not out.exists(),"Invalid checkpoint accepted")
    ev.write_json(proof/"short.json",dict(exact=True,segments=3,sha256=ev.digest(proof/"ordinary.mid"),
                  missing_refused=True,tampered_refused=True,production_acceptance=False))
    print("PN_CONTEXT_SHORT_EXACT",flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("mode",choices=("shard","join","short"))
    for name in ("host","work","proof"):
        p.add_argument(name,type=Path)
    p.add_argument("--group",type=int)
    p.add_argument("--shards",type=Path)
    a=p.parse_args()
    host=a.host.resolve(strict=True)
    if a.mode=="shard":
        require(a.group in range(len(GROUPS)),"Unknown group")
        shard(host,a.work,a.proof,a.group)
    elif a.mode=="short":
        short(host,a.work,a.proof)
    else:
        join(host,a.work,a.proof,a.shards)
