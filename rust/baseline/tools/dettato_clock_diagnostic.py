"""Inspect timing mismatch using existing MusicNet evidence, not new inference.

Only pinned CSV annotations are downloaded. The earlier source-proof receipt
binds the excerpt and source clock. Diagnostic time transforms are never
written to MIDI, source data, official metrics or the acceptance gate.
"""
import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
import re
import tempfile

from dettato_corpus import musicnet_notes
from dettato_eval import LOCK, SOURCE, ONSET
from dettato_musicnet_mirror import MIRROR_REVISION, PAIRS, member_specs, download_member
from dettato_recording_summary import require, read

SHIFT_MS = tuple(range(-200,201,5))
DRIFT_PPM = tuple(range(-6000,6001,1000))


def groups(rows):
    result=defaultdict(list)
    for pitch,on in rows:
        require(type(pitch) is int and 0<=pitch<=127
                and type(on) in (int,float) and math.isfinite(on),
                "Invalid onset diagnostic row")
        result[pitch].append(on)
    return {p:sorted(v) for p,v in result.items()}


def score(truth,predicted,ms=0,ppm=0):
    """Same ordered one-to-one onset predicate as the official matcher."""
    shift=ms/1000
    drift=ppm/1e6
    total=0
    for pitch,a in truth.items():
        b=predicted.get(pitch,())
        i=j=0
        while i<len(a) and j<len(b):
            delta=b[j]+shift+drift*b[j]-a[i]
            if delta < -ONSET:
                j+=1
            elif delta > ONSET:
                i+=1
            else:
                i+=1
                j+=1
                total+=1
    return total


def fit(truth,predicted,affine):
    best=None
    for ms in SHIFT_MS:
        for ppm in DRIFT_PPM if affine else (0,):
            matched=score(truth,predicted,ms,ppm)
            # Prefer the simpler constant-offset hypothesis when equal.
            # An unnecessary slope can extrapolate badly to the other half.
            key=(-matched,abs(ppm),abs(ms),ms,ppm)
            if best is None or key<best[0]:
                best=(key,dict(shift_ms=ms,drift_ppm=ppm,matched=matched))
    return best[1]


def analyze(truth,predicted,seconds):
    require(16<seconds<=128 and len(truth)<=200000 and len(predicted)<=200000
            and all(0<=n[1]<seconds for n in truth+predicted),"Invalid diagnostic duration")
    a,b=groups(truth),groups(predicted)
    base=score(a,b)
    half=seconds/2
    # Assign events to halves BEFORE any transform. Neither fitted
    # hypothesis can borrow events from the other half.
    parts=[(groups([n for n in truth if (n[1]>=half)==bool(i)]),
            groups([n for n in predicted if (n[1]>=half)==bool(i)])) for i in (0,1)]
    cross=[]
    for i in (0,1):
        fitted=fit(*parts[i],True)
        test=parts[1-i]
        cross.append(dict(fit_half=i+1,test_half=2-i,fit=fitted,
                          test_reference=sum(map(len,test[0].values())),
                          test_predicted=sum(map(len,test[1].values())),
                          test_baseline_matched=score(*test),
                          test_transformed_matched=score(*test,fitted["shift_ms"],fitted["drift_ppm"])))
    return dict(reference=len(truth),predicted=len(predicted),baseline_matched=base,
                constant_fit=fit(a,b,False),affine_fit=fit(a,b,True),
                cross_half_diagnostics=cross,
                search_shift_ms=[SHIFT_MS[0],SHIFT_MS[-1],5],
                search_drift_ppm=[DRIFT_PPM[0],DRIFT_PPM[-1],1000],
                transformed_counts_not_acceptance_metrics=True,
                source_alignment_error_proven=False,production_changed=False)


