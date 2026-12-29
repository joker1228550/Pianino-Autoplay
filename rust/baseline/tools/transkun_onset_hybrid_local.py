"""Aggregate-only, local diagnostic; no MIDI writing, fallback, or promotion."""
import argparse
from bisect import bisect_left, bisect_right
from collections import defaultdict
import json
import math
from pathlib import Path

import recognition_quality as q
import recognition_corpus_freeze as freeze
import transkun_compare_local as c
import transkun_local_pin as pin

POLICY = "mutually-unique-50ms-onset-only-preserve-dettato-v1"
require = freeze.require

def groups(notes):
    by = defaultdict(list)
    for i,n in enumerate(notes):
        require(set(n)==freeze.NOTE_FIELDS and math.isfinite(n["on"]) and math.isfinite(n["off"])
                and 0<=n["on"]<n["off"],"Invalid note")
        by[n["pitch"],n["program"],n["drum"]].append(i)
    return by

def unique_near(index, on):
    delta = lambda pair: pair[0]-on
    start=bisect_left(index,-q.ev.ONSET,key=delta)
    stop=bisect_right(index,q.ev.ONSET,key=delta)
    return index[start][1] if stop-start==1 else None

def group_guard(original, proposed, ids):
    """Equivalent to all ordered pairs in original on/off/index order.

    Distinct old attacks must not reverse or acquire a tie. Any previously
    nonoverlapping notes must remain nonoverlapping. Exact inclusive float
    comparisons, no epsilon. Same-time old attacks retain policy semantics.
    """
    order=sorted(ids,key=lambda i:(original[i]["on"],original[i]["off"],i))
    offsets=sorted(original[i]["off"] for i in order)
    previous_on=None
    earlier_max=-math.inf
    same_time_max=-math.inf
    for i in order:
        old_on=original[i]["on"]
        new_on=proposed[i]["on"]
        if old_on!=previous_on:
            earlier_max=max(earlier_max,same_time_max)
            same_time_max=-math.inf
            previous_on=old_on
        if new_on<=earlier_max:
            return False
        k=bisect_right(offsets,old_on)
        if k and offsets[k-1]>new_on:
            return False
        same_time_max=max(same_time_max,new_on)
    return True

def hybrid(old, alternative):
    # This policy is fixed before execution. It intentionally ignores truth.
    result=[dict(n) for n in old]
    og,tg=groups(old),groups(alternative)
    counts=dict(old_notes=len(old),alternative_notes=len(alternative),
                mutually_unique=0,invalid_new_onset=0,proposed_changes=0,
                guard_rejected_groups=0,guard_rejected_changes=0,changed=0)
    for route,ids in sorted(og.items()):
        a=sorted((old[i]["on"],i) for i in ids)
        b=sorted((alternative[j]["on"],j) for j in tg.get(route,[]))
        changes=[]
        for i in ids:
            j=unique_near(b,old[i]["on"])
            if j is None or unique_near(a,alternative[j]["on"])!=i:
                continue
            counts["mutually_unique"]+=1
            new=alternative[j]["on"]
            if not 0<=new<old[i]["off"]:
                counts["invalid_new_onset"]+=1
                continue
            if new!=old[i]["on"]:
                result[i]["on"]=new
                changes.append(i)
        counts["proposed_changes"]+=len(changes)
        if changes and not group_guard(old,result,ids):
            counts["guard_rejected_groups"]+=1
            counts["guard_rejected_changes"]+=len(changes)
            for i in changes:
                result[i]["on"]=old[i]["on"]
        else:
            counts["changed"]+=len(changes)
    require(counts["proposed_changes"]==counts["changed"]+counts["guard_rejected_changes"],
            "Change accounting mismatch")
    require(len(result)==len(old),"Note set changed")
    for a,b in zip(old,result):
        require(all(a[k]==b[k] for k in a if k!="on") and 0<=b["on"]<b["off"],
                "Non-onset mutation")
    require(all(group_guard(old,result,ids) for ids in og.values()),"Postcondition failed")
    return result,counts

def evaluate(manifest,base,wheel_pin):
    # Existing verifier independently reads every exact prediction, audio hash,
    # C35 provenance, annotations and wheel/weight/config binding before scoring.
    validated=c.evaluate(manifest,base,wheel_pin)
    require(validated["candidate_admitted"] is False,"Unexpected admission")
    results=[]
    for case in manifest["cases"]:
        def reread(engine):
            receipt=case["predictions"][engine]
            raw=q.read_regular(c.local_file(base,receipt["midi"]),q.MAX_MIDI)
            c.check_hash(raw,receipt["midi_sha256"])
            return q.parse_midi(raw,case["seconds"])
        old=reread("dettato")
        alt=reread("transkun-2.0.1-v2-no-ext")
        combined,counts=hybrid(old,alt)
        # Dettato fields, including absolute note-offs and velocity, preserved.
        # Durations can change, because release minus attack changes.
        a=q.metrics(case,old,"dettato")["pitch"]
        b=q.metrics(case,combined,"dettato")["pitch"]
        require(a["predicted"]==b["predicted"]==len(old),"Invalid metric")
        results.append({"case":case["id"],"split":case["split"],
                        "annotation_convention":case["annotation_convention"],
                        "raw_key_offset_comparable":case["annotation_convention"]=="raw-key-release",
                        "counts":counts,"dettato":a,"hybrid":b})
    return {"schema":"pianino-transkun-hybrid-diagnostic-v1","policy":POLICY,"c35":c.C35,
            "candidate_admitted":False,"absolute_note_offs_preserved":True,
            "durations_may_change":True,"midi_written":False,
            "pedal_policy":"Not evaluated or modified by onset-only diagnostic",
            "results":results}

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("manifest",type=Path)
    p.add_argument("wheel",type=Path)
    args=p.parse_args()
    _,manifest=freeze.read_json(args.manifest)
    print(json.dumps(evaluate(manifest,args.manifest.parent,pin.verify_wheel(args.wheel)),
                     ensure_ascii=False,indent=2,allow_nan=False))
if __name__=="__main__":
    main()
