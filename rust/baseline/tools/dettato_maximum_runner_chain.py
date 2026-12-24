#!/usr/bin/env python3
"""Actual 1800 s queue, same tested Windows worker, durable CI handoffs.
No substituted checkpoint or model. Only a generated synthetic source is
transferred between runners. Not an uninterrupted 1800 s acceptance test.
"""
import argparse
import json
from pathlib import Path
import re
import shutil
import time
import tempfile
import unittest

import dettato_eval as ev
import dettato_long_queue as long
from dettato_queue_acceptance import command, values

PRODUCT = "ea8d9ee98750f8a201e19f39691a55d71e90c573"
PORTABLE = "cf810242255be4eceee615d7666abf6c43df52a14742e5780a780c553212d5e7"
ORACLE_MIDI = "1bac5393144c6f31b8574dae30e86ead726c11b3f07d1fa62fb5af03443121dd"
ORACLE_PCM = "215977127f57981dc9001241491bb4312b5e566e8c624b965b122915e9328de9"
ORACLE_SOURCE = "da9c0e251a057940d61593343a8da9b9373654188a226d17ba5d9a7a116d4352"
CUTS = (38, 76, 113)
SCHEMA = "pianino.dettato.maximum-durable-chain.v1"
require = ev.require

def inventory(root):
    require(root.is_dir() and not root.is_symlink(), "missing transfer directory")
    files, total, count = {}, 0, 0
    for path in sorted(root.rglob("*")):
        count += 1
        meta = path.lstat()
        require(count <= 1024 and not path.is_symlink()
                and not getattr(meta, "st_file_attributes", 0) & 0x400,
                "redirected or excessive transfer inventory")
        if path.is_dir():
            continue
        require(path.is_file(), "nonregular transfer entry")
        total += meta.st_size
        require(total <= 640 * 1024 * 1024, "transfer exceeds synthetic queue bound")
        files[path.relative_to(root).as_posix()] = dict(bytes=meta.st_size, sha256=ev.digest(path))
    return files

def checked_transfer(root, report):
    require(report["queue_inventory"] == inventory(root), "transferred queue bytes differ")
    require(re.fullmatch(r"[a-f0-9]{32}", report["job"]) is not None,
            "invalid job id")
    job = root / "jobs" / report["job"]
    require(ev.digest(job/"job.manifest") == report["job_manifest_sha256"]
            and ev.digest(job/"source.wav") == report["source_sha256"]
            and ev.digest(job/"input.wav") == report["input_sha256"]
            and long.pcm_digest(job/"input.wav", long.FRAMES) == ORACLE_PCM,
            "immutable source or selected PCM differs")
    manifest, rows = long.inventory(job/"dettato-checkpoints")
    require(rows == report["blocks"]
            and ev.digest(job/"dettato-checkpoints"/long.MANIFEST) == report["checkpoint_manifest_sha256"],
            "transferred checkpoint inventory differs")
    return job, manifest, rows

