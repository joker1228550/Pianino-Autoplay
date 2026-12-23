#!/usr/bin/env python3
"""T18 maximum-duration native Basic Pitch queue and recovery proof.

Generated signal only. No model weights, source audio, or activation payloads
are included in evidence. The second reader verifies receipts, progress and
actual MIDI without executing the native binary. Musical quality is separate.
"""
import argparse
from hashlib import sha256
import io
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import time
import wave

import dettato_eval as ev
import recognition_input_efficiency as counters
from recognition_options_receipt import BASIC_DEFAULT
from recognition_quality import parse_midi

RATE = 22050
SECONDS = 1800
START = 5
SAMPLES = RATE * SECONDS
HOP, KEPT = 36164, 142
FRAMES = SAMPLES // HOP * KEPT + min((SAMPLES % HOP + 255) // 256, KEPT)
WINDOWS = (FRAMES + KEPT - 1) // KEPT
PIN = "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec"
REV = "9991303bba609a3b93089d13ec80d1d495083596"
URL = ("https://raw.githubusercontent.com/spotify/basic-pitch/" + REV +
       "/basic_pitch/saved_models/icassp_2022/nmp.onnx")
MANIFEST = "basic-pitch-checkpoints.manifest"
MAX_CACHE = 192 * 1024 * 1024
require = ev.require


def fields(raw, header=None):
    lines = raw.decode("ascii").splitlines()
    if header:
        require(lines and lines.pop(0) == header, "Wrong receipt header")
    result = {}
    for line in lines:
        key, sep, value = line.partition("=")
        require(sep and key and key not in result, "Invalid receipt field")
        result[key] = value
    return result


def call(evidence, label, exe, *args, code=0):
    result = subprocess.run([str(exe), *map(str, args)], capture_output=True, timeout=240)
    (evidence / (label + ".stdout")).write_bytes(result.stdout)
    (evidence / (label + ".stderr")).write_bytes(result.stderr)
    require(result.returncode == code, f"{label}: exit {result.returncode}, expected {code}")
    return result.stdout


def progress(raw):
    rows = []
    for line in raw.decode("utf-8", errors="strict").splitlines():
        if not line.startswith("stage=checkpoint"):
            continue
        m = re.fullmatch(r"stage=checkpoint;done=([0-9]+);total=([0-9]+);source=(computed|restored)", line)
        require(m is not None, "Malformed checkpoint progress")
        index, total, source = m.groups()
        require(int(index) == len(rows) + 1 and int(total) == WINDOWS
                and len(rows) < WINDOWS, "Wrong checkpoint order or geometry")
        rows.append(source)
    return rows


def process(evidence, label, exe, *args, cancel=None):
    """Actual process counters; bounded lifetime of the child owned here."""
    out, err = evidence / (label + ".stdout"), evidence / (label + ".stderr")
    begin = time.perf_counter_ns()
    deadline = time.monotonic() + 1950
    peak, cpu, requested = 0, None, False
    with out.open("xb") as stdout, err.open("xb") as stderr:
        p = subprocess.Popen([str(exe), *map(str, args)], stdout=stdout, stderr=stderr)
        try:
            while True:
                if os.name == "nt":
                    peak = max(peak, counters.memory(int(p._handle)))
                    if p.poll() is not None:
                        cpu = counters.cpu_time(int(p._handle))
                        break
                else:
                    pid, status, usage = os.wait4(p.pid, os.WNOHANG)
                    if pid:
                        p.returncode = os.waitstatus_to_exitcode(status)
                        peak = usage.ru_maxrss * 1024
                        cpu = round((usage.ru_utime + usage.ru_stime) * 1e9)
                        break
                if cancel and not requested:
                    # The Rust worker flushes each completed durable window.
                    # Read only the complete prefix if a line is being appended.
                    raw = out.read_bytes()
                    end = raw.rfind(b"\n")
                    if end >= 0 and len(progress(raw[:end+1])) >= 8:
                        cancel()
                        requested = True
                if time.monotonic() > deadline:
                    raise TimeoutError(label)
                time.sleep(.05)
        finally:
            if p.returncode is None:
                p.kill()
                p.wait(timeout=10)
    require(p.returncode == 0 and peak > 0 and cpu is not None and cpu >= 0,
            f"{label}: native failure or missing OS counters, exit {p.returncode}")
    require(cancel is None or requested, "Cancellation did not run while model was active")
    return dict(wall_ns=time.perf_counter_ns()-begin, cpu_ns=cpu,
                peak_bytes=peak, cancel_requested=requested)


def pcm_digest(path, expected):
    with wave.open(str(path), "rb") as w:
        require((w.getframerate(), w.getnchannels(), w.getsampwidth(),
                 w.getnframes(), w.getcomptype()) == (RATE,1,2,expected,"NONE"),
                "Unexpected PCM geometry")
        h = sha256()
        for block in iter(lambda: w.readframes(65536), b""):
            h.update(block)
        return h.hexdigest()