def clock_review(evaluation,proof,root):
    require(evaluation["schema"]=="pianino-dettato-long-evaluation-v1"
            and evaluation["model_lock_sha256"]==LOCK and evaluation["original_source_commit"]==SOURCE,
            "Wrong evaluator identity")
    require(proof["schema"]=="pianino-dettato-musicnet-mirror-v1"
            and proof["mirror_revision"]==MIRROR_REVISION
            and proof["official_archive_equivalence_verified"] is False
            and proof["heldout_confirmed"] is False,"Wrong MusicNet mirror identity")
    source=proof["source_proof"]
    require(source["local_pairs_verified"] is True and source["source_recordings"]==len(PAIRS)
            and source["excerpts"]==len(PAIRS),"Expected verified fixed corpus")
    recordings={r["track"]:r for r in source["recordings"]}
    require(len(recordings)==len(source["recordings"]) and set(recordings)==set(PAIRS),
            "Wrong source recording IDs")
    expected_members={r["file"]:r for r in proof["members"]}
    require(len(expected_members)==len(proof["members"])==2*len(PAIRS),"Wrong mirror member receipts")
    cases=evaluation["results"]
    require(len(cases)==len(PAIRS) and len({r["case"] for r in cases})==len(PAIRS)
            and all(r["measured"] is True and r["kind"]=="recorded" for r in cases),
            "Incomplete real evaluation")
    root.mkdir()
    (root/"test_labels").mkdir()
    for spec in member_specs():
        if spec[1]!="test_labels":
            continue
        received=download_member(root,spec)
        require(received==expected_members.get(received["file"]),"Annotation differs from prior source proof")
    out=[]
    seen=set()
    for row in cases:
        m=re.fullmatch(r"musicnet-([0-9]{4})-([0-9]+)-([0-9]+)",row["case"])
        require(m is not None,"Invalid MusicNet excerpt ID")
        track=m.group(1)
        first,last=map(int,m.groups()[1:])
        require(track in recordings and track not in seen,"Unexpected or duplicate MusicNet excerpt")
        seen.add(track)
        record=recordings[track]
        require(record["source_labels_sha256"]==expected_members["test_labels/"+track+".csv"]["sha256"]
                and record["source_audio_sha256"]==expected_members["test_data/"+track+".wav"]["sha256"],
                "Source proof hashes differ")
        require(len(record["windows"])==1,"Expected one clean window")
        window=record["windows"][0]
        seconds=row["source_seconds"]
        require(window["id"]==row["case"] and window["first_frame"]==first and window["last_frame"]==last
                and window["excerpt_sha256"]==row["source_sha256"]
                and 0<=first<last<=record["source_frames"] and seconds==(last-first)/44100,
                "Excerpt proof differs")
        truth=[]
        for on,off,_,pitch in musicnet_notes(root/"test_labels"/(track+".csv"),record["source_frames"]):
            if off<=first or on>=last:
                continue
            require(first<=on<off<=last,"Excerpt cuts an annotated note")
            truth.append((pitch,(on-first)/44100))
        require(len(truth)==window["notes"]==row["native_truth"]["reference"],"Truth count differs")
        scope=row["program_scope"]
        predicted=[(n["pitch"],n["on"]) for n in scope["notes"]]
        require(len(predicted)==sum(scope["native_program_counts"].values())
                and len(predicted)<=row["native_truth"]["predicted"],"Prediction scope differs")
        report=analyze(truth,predicted,seconds)
        require(report["baseline_matched"]==row["native_truth"]["matched"],
                "Original onset matcher cannot be reproduced")
        report.update(case=row["case"],source_sha256=row["source_sha256"],
                      official_pitch_f1=row["native_truth"]["onset_f1"],
                      official_offset_f1=row["native_truth"]["offset_f1"])
        out.append(report)
    return dict(schema="pianino-dettato-clock-diagnostic-v1",complete=True,
                source="previous verified excerpt receipts and rechecked pinned CSV",
                audio_reverified_this_pass=False,results=out,
                heldout_confirmed=False,source_alignment_error_proven=False,
                acceptance_metrics_changed=False,promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--evaluation",type=Path,required=True)
    p.add_argument("--proof",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    with tempfile.TemporaryDirectory(prefix="pianino-clock-") as tmp:
        result=clock_review(read(a.evaluation),read(a.proof),Path(tmp)/"csv")
    with a.output.open("x",encoding="utf-8") as out:
        json.dump(result,out,indent=2,allow_nan=False,sort_keys=True)
        out.write("\n")
    print("M1_DETTATO_CLOCK_DIAGNOSTIC",len(result["results"]),"not acceptance",flush=True)


if __name__=="__main__":
    main()