def stage(number, archive, transfer, work, proof_commit):
    from portable_stock import stage_portable
    require(number in (1,2,3) and re.fullmatch("[a-f0-9]{40}",proof_commit)
            and ev.digest(archive) == PORTABLE, "wrong tested worker package")
    work.mkdir(parents=True,exist_ok=False)
    bundle = work/"bundle"
    stage_portable(archive,bundle,PRODUCT)
    worker = bundle/"pianino-profile.exe"
    worker_sha = ev.digest(worker)
    if number == 1:
        transfer.mkdir(parents=True,exist_ok=False)
        (transfer/"chain").mkdir()
    else:
        require(transfer.is_dir() and (transfer/"chain").is_dir(),"missing prior transfer")
    evidence=transfer/"chain"/str(number)
    evidence.mkdir()
    root=transfer/"queue"
    previous=None
    def call(label,*args,code=0):
        return command(evidence,label,[worker,*args],code=code,timeout=300)[0]
    if number == 1:
        source,selected=long.make_sources(work)
        require(ev.digest(selected)==ORACLE_SOURCE and long.pcm_digest(selected,long.FRAMES)==ORACLE_PCM,
                "generated PCM differs from independent historical full-context oracle")
        call("init","--recognition-dettato-audio-init",root)
        start,end=long.OFFSET*1000000,(long.OFFSET+long.SECONDS)*1000000
        call("past-source","--recognition-range-plan",root,source,start,end+2000000,code=3)
        plan=values(call("plan","--recognition-range-plan",root,source,start,end))
        require(plan["engine"]=="dettato-native" and plan["source.sha256"]==ev.digest(source)
                and plan["samples"]==str(long.FRAMES) and plan["writes"]=="none"
                and plan["selection.first-frame"]==str(long.OFFSET*long.RATE)
                and plan["selection.end-frame"]==str((long.OFFSET+long.SECONDS)*long.RATE),
                "maximum range approval differs")
        job_id=plan["plan.sha256"][:32]
        call("add","--recognition-range-add",root,job_id,source,plan["plan.sha256"],start,end)
        job=root/"jobs"/job_id
        require(ev.digest(job/"source.wav")==ev.digest(source)
                and ev.digest(job/"input.wav")==plan["input.sha256"]
                and long.pcm_digest(job/"input.wav",long.FRAMES)==ORACLE_PCM,"selected PCM changed")
        previous_rows=[]
        source_sha=ev.digest(source)
        input_sha=plan["input.sha256"]
        job_sha=ev.digest(job/"job.manifest")
    else:
        previous=ev.read_json(transfer/"chain"/str(number-1)/"stage.json")
        require(previous["schema"]==SCHEMA and previous["product_commit"]==PRODUCT
                and previous["proof_commit"]==proof_commit and previous["worker_sha256"]==worker_sha
                and previous["stage"]==number-1 and previous["next_attempt"]==number
                and previous["computed_total"]==CUTS[number-2],"wrong prior stage")
        job,_,previous_rows=checked_transfer(root,previous)
        job_id=previous["job"]
        source_sha,input_sha,job_sha=(previous[k] for k in ("source_sha256","input_sha256","job_manifest_sha256"))
        before=inventory(root)
        inspected=values(call("inspect-prior","--recognition-dettato-checkpoints",root,job_id,number))
        require(inspected["status"]=="checkpoint-verified"
                and inspected["segments.completed"]==str(len(previous_rows))
                and inspected["segments.total"]==str(long.SEGMENTS) and inspected["writes"]=="none"
                and inventory(root)==before,"native checkpoint verification changed prior state")
    cache=job/"dettato-checkpoints"
    attempt=job/"attempts"/f"{number:08}"
    history={f"{i:08}":inventory(job/"attempts"/f"{i:08}") for i in range(1,number)}
    if previous:
        require(history==previous["history"],"previous attempt bytes changed")
    models=long.models_at(work,evidence)
    cutoff=CUTS[number-1]
    def interrupt(log):
        if (f"stage=segment;done={cutoff};total=113;source=computed" in log.splitlines()
                and f"stage=Transcriber;segment={cutoff+1};total=113" in log.splitlines()):
            require((cache/f"segment-{cutoff-1:06}.pchk").is_file(),"missing committed boundary")
            call("live-recovery-refused","--recognition-recover",root,job_id,number,code=3)
            return True
        return False
    verb="--recognition-dettato-run-checkpoint" if number==1 else "--recognition-dettato-resume"
    stat=long.owned(evidence,"worker",[worker,verb,root,job_id,number,models],
                   time.monotonic()+11700,interrupt if number<3 else None)
    log=(evidence/"worker.stdout.txt").read_text(encoding="utf-8")
    require(long.segments(log)==["restored"]*len(previous_rows)+["computed"]*(cutoff-len(previous_rows)),
            "actual computed/restored context sequence differs")
    manifest,rows=long.inventory(cache)
    require(len(rows)==cutoff and rows[:len(previous_rows)]==previous_rows
            and (previous is None or ev.digest(cache/long.MANIFEST)==previous["checkpoint_manifest_sha256"]),
            "committed context prefix changed")
    report=dict(schema=SCHEMA,product_commit=PRODUCT,proof_commit=proof_commit,
                stage=number,worker_sha256=worker_sha,portable_sha256=PORTABLE,job=job_id,
                source_sha256=source_sha,input_sha256=input_sha,job_manifest_sha256=job_sha,
                pcm_sha256=ORACLE_PCM,model_lock_sha256=ev.LOCK,blocks=rows,
                checkpoint_manifest_sha256=ev.digest(cache/long.MANIFEST),computed_total=cutoff,
                restored=len(previous_rows),computed=cutoff-len(previous_rows),measurement=stat,
                previous_report_sha256=None if previous is None else ev.digest(transfer/"chain"/str(number-1)/"stage.json"),
                ordinary_uninterrupted=False,full_T18_accepted=False,release_accepted=False)
    if number<3:
        require(not (attempt/"transcription.mid").exists() and not (attempt/"outcome.manifest").exists(),
                "interrupted attempt published final result")
        result=values(call("recover","--recognition-recover",root,job_id,number))
        require(result["status"]=="interrupted" and result["activation"]=="none","recovery failed")
        history[attempt.name]=inventory(attempt)
        result=values(call("retry","--recognition-retry",root,job_id,number))
        require(result["status"]=="queued" and result["attempt"]==str(number+1),"retry generation differs")
        inspected=values(call("inspect-next","--recognition-dettato-checkpoints",root,job_id,number+1))
        require(inspected["segments.completed"]==str(cutoff) and inspected["writes"]=="none"
                and long.inventory(cache)==(manifest,rows),"durable prefix after recovery differs")
        report["next_attempt"]=number+1
    else:
        require(values(log)["status"]=="ready","maximum task did not publish Ready")
        result=values(call("result","--recognition-check-result",root,job_id,number))
        midi=attempt/"transcription.mid"
        require(result["status"]=="verified" and result["samples"]==str(long.FRAMES)
                and result["result.sha256"]==ev.digest(midi)
                and result["outcome.sha256"]==ev.digest(attempt/"outcome.manifest"),
                "wrong final outcome")
        inspected=values(call("inspect-complete","--recognition-dettato-checkpoints",root,job_id,number))
        require(inspected["segments.completed"]=="113" and inspected["writes"]=="none","wrong final cache")
        export=work/"export"
        exported=values(call("export","--recognition-export-result",root,job_id,number,
                             result["result.sha256"],export,result["outcome.sha256"]))
        require(exported["input-audio"]=="excluded" and not list(export.rglob("*.wav")),"source leaked into export")
        offline=transfer/"offline"
        root.rename(offline)
        try:
            call("check-detached","--recognition-check-export",export,exported["receipt.sha256"])
            require((export/"transcription.mid").read_bytes()==(offline/"jobs"/job_id/"attempts"/attempt.name/"transcription.mid").read_bytes(),"detached MIDI differs")
        finally:
            offline.rename(root)
        data=midi.read_bytes()
        clock=ev.inspect_native_smf(data,long.SECONDS)
        require(len(clock["notes"])==int(result["notes"]) and data==(export/"transcription.mid").read_bytes(),
                "exact MIDI note/export binding")
        (evidence/"result.mid").write_bytes(data)
        (evidence/"exported.mid").write_bytes((export/"transcription.mid").read_bytes())
        shutil.copytree(cache,evidence/"checkpoints")
        shutil.copyfile(job/"job.manifest",evidence/"job.manifest")
        shutil.copyfile(attempt/"outcome.manifest",evidence/"outcome.manifest")
        report.update(notes=len(clock["notes"]),midi_sha256=ev.digest(midi),
                      outcome_sha256=result["outcome.sha256"],synthetic_metrics=ev.compare(long.truth(),clock["notes"]),
                      detached_export_verified=True,next_attempt=None)
    require(all(inventory(job/"attempts"/old)==old_files for old,old_files in history.items())
            and long.inventory(cache)==(manifest,rows)
            and ev.digest(job/"source.wav")==source_sha and ev.digest(job/"input.wav")==input_sha
            and ev.digest(job/"job.manifest")==job_sha,"historical attempt or original source changed")
    ev.verify_models(models)
    report["history"]=history
    report["queue_inventory"]=inventory(root)
    ev.write_json(evidence/"stage.json",report)
    print(json.dumps({k:v for k,v in report.items() if k not in ("queue_inventory","blocks","history")},sort_keys=True),flush=True)