def sources(work):
    phrase = work / "phrase.wav"
    ev.fixture(phrase, RATE, 18, [ev.note(.25,.75,60),ev.note(7.5,8.1,64),
                                  ev.note(15.25,16.12,67),ev.note(16.35,16.85,72)])
    with wave.open(str(phrase), "rb") as w:
        raw = w.readframes(18 * RATE)
    source, selected = work / "source.wav", work / "selected.wav"
    for path, prefix in [(source, True), (selected, False)]:
        with path.open("xb") as stream, wave.open(stream,"wb") as w:
            w.setparams((1,2,RATE,0,"NONE","not compressed"))
            if prefix:
                w.writeframesraw(struct.pack("<h",137) * (START * RATE))
            for _ in range(100):
                w.writeframesraw(raw)
            if prefix:
                w.writeframesraw(struct.pack("<h",-137) * RATE)
    return source, selected


def block_record(raw, manifest, index):
    frames = min(KEPT, FRAMES-index*KEPT)
    require(0 <= index < WINDOWS and len(raw) == 84 + frames*704
            and raw[:8] == b"PNBPCHK1" and raw[8:40] == sha256(manifest).digest(),
            "Bad checkpoint identity or length")
    require(struct.unpack_from("<III",raw,40) == (index,frames,frames*704)
            and raw[52:84] == sha256(raw[84:]).digest(), "Bad checkpoint header or payload digest")
    require(all(0 <= v[0] <= 1 for v in struct.iter_unpack("<f",raw[84:])),
            "Nonfinite or out-of-range activation")
    return dict(index=index,frames=frames,bytes=len(raw),sha256=sha256(raw).hexdigest(),
                payload_sha256=raw[52:84].hex())


def cache_inventory(cache, manifest):
    entries = sorted(cache.glob("window-*.pchk"))
    require(len(entries) == len(list(cache.iterdir()))-1, "Unexpected pending or auxiliary cache file")
    rows = []
    for i, path in enumerate(entries):
        require(path.name == f"window-{i:06}.pchk" and path.is_file() and not path.is_symlink(),
                "Cache does not contain a contiguous immutable prefix")
        rows.append(block_record(path.read_bytes(), manifest, i))
    require(len(manifest) + sum(r["bytes"] for r in rows) <= MAX_CACHE,"Cache bound")
    return rows


def check_inventory(rows, manifest, prefix):
    require(prefix <= len(rows) <= WINDOWS, "Wrong cache count")
    for i,row in enumerate(rows):
        frames = min(KEPT,FRAMES-i*KEPT)
        require(row["index"]==i and row["frames"]==frames and row["bytes"]==84+frames*704
                and all(re.fullmatch("[0-9a-f]{64}", row[k]) for k in ("sha256","payload_sha256")),
                "Invalid checkpoint inventory")
    size=len(manifest)+sum(row["bytes"] for row in rows)
    require(size<=MAX_CACHE,"Cache limit exceeded")
    return size


