#!/usr/bin/env python3
"""Independently check native baseline FIFO conflict witnesses against SMF.

A native witness records RAW intended intervals. SMF cannot recover their
original note identities. Verify only the witness's contradictory ordering
and attack/release multiplicities in actual ordinary MIDI, never repair it.
"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path

import dettato_eval as ev
import dettato_instrument_scope as scope

SCHEMA = "pianino-fifo-witness-readback-v1"
WITNESS = "baseline-fifo-conflict-v1"


def require(value, message):
    ev.require(value, message)


def validate(witness, receipt, midi, seconds):
    require(isinstance(receipt,dict), "Missing native scope receipt")
    if witness is None:
        return dict(observed=False, reason=receipt.get("reason"), raw_owner_identity_recovered=False)
    scope.keys(witness,("instrument_scope_pairing","drum","program","pitch","first","second"),"FIFO witness")
    require(witness["instrument_scope_pairing"]==WITNESS
            and type(witness["drum"]) is bool, "Unknown FIFO witness")
    require(receipt.get("status")=="refused" and receipt.get("reason")=="midi-pairing-ambiguity"
            and type(receipt.get("source_decisions")) is int and receipt["source_decisions"]==0
            and receipt.get("identity_preserved") is False
            and receipt.get("midi_hex") is None and receipt.get("lineage")==[],
            "Witness must bind an early baseline refusal")
    drum=witness["drum"]
    program=scope.integer(witness["program"],0,127,"program")
    pitch=scope.integer(witness["pitch"],0,127,"pitch")
    require(not drum or program==0,"Invalid drum program")
    parsed=ev.inspect_native_smf(midi,seconds)
    final_tick=parsed["end_tick"]
    def interval(row):
        require(isinstance(row,list) and len(row)==3,"Invalid witness interval")
        begin=scope.integer(row[0],0,final_tick-1,"attack tick")
        end=scope.integer(row[1],begin+1,final_tick,"release tick")
        velocity=scope.integer(row[2],1,127,"velocity")
        return begin,end,velocity
    a,b=interval(witness["first"]),interval(witness["second"])
    require((a[0],a[2]) < (b[0],b[2]) and a[1]>b[1],
            "Witness is not a contradictory FIFO ordering")
    notes=[n for n in parsed["notes"] if (n["drum"],n["program"],n["pitch"])==(drum,program,pitch)]
    attacks=Counter((round(n["on"]*9600),n["velocity"]) for n in notes)
    releases=Counter(round(n["off"]*9600) for n in notes)
    need_on=Counter((r[0],r[2]) for r in (a,b))
    need_off=Counter(r[1] for r in (a,b))
    require(all(attacks[k]>=v for k,v in need_on.items())
            and all(releases[k]>=v for k,v in need_off.items()),
            "Witness attack/release multiplicity absent from actual MIDI")
    return dict(observed=True,witness=witness,serialized_group_notes=len(notes),
                source_midi_sha256=hashlib.sha256(midi).hexdigest(),
                attack_and_release_multisets_verified=True, raw_owner_identity_recovered=False,
                no_timing_repair=True, accepted=False)


def extract(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size<=32*1024*1024,
            "Missing/oversized native log")
    rows=[]
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            if line.startswith("{"):
                row=scope.parse_json(line)
                if isinstance(row,dict) and "instrument_scope_pairing" in row:
                    rows.append(row)
    require(len(rows)<=1,"Duplicate baseline FIFO witness")
    return rows[0] if rows else None


def inspect(evidence):
    report=scope.read_json(evidence / "instrument-scope-recorded-evaluation.json")
    require(report.get("measurement_complete") is True and report.get("requested_cases")==5
            and report.get("measured_cases")==5 and len(report.get("results",[]))==5,
            "Require complete fixed five-case measurement")
    from dettato_instrument_scope_recorded import COHORT
    require([r.get("case") for r in report["results"]]==list(COHORT),"Wrong cohort")
    output=[]
    for r in report["results"]:
        name=r["case"]
        label=name+".instrument-scope"
        log=evidence / (label+".stderr.txt")
        path=evidence / (label+".baseline.mid")
        require(path.is_file() and not path.is_symlink() and path.stat().st_size<=16*1024*1024,
                "Missing baseline MIDI")
        midi=path.read_bytes()
        require(hashlib.sha256(midi).hexdigest()==r["baseline_midi_sha256"],"Changed baseline MIDI")
        receipt=scope.scope_receipt(log)
        require(receipt.get("status")==r["scope"]["status"] and receipt.get("reason")==r["scope"]["reason"],
                "Raw and reported scope differ")
        result=validate(extract(log),receipt,midi,r["source_frames"]/r["source_rate"])
        output.append(dict(case=name,**result))
    return dict(schema=SCHEMA,measurement_sha256=ev.digest(evidence / "instrument-scope-recorded-evaluation.json"),
                cases=output,observed_witnesses=sum(r["observed"] for r in output),
                original_inference_repeated=False,raw_owner_identity_recovered=False,accepted=False)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--evidence",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    args=p.parse_args()
    ev.write_json(args.output,inspect(args.evidence))
    print("FIFO_WITNESS_READBACK_COMPLETE",flush=True)