def readback(folder,oracle,proof_commit):
    expected=ev.read_json(oracle/"check.json")
    require(expected["schema"]=="pianino.context-shards-1800s.v1"
            and expected["actual_contexts"]==113 and expected["pcm_sha256"]==ORACLE_PCM
            and expected["source_sha256"]==ORACLE_SOURCE and expected["midi_sha256"]==ORACLE_MIDI
            and ev.digest(oracle/"result.mid")==ORACLE_MIDI,"independent historical oracle changed")
    previous=None
    for number,cutoff in enumerate(CUTS,1):
        evidence=folder/str(number)
        row=ev.read_json(evidence/"stage.json")
        restored=0 if previous is None else previous["computed_total"]
        require(row["schema"]==SCHEMA and row["proof_commit"]==proof_commit and row["product_commit"]==PRODUCT
                and row["portable_sha256"]==PORTABLE and row["stage"]==number
                and row["pcm_sha256"]==ORACLE_PCM and row["model_lock_sha256"]==ev.LOCK
                and row["computed_total"]==cutoff and row["restored"]==restored
                and row["computed"]==cutoff-restored and len(row["blocks"])==cutoff
                and row["full_T18_accepted"] is False and row["ordinary_uninterrupted"] is False,
                "stage identity differs")
        require(row["measurement"]==ev.read_json(evidence/"worker.measurement.json")
                and row["measurement"]["wall_ns"]>0 and row["measurement"]["peak_bytes"]>0
                and row["measurement"]["forced_exit"] is (number<3)
                and (row["measurement"]["exit_code"]!=0)==(number<3)
                and long.segments((evidence/"worker.stdout.txt").read_text(encoding="utf-8"))==
                     ["restored"]*restored+["computed"]*(cutoff-restored),"actual native process evidence differs")
        if previous:
            for key in ("worker_sha256","source_sha256","input_sha256","job_manifest_sha256","checkpoint_manifest_sha256","job"):
                require(row[key]==previous[key],"chain identity differs: "+key)
            require(row["previous_report_sha256"]==ev.digest(folder/str(number-1)/"stage.json")
                    and row["blocks"][:restored]==previous["blocks"]
                    and all(row["history"].get(k)==v for k,v in previous["history"].items()),"prior durable prefix/history differs")
        if number<3:
            require(values((evidence/"recover.stdout.txt").read_text(encoding="utf-8"))["status"]=="interrupted"
                    and row["next_attempt"]==number+1,"wrong recovery transition")
        previous=row
    final=folder/"3"
    manifest,rows=long.inventory(final/"checkpoints")
    require(rows==row["blocks"] and ev.digest(final/"checkpoints"/long.MANIFEST)==row["checkpoint_manifest_sha256"]
            and ev.digest(final/"job.manifest")==row["job_manifest_sha256"]
            and ev.digest(final/"outcome.manifest")==row["outcome_sha256"],"final durable checkpoint proof differs")
    data=(final/"result.mid").read_bytes()
    clock=ev.inspect_native_smf(data,long.SECONDS)
    require(ev.digest(final/"result.mid")==row["midi_sha256"] and len(clock["notes"])==row["notes"]
            and ev.compare(long.truth(),clock["notes"])==row["synthetic_metrics"]
            and (final/"exported.mid").read_bytes()==data,"final MIDI readback differs")
    exact=data==(oracle/"result.mid").read_bytes()
    result=dict(schema=SCHEMA,proof_commit=proof_commit,product_commit=PRODUCT,source_seconds=1800,
                contexts=113,actual_attempts=3,interruptions=[38,76],historical_partition_midi_exact=exact,
                midi_sha256=row["midi_sha256"],notes=row["notes"],metrics=row["synthetic_metrics"],
                detached_export_exact=True,ordinary_uninterrupted=False,full_T18_accepted=False,
                release_accepted=False)
    print(json.dumps(result,sort_keys=True),flush=True)
    require(exact,"maximum durable MIDI differs from independent historical partition oracle")

