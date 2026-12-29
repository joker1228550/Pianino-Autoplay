"""Specialized AVX2/-FMA worker diagnostic; exact C33 source, not stock portable worker.
One actual 1800-second generated source, no restored contexts or production admission.
"""
import argparse,json,shutil,time,os
from pathlib import Path
import dettato_eval as ev
import dettato_long_queue as long
from dettato_queue_acceptance import command,values
PRODUCT="327b49a85aa8e09d37920a4cdc181760920308ca"
PORTABLE="063f689732fa78f201ab0bd3f230bd7d3b22b6669dc6eb7d225f8c3d71023d67"
WORKER="d5ff0f5c597aaa604721667fba8a17330994a73c89b55184aaaca26cddbcdbf7"
ORACLE_PCM="215977127f57981dc9001241491bb4312b5e566e8c624b965b122915e9328de9"
ORACLE_SOURCE="da9c0e251a057940d61593343a8da9b9373654188a226d17ba5d9a7a116d4352"
ORACLE_MIDI="1bac5393144c6f31b8574dae30e86ead726c11b3f07d1fa62fb5af03443121dd"
require=ev.require
SCHEMA="pianino.c33.dettato.specialized-1800-diagnostic.v1"

def run(archive,avx,work,evidence):
    from portable_stock import stage_portable
    require(ev.digest(archive)==PORTABLE,"wrong tested package")
    work.mkdir(parents=True); evidence.mkdir(parents=True)
    stage_portable(archive,work/"bundle",PRODUCT)
    stock=work/"bundle/pianino-profile.exe"
    require(ev.digest(stock)==WORKER,"wrong retained worker")
    require(avx.is_file() and ev.digest(avx)!=WORKER,"missing distinct specialist")
    worker=avx
    specialist_sha=ev.digest(worker)
    ev.write_json(evidence/"specialist.json",dict(worker_sha256=specialist_sha,stock_worker_sha256=WORKER,rustflags="-C target-feature=+avx2,-fma",diagnostic_only=True))
    source,selected=long.make_sources(work)
    require(ev.digest(selected)==ORACLE_SOURCE and long.pcm_digest(selected,long.FRAMES)==ORACLE_PCM,"generated synthetic fixture differs")
    source_sha=ev.digest(source)
    models=long.models_at(work,evidence)
    root=work/"queue"
    def call(label,*args,code=0): return command(evidence,label,[worker,*args],code=code,timeout=300)[0]
    call("init","--recognition-dettato-audio-init",root)
    start,end=long.OFFSET*1000000,(long.OFFSET+long.SECONDS)*1000000
    call("past-source","--recognition-range-plan",root,source,start,end+2000000,code=3)
    plan=values(call("plan","--recognition-range-plan",root,source,start,end))
    require(plan["engine"]=="dettato-native" and plan["source.sha256"]==source_sha and plan["samples"]==str(long.FRAMES)
            and plan["writes"]=="none" and plan["selection.first-frame"]==str(long.OFFSET*long.RATE)
            and plan["selection.end-frame"]==str((long.OFFSET+long.SECONDS)*long.RATE),"range plan changed")
    job=plan["plan.sha256"][:32]
    call("add","--recognition-range-add",root,job,source,plan["plan.sha256"],start,end)
    folder=root/"jobs"/job; cache=folder/"dettato-checkpoints"; attempt=folder/"attempts/00000001"
    require(ev.digest(folder/"source.wav")==source_sha and ev.digest(folder/"input.wav")==plan["input.sha256"] and long.pcm_digest(folder/"input.wav",long.FRAMES)==ORACLE_PCM,"wrong approved PCM")
    try:
        # One actual queue execution, no resume, no forced interruption. Leave
        # at least 10 minutes within hosted six-hour job for report/artifacts.
        stat=long.owned(evidence,"worker",[worker,"--recognition-dettato-run-checkpoint",root,job,1,models],time.monotonic()+long.LIMIT)
        log=(evidence/"worker.stdout.txt").read_text(encoding="utf-8")
        require(long.segments(log)==["computed"]*long.SEGMENTS,"wrong uninterrupted context inventory")
        terminal=values(log)
        require(terminal.get("status")=="ready","worker did not complete")
        manifest,rows=long.inventory(cache)
        require(len(rows)==113,"incomplete checkpoint inventory")
        inspected=values(call("inspect-complete","--recognition-dettato-checkpoints",root,job,1))
        require(inspected["writes"]=="none" and inspected["segments.completed"]=="113" and long.inventory(cache)==(manifest,rows),"checkpoint inspection changed data")
        result=values(call("result","--recognition-check-result",root,job,1))
        require(result["status"]=="verified" and result["samples"]==str(long.FRAMES)
                and ev.digest(attempt/"transcription.mid")==result["result.sha256"],"wrong result")
        shutil.copyfile(attempt/"transcription.mid",evidence/"result.mid")
        export=work/"export"
        receipt=values(call("export","--recognition-export-result",root,job,1,result["result.sha256"],export,result["outcome.sha256"]))
        require(receipt["input-audio"]=="excluded" and not list(export.rglob("*.wav")),"export included source")
        detached=work/"queue-offline";root.rename(detached)
        try:
            call("check-export","--recognition-check-export",export,receipt["receipt.sha256"])
            shutil.copyfile(export/"transcription.mid",evidence/"exported.mid")
        finally:
            detached.rename(root)
        require((evidence/"result.mid").read_bytes()==(evidence/"exported.mid").read_bytes() and
                long.inventory(cache)==(manifest,rows) and long.pcm_digest(folder/"input.wav",long.FRAMES)==ORACLE_PCM and
                ev.digest(folder/"source.wav")==source_sha and ev.digest(source)==source_sha,"export altered synthetic input or result")
        ev.verify_models(models)
        shutil.copytree(cache,evidence/"checkpoints")
        shutil.copyfile(folder/"job.manifest",evidence/"job.manifest")
        shutil.copyfile(attempt/"outcome.manifest",evidence/"outcome.manifest")
        midi=(evidence/"result.mid").read_bytes()
        notes=ev.inspect_native_smf(midi,long.SECONDS)["notes"]
        require(len(notes)==int(result["notes"]) and ev.digest(worker)==specialist_sha,"verified note count/worker differs")
        report=dict(schema=SCHEMA,product_commit=PRODUCT,portable_sha256=PORTABLE,worker_sha256=specialist_sha,stock_worker_sha256=WORKER,specialized_diagnostic=True,
                    source_sha256=source_sha,pcm_sha256=ORACLE_PCM,selected_source_sha256=ORACLE_SOURCE,
                    input_sha256=plan["input.sha256"],model_lock_sha256=ev.LOCK,job=job,attempt=1,
                    seconds=1800,rate=44100,frames=long.FRAMES,computed=113,restored=0,
                    measurement=stat,ordinary_uninterrupted=True,notes=len(notes),midi_sha256=ev.digest(evidence/"result.mid"),
                    blocks=rows,checkpoint_manifest_sha256=ev.digest(cache/long.MANIFEST),job_manifest_sha256=ev.digest(folder/"job.manifest"),
                    outcome_sha256=result["outcome.sha256"],synthetic_metrics=ev.compare(long.truth(),notes),
                    input_audio_excluded=True,full_T18_accepted=False,musical_quality_admission=False,release_accepted=False)
        ev.write_json(evidence/"check.json",report)
        print(json.dumps({k:v for k,v in report.items() if k!="blocks"},sort_keys=True),flush=True)
    finally:
        # Bounded progress receipt on refusal; never claim successful inference.
        if not (evidence/"check.json").exists() and cache.is_dir():
            try:
                _,rows=long.inventory(cache)
                ev.write_json(evidence/"partial-prefix.json",dict(completed=len(rows),blocks=rows,ordinary_uninterrupted=False,full_T18_accepted=False))
            except Exception as e:
                ev.write_json(evidence/"partial-prefix-error.json",dict(error=type(e).__name__))