def readback(evidence, commit):
    import mido
    report=ev.read_json(evidence/"check.json")
    require(report["schema"]=="pianino.basic-pitch.1800s.v1" and report["commit"]==commit
            and report["model_sha256"]==PIN and report["selected_samples"]==SAMPLES
            and report["source_frames"]==RATE*(START+SECONDS+1)
            and report["start_us"]==START*1000000 and report["end_us"]==(START+SECONDS)*1000000
            and report["actual_inference"] is True and report["musical_quality_admission"] is False,
            "Wrong long-run identity")
    for key in ("worker_sha256","host_sha256","source_sha256","input_sha256","pcm_sha256"):
        require(re.fullmatch("[0-9a-f]{64}", report[key]), "Missing digest: "+key)
    for label in ("cancelled","resumed","fresh"):
        row=report["processes"][label]
        require(row["wall_ns"]>0 and row["peak_bytes"]>0 and row["cpu_ns"]>=0,
                "Missing process measurements")
    require(report["processes"]["cancelled"]["cancel_requested"] is True, "No actual cancellation")
    plan=fields((evidence/"plan.stdout").read_bytes(),"PIANINO-RECOGNITION-ADD-PLAN-4")
    require(plan["source.sha256"]==report["source_sha256"] and plan["input.sha256"]==report["input_sha256"]
            and plan["selection.first-frame"]==str(START*RATE)
            and plan["selection.end-frame"]==str((START+SECONDS)*RATE)
            and plan["writes"]=="none", "Range approval mismatch")
    require(fields((evidence/"cancel.stdout").read_bytes())["status"]=="cancel-requested",
            "No live cancellation request")
    raw_cancel=(evidence/"cancelled.stdout").read_bytes()
    raw_resume=(evidence/"resumed.stdout").read_bytes()
    require(b"status=cancelled" in raw_cancel and b"status=ready" in raw_resume,
            "Wrong native terminal state")
    initial, resumed=progress(raw_cancel),progress(raw_resume)
    prefix=report["prefix"]
    require(8<=len(initial)<=prefix<=len(initial)+1 and prefix<WINDOWS
            and initial==["computed"]*len(initial)
            and resumed==["restored"]*prefix+["computed"]*(WINDOWS-prefix),
            "Incorrect checkpoint recovery sequence")
    manifest=(evidence/MANIFEST).read_bytes()
    metadata=fields(manifest,"PIANINO-BASIC-PITCH-CHECKPOINTS-1")
    require(metadata["source.sha256"]==report["input_sha256"] and metadata["model.sha256"]==PIN
            and metadata["job.sha256"]==ev.digest(evidence/"job.manifest")
            and metadata["samples"]==str(SAMPLES) and metadata["frames"]==str(FRAMES)
            and metadata["windows"]==str(WINDOWS) and metadata["hop"]==str(HOP)
            and metadata["kept"]==str(KEPT) and metadata["profile"]=="release", "Cache manifest identity")
    before=ev.read_json(evidence/"cache-before.json")
    after=ev.read_json(evidence/"cache-after.json")
    require(len(before)==prefix and len(after)==WINDOWS and before==after[:prefix],
            "Committed cache prefix was modified")
    for label,rows in [("inspect-prefix",before),("inspect-complete",after)]:
        size=check_inventory(rows,manifest,prefix)
        f=fields((evidence/(label+".stdout")).read_bytes())
        require(f["status"]=="checkpoint-verified" and f["writes"]=="none"
                and f["windows.completed"]==str(len(rows)) and f["windows.total"]==str(WINDOWS)
                and f["cache.bytes"]==str(size), "Native cache inspection mismatch")
    require(ev.read_json(evidence/"history-before.json")==ev.read_json(evidence/"history-after.json"),
            "Cancelled attempt changed after retry")
    actual=(evidence/"resumed.mid").read_bytes()
    require(actual==(evidence/"fresh.mid").read_bytes()==(evidence/"exported.mid").read_bytes(),
            "Resumed, fresh and exported MIDI differ")
    notes=parse_midi(actual,SECONDS)
    midi=mido.MidiFile(file=io.BytesIO(actual))
    require(midi.type==0 and midi.ticks_per_beat==4800
            and sum(x.time for x in midi.tracks[0]) in (SECONDS*9600,SECONDS*9600+1),
            "Wrong maximum-duration MIDI clock")
    check=fields((evidence/"result.stdout").read_bytes())
    require(check["status"]=="verified" and int(check["samples"])==SAMPLES
            and int(check["notes"])==len(notes) and check["result.sha256"]==sha256(actual).hexdigest()
            and check["outcome.sha256"]==ev.digest(evidence/"outcome.manifest"),
            "Result receipt mismatch")
    fresh=json.loads((evidence/"fresh.stdout").read_bytes())
    require(fresh["status"]=="completed" and fresh["engine"]=="basic-pitch"
            and fresh["samples"]==SAMPLES and fresh["notes"]==len(notes),"Fresh inference receipt mismatch")
    require(fields((evidence/"check-export.stdout").read_bytes())["status"]=="verified-export",
            "Detached export not verified")
    require(report["notes"]==len(notes) and report["midi_sha256"]==sha256(actual).hexdigest(),
            "Incorrect report")
    print(json.dumps(dict(seconds=SECONDS,windows=WINDOWS,restored=prefix,computed=WINDOWS-prefix,
                          notes=len(notes),midi_sha256=report["midi_sha256"],
                          processes=report["processes"],musical_quality_admission=False)))
    # Independent artifact readback sees hashes and geometry, not raw activations.