class Controls(unittest.TestCase):
    def test_transfer_inventory_detects_changed_file_and_link(self):
        with tempfile.TemporaryDirectory() as temp:
            root=Path(temp)
            (root/"attempt").mkdir()
            file=root/"attempt"/"receipt"
            file.write_bytes(b"first")
            old=inventory(root)
            file.write_bytes(b"other")
            self.assertNotEqual(old,inventory(root))
            if __import__("os").name!="nt":
                (root/"alias").symlink_to(file)
                with self.assertRaises(ValueError):
                    inventory(root)
    def test_exact_maximum_geometry(self):
        self.assertEqual((long.RATE,long.SECONDS,long.SEGMENTS,long.FRAMES),(44100,1800,113,79380000))
        self.assertEqual(CUTS,(38,76,113))
        self.assertEqual(len(long.truth()),337)

def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="mode",required=True)
    sub.add_parser("self-test")
    q=sub.add_parser("stage")
    q.add_argument("number",type=int)
    for n in ("archive","transfer","work"):
        q.add_argument(n,type=Path)
    q.add_argument("commit")
    q=sub.add_parser("readback")
    q.add_argument("chain",type=Path)
    q.add_argument("oracle",type=Path)
    q.add_argument("commit")
    a=p.parse_args()
    if a.mode=="self-test":
        if not unittest.TextTestRunner(verbosity=2).run(unittest.defaultTestLoader.loadTestsFromTestCase(Controls)).wasSuccessful():
            raise SystemExit(1)
    elif a.mode=="stage":
        stage(a.number,a.archive.resolve(strict=True),a.transfer.resolve(),a.work.resolve(),a.commit)
    else:
        readback(a.chain,a.oracle,a.commit)

if __name__=="__main__":
    main()