def readback(evidence,oracle,prefix):
    d=ev.read_json(evidence/"check.json")
    spec=ev.read_json(evidence/"specialist.json")
    require(spec==dict(worker_sha256=d["worker_sha256"],stock_worker_sha256=WORKER,rustflags="-C target-feature=+avx2,-fma",diagnostic_only=True) and len(d["worker_sha256"])==64 and d["worker_sha256"]!=WORKER,"specialized worker identity")
    require(d["schema"]==SCHEMA and d["product_commit"]==PRODUCT and d["portable_sha256"]==PORTABLE and d["specialized_diagnostic"] is True and d["stock_worker_sha256"]==WORKER and
            d["model_lock_sha256"]==ev.LOCK and d["pcm_sha256"]==ORACLE_PCM and d["selected_source_sha256"]==ORACLE_SOURCE and
            (d["seconds"],d["rate"],d["frames"],d["computed"],d["restored"],d["attempt"])==(1800,44100,79380000,113,0,1)
            and d["ordinary_uninterrupted"] is True and all(d[k] is False for k in ("full_T18_accepted","musical_quality_admission","release_accepted")),"uninterrupted result identity")
    expected=[dict(model=n,revision=r,file=f,bytes=s,sha256=h) for n,r,f,s,h in ev.pinned_files()]
    require(ev.read_json(evidence/"weights.json")==expected,"wrong weights")
    stat=ev.read_json(evidence/"worker.measurement.json")
    require(stat==d["measurement"] and stat["exit_code"]==0 and stat["forced_exit"] is False and stat["peak_bytes"]>0 and stat["wall_ns"]>0 and stat["cpu_ns"]>=0,"native process receipt")
    log=(evidence/"worker.stdout.txt").read_text(encoding="utf-8")
    require(long.segments(log)==["computed"]*113 and values(log).get("status")=="ready","native context evidence")
    manifest,rows=long.inventory(evidence/"checkpoints")
    meta=values(manifest.decode("ascii"))
    require(len(rows)==113 and rows==d["blocks"] and ev.digest(evidence/"checkpoints"/long.MANIFEST)==d["checkpoint_manifest_sha256"] and
            meta["job.sha256"]==ev.digest(evidence/"job.manifest")==d["job_manifest_sha256"] and meta["source.sha256"]==d["input_sha256"]
            and meta["models.lock.sha256"]==ev.LOCK and meta["rate"]==str(long.RATE) and meta["samples"]==str(long.FRAMES)
            and meta["segments"]=="113" and ev.digest(evidence/"outcome.manifest")==d["outcome_sha256"],"durable receipt differs")
    midi=(evidence/"result.mid").read_bytes()
    actual=ev.inspect_native_smf(midi,long.SECONDS)["notes"]
    require(ev.digest(evidence/"result.mid")==d["midi_sha256"] and (evidence/"exported.mid").read_bytes()==midi and d["input_audio_excluded"] is True and
            len(actual)==d["notes"] and ev.compare(long.truth(),actual)==d["synthetic_metrics"],"actual result/exports differ")
    prior=ev.read_json(oracle/"check.json")
    require(prior["schema"]=="pianino.context-shards-1800s.v1" and prior["actual_contexts"]==113 and prior["pcm_sha256"]==ORACLE_PCM and
            prior["source_sha256"]==ORACLE_SOURCE and prior["midi_sha256"]==ORACLE_MIDI and ev.digest(oracle/"result.mid")==ORACLE_MIDI,"historical actual synthetic oracle changed")
    same=midi==(oracle/"result.mid").read_bytes()
    old=ev.read_json(prefix/"partial-prefix.json")
    require(old["completed"]==98 and len(old["blocks"])==98 and old["ordinary_uninterrupted"] is False and old["full_T18_accepted"] is False,"wrong failed stock baseline")
    def sig(b): return (b["index"],b["pcm_sha256"],b["payload_sha256"],b["bytes"])
    mismatches=[i for i,b in enumerate(old["blocks"]) if sig(b)!=sig(rows[i])]
    report=dict(product_commit=PRODUCT,portable_sha256=PORTABLE,worker_sha256=d["worker_sha256"],stock_worker_sha256=WORKER,specialized_diagnostic=True,stock_prefix_contexts=98,stock_prefix_mismatches=mismatches,stock_prefix_payload_exact=not mismatches,actual_uninterrupted_seconds=1800,
                contexts=113,one_attempt=True,notes=len(actual),wall_seconds=stat["wall_ns"]/1e9,synthetic_historical_midi_exact=same,
                current_synthetic_metrics=d["synthetic_metrics"],historical_synthetic_metrics=ev.compare(long.truth(),ev.inspect_native_smf((oracle/"result.mid").read_bytes(),long.SECONDS)["notes"]),
                full_T18_accepted=False,real_musical_quality_accepted=False,release_accepted=False)
    ev.write_json(evidence/"independent-readback.json",report)
    print(json.dumps(report,sort_keys=True),flush=True)

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__); subs=p.add_subparsers(dest="mode",required=True)
    r=subs.add_parser("run")
    for name in ("archive","avx","work","evidence"):r.add_argument(name,type=lambda s:Path(s).resolve())
    q=subs.add_parser("readback");q.add_argument("evidence",type=Path);q.add_argument("oracle",type=Path);q.add_argument("prefix",type=Path)
    subs.add_parser("self-test")
    args=p.parse_args()
    if args.mode=="run":run(args.archive,args.avx,args.work,args.evidence)
    elif args.mode=="readback":readback(args.evidence,args.oracle,args.prefix)
    else:long.self_test()