def run(worker,host,work,evidence,commit):
    require(re.fullmatch("[0-9a-f]{40}",commit) is not None,"Missing source commit")
    require(subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip()==commit,
            "Wrong source checkout")
    work.mkdir(parents=True,exist_ok=False)
    evidence.mkdir(parents=True,exist_ok=False)
    source,selected=sources(work)
    source_sha=ev.digest(source)
    pcm_sha=pcm_digest(selected,SAMPLES)
    model=work/"basic-pitch.onnx"
    ev.fetch_file(URL,model,230444,PIN)
    queue=work/"queue"
    call(evidence,"init",worker,"--recognition-audio-init",queue)
    start,end=START*1000000,(START+SECONDS)*1000000
    # Exactly 30 minutes is admissible; one extra frame is not.
    call(evidence,"over-limit",worker,"--recognition-options-plan",queue,source,start,end+1000000,BASIC_DEFAULT,code=3)
    plan=fields(call(evidence,"plan",worker,"--recognition-options-plan",queue,source,start,end,BASIC_DEFAULT),
                "PIANINO-RECOGNITION-ADD-PLAN-4")
    require(plan["source.sha256"]==source_sha and plan["writes"]=="none","Wrong original plan")
    approval=plan["plan.sha256"]
    job_id=approval[:32]
    call(evidence,"add",worker,"--recognition-options-add",queue,job_id,source,approval,start,end,BASIC_DEFAULT)
    job=queue/"jobs"/job_id
    input_sha=ev.digest(job/"input.wav")
    require(input_sha==plan["input.sha256"] and ev.digest(job/"source.wav")==source_sha
            and pcm_digest(job/"input.wav",SAMPLES)==pcm_sha,"Selected PCM differs from independent fixture")
    cache=job/"basic-pitch-checkpoints"
    first=job/"attempts"/"00000001"
    second=job/"attempts"/"00000002"
    stats={}
    stats["cancelled"]=process(evidence,"cancelled",worker,"--recognition-run-checkpoint",queue,job_id,1,model,
        cancel=lambda: call(evidence,"cancel",worker,"--recognition-cancel",queue,job_id,1))
    require(not (first/"transcription.mid").exists(),"Cancelled task published MIDI")
    manifest=(cache/MANIFEST).read_bytes()
    before=cache_inventory(cache,manifest)
    ev.write_json(evidence/"cache-before.json",before)
    history=counters.snapshot(first)
    ev.write_json(evidence/"history-before.json",history)
    call(evidence,"retry",worker,"--recognition-retry",queue,job_id,1)
    call(evidence,"inspect-prefix",worker,"--recognition-checkpoints",queue,job_id,2)
    stats["resumed"]=process(evidence,"resumed",worker,"--recognition-resume",queue,job_id,2,model)
    call(evidence,"inspect-complete",worker,"--recognition-checkpoints",queue,job_id,2)
    require((cache/MANIFEST).read_bytes()==manifest,"Manifest changed")
    ev.write_json(evidence/"cache-after.json",cache_inventory(cache,manifest))
    ev.write_json(evidence/"history-after.json",counters.snapshot(first))
    (evidence/MANIFEST).write_bytes(manifest)
    shutil.copyfile(job/"job.manifest",evidence/"job.manifest")
    result=fields(call(evidence,"result",worker,"--recognition-check-result",queue,job_id,2))
    shutil.copyfile(second/"outcome.manifest",evidence/"outcome.manifest")
    shutil.copyfile(second/"transcription.mid",evidence/"resumed.mid")
    export=work/"export"
    receipt=fields(call(evidence,"export",worker,"--recognition-export-result",queue,job_id,2,
                       result["result.sha256"],export,result["outcome.sha256"]))
    require(receipt["input-audio"]=="excluded","Export included private input")
    offline=work/"queue-offline"
    queue.rename(offline)
    try:
        call(evidence,"check-export",worker,"--recognition-check-export",export,receipt["receipt.sha256"])
        shutil.copyfile(export/"transcription.mid",evidence/"exported.mid")
    finally:
        offline.rename(queue)
    stats["fresh"]=process(evidence,"fresh",host,"--basic-pitch",model,selected,evidence/"fresh.mid")
    require(ev.digest(source)==ev.digest(job/"source.wav")==source_sha
            and ev.digest(job/"input.wav")==input_sha and pcm_digest(selected,SAMPLES)==pcm_sha,
            "Original or selected audio changed")
    ev.verify_file(model,230444,PIN)
    ev.write_json(evidence/"check.json",dict(schema="pianino.basic-pitch.1800s.v1",commit=commit,
        worker_sha256=ev.digest(worker),host_sha256=ev.digest(host),model_sha256=PIN,
        source_sha256=source_sha,input_sha256=input_sha,pcm_sha256=pcm_sha,
        source_frames=RATE*(START+SECONDS+1),selected_samples=SAMPLES,start_us=start,end_us=end,
        prefix=len(before),notes=int(result["notes"]),midi_sha256=result["result.sha256"],
        processes=stats,actual_inference=True,musical_quality_admission=False))
    readback(evidence,commit)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    sub=parser.add_subparsers(dest="mode",required=True)
    native=sub.add_parser("run")
    for name in ("worker","host","work","evidence"):
        native.add_argument(name,type=lambda p: Path(p).resolve())
    native.add_argument("commit")
    verify=sub.add_parser("readback")
    verify.add_argument("evidence",type=Path)
    verify.add_argument("commit")
    args=parser.parse_args()
    if args.mode=="run":
        run(args.worker,args.host,args.work,args.evidence,args.commit)
    else:
        readback(args.evidence,args.commit)
