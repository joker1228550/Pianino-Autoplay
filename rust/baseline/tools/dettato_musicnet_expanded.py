#!/usr/bin/env python3
"""Pinned 30-fragment MusicNet development cohort, no holdout or release claim.

Reuse the prior mirror's bounded exact downloads and PCM conversion. The
frozen plan includes all ten test source groups, 3 annotation-clean windows
per recording, including solo instruments. No inference result selects data.
Only evidence and derived MIDI may leave CI; source WAV/CSV and weights do not.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
from pathlib import Path
import statistics
import wave

import dettato_corpus as corpus
import dettato_eval as ev
import dettato_musicnet_mirror as mirror
from dettato_musicnet_verified import bounded_read
from recognition_corpus_freeze import audio_identity

PLAN=Path(__file__).resolve().parents[1]/"fixtures/musicnet-expanded-plan.json"
TRACKS=("1759","1819","2106","2191","2298","2303","2382","2416","2556","2628")
RATE=44100
MAX_TRANSFER=270*1024**2
SCHEMA="pianino-musicnet-expanded-stage-v1"
require=ev.require


def canonical(value):
    return json.dumps(value,sort_keys=True,separators=(",",":"),allow_nan=False)


def load_plan():
    plan,checksum=bounded_read(PLAN)
    require(plan["schema"]=="pianino-musicnet-expanded-plan-v1"
            and plan["revision"]==mirror.MIRROR_REVISION
            and plan["role"]=="development-only" and plan["model_training_exposure"]=="unverified"
            and [r["track"] for r in plan["recordings"]]==list(TRACKS),"Changed fixed development plan")
    total=0
    for r in plan["recordings"]:
        track=r["track"]
        require(len(r["members"])==2 and len(r["windows"])==3,"Incomplete recording plan")
        for m,folder,ext in zip(r["members"],("test_data","test_labels"),("wav","csv")):
            require(m["file"]==folder+"/"+track+"."+ext and type(m["bytes"]) is int
                    and 0<m["bytes"]<=64*1024**2 and len(m["git_oid"])==40
                    and all(x in "0123456789abcdef" for x in m["git_oid"]),"Invalid member pin")
            total+=m["bytes"]
        last=0
        for w in r["windows"]:
            require(type(w["first"]) is int and type(w["last"]) is int
                    and 0<=last<=w["first"]<w["last"]
                    and 16*RATE<w["last"]-w["first"]<=128*RATE
                    and type(w["notes"]) is int and 1<=w["notes"]<=corpus.MAX_NOTES
                    and w["programs"]==sorted(set(w["programs"])) and w["programs"]
                    and all(type(x) is int and 0<=x<=127 for x in w["programs"]),"Invalid fixed window")
            last=w["last"]
    require(total<=MAX_TRANSFER,"Expanded mirror transfer budget")
    return plan,checksum


def specs(recordings):
    return [(r["track"],*m["file"].split("/"),m["bytes"],m["git_oid"])
            for r in recordings for m in r["members"]]


def clean_notes(events,w,total):
    first,last=w["first"],w["last"]
    require(0<=first<last<=total,"Window outside actual source")
    notes=[]
    for on,off,program,pitch in events:
        if off<=first or on>=last:
            continue
        require(first<=on<off<=last,"Fixed window cuts an annotated note")
        notes.append(dict(on=(on-first)/RATE,off=(off-first)/RATE,program=program,pitch=pitch,
                          drum=False,velocity=64))
    notes.sort(key=lambda n:(n["on"],n["program"],n["pitch"],n["off"]))
    require(len(notes)==w["notes"] and sorted({n["program"] for n in notes})==w["programs"],
            "Fixed note count/program inventory differs")
    corpus.valid_truth(notes,(last-first)/RATE)
    return notes


def window_id(track,w):
    return f'musicnet-{track}-{w["first"]}-{w["last"]}'


def truth_hash(notes):
    return hashlib.sha256(canonical(notes).encode("utf-8")).hexdigest()


def stage(root,work,track=None):
    plan,plan_sha=load_plan()
    selected=[r for r in plan["recordings"] if track is None or r["track"]==track]
    require(len(selected)==(10 if track is None else 1),"Wrong recording selection")
    require(not root.exists() and not work.exists() and root.resolve()!=work.resolve()
            and root.resolve() not in work.resolve().parents
            and work.resolve() not in root.resolve().parents,"Use new separate roots")
    root.mkdir()
    for name in ("test_data","test_labels"):
        (root/name).mkdir()
    memberspec=specs(selected)
    with ThreadPoolExecutor(max_workers=3) as pool:
        members=list(pool.map(lambda spec:mirror.download_member(root,spec),memberspec))
    require(members==[mirror.verify_member(root,s) for s in memberspec],"Source changed after acquisition")
    work.mkdir()
    (work/"evidence").mkdir()
    (work/"corpus").mkdir()
    cases=[]
    records=[]
    for r in selected:
        audio,labels=corpus.musicnet_source(root,r["track"])
        proof=dict(track=r["track"],source_group="musicnet-"+r["track"],windows=[])
        with corpus.musicnet_audio(audio) as (channels,total,conversion,read):
            events=list(corpus.musicnet_notes(labels,total))
            proof.update(source_frames=total,channels=channels,conversion=conversion,annotation_rows=len(events))
            for w in r["windows"]:
                name=window_id(r["track"],w)
                notes=clean_notes(events,w,total)
                target=work/"corpus"/(name+".wav")
                with target.open("xb") as stream,wave.open(stream,"wb") as out:
                    out.setparams((channels,2,RATE,0,"NONE","not compressed"))
                    for start in range(w["first"],w["last"],8192):
                        out.writeframesraw(read(start,min(8192,w["last"]-start)))
                identity=audio_identity(target,128*RATE*4+1048576)
                require(identity["frames"]==w["last"]-w["first"] and identity["rate"]==RATE
                        and identity["channels"]==channels,"Staged audio geometry differs")
                cases.append(dict(id=name,file=target.name,source_sha256=identity["wav_sha256"],rate=RATE,
                    seconds=identity["frames"]/RATE,kind="recorded",dataset="musicnet",training_exposure="unverified",
                    provenance=f'MusicNet test mirror {mirror.MIRROR_REVISION}; track {r["track"]}; original archive equivalence unverified',
                    annotation="Original mirror CSV sample indices; one-based GM to zero-based; no measured velocity",
                    velocity_truth="not-annotated",truth=notes))
                proof["windows"].append(dict(id=name,**w,truth_sha256=truth_hash(notes),**identity))
        records.append(proof)
    require(len(cases)==3*len(selected) and len({c["source_sha256"] for c in cases})==len(cases)
            and len({w["pcm_geometry_sha256"] for r in records for w in r["windows"]})==len(cases),
            "Incomplete or duplicate staged windows")
    require(members==[mirror.verify_member(root,s) for s in memberspec],"Original pairs changed")
    ev.write_json(work/"evidence"/"corpus.json",cases)
    receipt=dict(schema=SCHEMA,plan_sha256=plan_sha,mirror_revision=mirror.MIRROR_REVISION,
                 records=records,members=members,case_count=len(cases),
                 corpus_sha256=ev.digest(work/"evidence"/"corpus.json"),
                 source_groups=len(records),development_only=True,heldout_confirmed=False,
                 official_archive_equivalence_verified=False,recognition_measured=False,release_accepted=False)
    ev.write_json(work/"evidence"/"expanded-stage.json",receipt)
    print("MUSICNET_EXPANDED_STAGED",json.dumps(dict(recordings=len(records),fragments=len(cases),
         notes=sum(len(c["truth"]) for c in cases),programs=sorted({n["program"] for c in cases for n in c["truth"]}),
         plan_sha256=plan_sha)),flush=True)


def check_stage(root,work,full_receipt=None):
    plan,plan_sha=load_plan()
    receipt,_=bounded_read(work/"evidence"/"expanded-stage.json")
    cases,case_sha=bounded_read(work/"evidence"/"corpus.json")
    require(receipt["schema"]==SCHEMA and receipt["plan_sha256"]==plan_sha
            and receipt["corpus_sha256"]==case_sha and receipt["development_only"] is True
            and receipt["heldout_confirmed"] is False and receipt["release_accepted"] is False,
            "Invalid stage receipt")
    ids=[r["track"] for r in receipt["records"]]
    require(ids==[t for t in TRACKS if t in ids] and len(ids) in (1,10),"Incorrect source groups")
    selected=[r for r in plan["recordings"] if r["track"] in ids]
    require(receipt["members"]==[mirror.verify_member(root,s) for s in specs(selected)],"Pinned original pair changed")
    expected_cases=[]
    for r,proof in zip(selected,receipt["records"]):
        audio,labels=corpus.musicnet_source(root,r["track"])
        with corpus.musicnet_audio(audio) as (channels,total,conversion,read):
            events=list(corpus.musicnet_notes(labels,total))
            require((proof["source_frames"],proof["channels"],proof["conversion"],proof["annotation_rows"])
                    ==(total,channels,conversion,len(events)) and len(proof["windows"])==3,"Source metadata changed")
            for w,b in zip(r["windows"],proof["windows"]):
                name=window_id(r["track"],w)
                require(b["id"]==name and all(b[k]==v for k,v in w.items()),"Plan window changed")
                case=cases[len(expected_cases)]
                require(case["id"]==name and case["file"]==name+".wav","Wrong actual case")
                notes=clean_notes(events,w,total)
                require(case["truth"]==notes and b["truth_sha256"]==truth_hash(notes),"Actual annotation differs")
                path=work/"corpus"/case["file"]
                identity=audio_identity(path,128*RATE*4+1048576)
                require(all(b[k]==v for k,v in identity.items()) and case["source_sha256"]==identity["wav_sha256"],
                        "Actual staged audio differs")
                with wave.open(str(path),"rb") as stream:
                    for pos in range(w["first"],w["last"],8192):
                        n=min(8192,w["last"]-pos)
                        require(stream.readframes(n)==read(pos,n),"Staged PCM differs from original interval")
                    require(not stream.readframes(1),"Trailing staged PCM")
                expected_cases.append(name)
    require([c["id"] for c in cases]==expected_cases and len(cases)==receipt["case_count"]
            and receipt["source_groups"]==len(ids),"Changed staged inventory")
    if full_receipt is not None:
        full,_=bounded_read(full_receipt)
        require(full["schema"]==SCHEMA and full["plan_sha256"]==plan_sha and full["case_count"]==30
                and [r["track"] for r in full["records"]]==list(TRACKS),"Missing full frozen cohort")
        require(receipt["records"]==[r for r in full["records"] if r["track"] in ids]
                and receipt["members"]==[m for m in full["members"] if m["track"] in ids],
                "Recreated shard differs from pre-inference full cohort")
    return receipt,cases


def acquire(root,work,full):
    check_stage(root,work,full)
    models=work/"models"
    models.mkdir()
    for name,revision,filename,size,checksum in ev.pinned_files():
        target=models/name/filename
        target.parent.mkdir(exist_ok=True)
        ev.fetch_file(f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}",
                      target,size,checksum)
    ev.write_json(work/"evidence"/"weights.json",dict(verified=True,lock_sha256=ev.LOCK,
                  files=ev.verify_models(models)))


def finalize(root,work,full,host):
    stage_receipt,cases=check_stage(root,work,full)
    evidence=work/"evidence"
    evaluation,evaluation_sha=bounded_read(evidence/"long-evaluation.json")
    require(evaluation["schema"]=="pianino-dettato-long-evaluation-v1"
            and evaluation["model_lock_sha256"]==ev.LOCK and evaluation["original_source_commit"]==ev.SOURCE
            and evaluation["native_sha256"]==ev.digest(host) and len(evaluation["results"])==len(cases),
            "Wrong full measurement identity")
    rows=[]
    for case,r in zip(cases,evaluation["results"]):
        name=case["id"]
        require(r["case"]==name and r["source_sha256"]==case["source_sha256"]
                and r["measured"] is True,"Incomplete fixed measurement: "+name)
        reference,_=bounded_read(evidence/(name+".reference.json"))
        require(reference["input_sha256"]==case["source_sha256"] and reference["source_commit"]==ev.SOURCE,
                "Reference input identity differs")
        path=evidence/(name+".long.mid")
        if r["midi_sha256"] is None:
            require(not path.exists(),"Unexpected no-notes MIDI")
            native=[]
        else:
            require(ev.digest(path)==r["midi_sha256"],"Actual native SMF SHA differs")
            native=ev.inspect_native_smf(path.read_bytes(),case["seconds"])["notes"]
        old=reference["notes"]
        expected={"native_truth":ev.annotation_comparison(case,native),
                  "reference_truth":ev.annotation_comparison(case,old),
                  "parity_pitch":ev.compare(old,native),"parity_program":ev.compare(old,native,True),
                  "native_seams":ev.seam_report(case["truth"],native,case["seconds"]),
                  "reference_seams":ev.seam_report(case["truth"],old,case["seconds"])}
        require(all(canonical(r[k])==canonical(v) for k,v in expected.items()),"Actual musical metrics differ")
        gm={"native":ev.annotation_comparison(case,native,True),"upstream":ev.annotation_comparison(case,old,True)}
        for arm in ("native","reference"):
            p=r[arm]
            require(p["timeout"] is False and p["exit_code"] in ((0,3) if arm=="native" else (0,))
                    and p["wall_seconds"]>0 and p["peak_rss_kib"]>0,"Invalid real process measurement")
        gate=expected["parity_pitch"]["onset_f1"]>=.95 and expected["parity_pitch"]["offset_f1"]>=.90 and expected["parity_program"]["onset_f1"]>=.90
        require(r["diagnostic_parity_pass"] is gate,"Historical strict gate changed")
        rows.append(dict(id=name,source_sha256=case["source_sha256"],truth_sha256=truth_hash(case["truth"]),
                         seconds=case["seconds"],truth_notes=len(case["truth"]),native_midi_sha256=r["midi_sha256"],
                         native=r["native"],reference=r["reference"],scores=expected,gm_annotation=gm,
                         diagnostic_parity_pass=gate))
    require(evaluation["diagnostic_pass"] is all(r["diagnostic_parity_pass"] for r in rows),"Aggregate strict gate differs")
    ev.verify_models(work/"models")
    report=dict(schema="pianino-musicnet-expanded-measurement-v1",stage=stage_receipt,
                evaluation_sha256=evaluation_sha,model_lock_sha256=ev.LOCK,upstream_source=ev.SOURCE,
                native_sha256=ev.digest(host),rows=rows,measurement_complete=True,
                diagnostic_parity_pass=evaluation["diagnostic_pass"],heldout_confirmed=False,release_accepted=False)
    ev.write_json(evidence/"expanded-measurement.json",report)
    print("MUSICNET_EXPANDED_TRACK_MEASURED",stage_receipt["records"][0]["track"],
          len(rows),"diagnostic gate",report["diagnostic_parity_pass"],flush=True)


def aggregate(folder,full):
    plan,sha=load_plan()
    frozen,_=bounded_read(full)
    require(frozen["schema"]==SCHEMA and frozen["plan_sha256"]==sha and frozen["case_count"]==30
            and [r["track"] for r in frozen["records"]]==list(TRACKS),"Wrong full cohort")
    rows=[]
    hosts=set()
    for track,proof in zip(TRACKS,frozen["records"]):
        path=folder/("expanded-"+track)/"expanded-measurement.json"
        r,_=bounded_read(path)
        require(r["schema"]=="pianino-musicnet-expanded-measurement-v1"
                and r["measurement_complete"] is True and r["release_accepted"] is False
                and r["heldout_confirmed"] is False and r["model_lock_sha256"]==ev.LOCK
                and r["upstream_source"]==ev.SOURCE and r["stage"]["records"]==[proof]
                and r["stage"]["members"]==[m for m in frozen["members"] if m["track"]==track]
                and len(r["rows"])==3,"Incomplete or changed shard "+track)
        hosts.add(r["native_sha256"])
        for row,w in zip(r["rows"],proof["windows"]):
            require(row["id"]==w["id"] and row["source_sha256"]==w["wav_sha256"]
                    and row["truth_sha256"]==w["truth_sha256"] and row["truth_notes"]==w["notes"],
                    "Measurement does not bind frozen window")
            rows.append(dict(track=track,**row))
        require(r["diagnostic_parity_pass"] is all(x["diagnostic_parity_pass"] for x in r["rows"]),"Shard gate differs")
    require(len(rows)==30 and len({r["id"] for r in rows})==30,"Missing measured windows")
    def scores(cohort,arm):
        key="native_truth" if arm=="native" else "reference_truth"
        return {metric:statistics.mean(r["scores"][key][metric] for r in cohort)
                for metric in ("onset_f1","offset_f1")}
    per_recording={t:{arm:scores([r for r in rows if r["track"]==t],arm)
                       for arm in ("native","upstream")} for t in TRACKS}
    report=dict(schema="pianino-musicnet-expanded-summary-v1",plan_sha256=sha,case_count=30,
        source_groups=10,annotation_notes=sum(r["truth_notes"] for r in rows),native_hosts=sorted(hosts),
        per_recording=per_recording,mean_by_recording={arm:{metric:statistics.mean(
            per_recording[t][arm][metric] for t in TRACKS) for metric in ("onset_f1","offset_f1")}
            for arm in ("native","upstream")},
        strict_parity_pass_count=sum(r["diagnostic_parity_pass"] for r in rows),rows=rows,
        complete=True,development_only=True,heldout_confirmed=False,release_accepted=False)
    ev.write_json(folder/"expanded-summary.json",report)
    print("MUSICNET_EXPANDED_COMPLETE",json.dumps({k:v for k,v in report.items() if k!="rows"}),flush=True)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("action",choices=("stage","check","models","finalize","aggregate"))
    p.add_argument("--root",type=Path)
    p.add_argument("--work",type=Path,required=True)
    p.add_argument("--track",choices=TRACKS)
    p.add_argument("--full",type=Path)
    p.add_argument("--host",type=Path)
    a=p.parse_args()
    if a.action=="stage":
        stage(a.root,a.work,a.track)
    elif a.action=="check":
        check_stage(a.root,a.work,a.full)
    elif a.action=="models":
        acquire(a.root,a.work,a.full)
    elif a.action=="finalize":
        finalize(a.root,a.work,a.full,a.host)
    else:
        aggregate(a.work,a.full)
