#!/usr/bin/env python3
"""Localize actual whole-source GM failures against identical context PCM.

Use only pre-frozen MusicNet fragments and previously measured actual MIDI.
No source-wide re-inference: original whole-source mapping is retained as
previous evidence. Two native and two upstream-context processes per track.
No parameter changes, correction, or production promotion.
"""
import argparse
from collections import Counter
import json
import os
import sys
from pathlib import Path
import wave

import dettato_eval as ev
import dettato_context_parity as parity
import dettato_musicnet_expanded as expanded
import dettato_instrument_scope as scope
from dettato_musicnet_verified import bounded_read

CASES={
    "1819":("musicnet-1819-28126-910813","musicnet-1819-1834974-2742238"),
    "2106":("musicnet-2106-9694-893406","musicnet-2106-893917-1781725"),
}
EXPECTED={"1819":(True,False),"2106":(False,True)}
SCHEMA="pianino-real-context-localization-v1"
require=ev.require


def align_scope(prior,local):
    require(len(prior)==len(local),"Prior/native row count differs")
    counts=Counter()
    rows=[]
    for old,new in zip(prior,local):
        require(all(old[k]==new[k] for k in ("on","pitch","segment","native_program")),
                "Old whole-source mapping is not bound to actual native note")
        native,full,context=(old["native_program"],old["full_program"],new["context_program"])
        if full is None:
            state="unmatched-whole-source"
        elif context is None:
            state="unmatched-context"
        elif full==native:
            state="matches-both" if context==native else "matches-full-only"
        else:
            state="full-disagreement-reproduced-by-context" if context==native else "matches-neither"
        counts[state]+=1
        rows.append(dict(on=old["on"],pitch=old["pitch"],segment=old["segment"],
                         native=native,whole_source=full,same_context=context,state=state))
    return dict(states=dict(counts),rows=rows,whole_source_mapping_previous=True,
                mapping="existing-greedy-onset-matching",whole_source_inference_repeated=False,
                context_release_stitch_verified=False,automatic_program_relabeling=False)


def run(root,work,host,source,prior_folder,full,track):
    stage,cases=expanded.check_stage(root,work,full)
    require([r["track"] for r in stage["records"]]==[track],"Unexpected stage recording")
    evidence=work/"evidence"
    previous,previous_sha=bounded_read(prior_folder/"long-evaluation.json")
    old_measure,measurement_sha=bounded_read(prior_folder/"expanded-measurement.json")
    require(previous["schema"]=="pianino-dettato-long-evaluation-v1"
            and previous["model_lock_sha256"]==ev.LOCK and previous["original_source_commit"]==ev.SOURCE
            and old_measure["schema"]=="pianino-musicnet-expanded-measurement-v1"
            and old_measure["evaluation_sha256"]==previous_sha
            and old_measure["stage"]==stage and old_measure["measurement_complete"] is True
            and old_measure["heldout_confirmed"] is False,"Wrong prior measured shard")
    lookup={r["case"]:r for r in previous["results"]}
    measured={r["id"]:r for r in old_measure["rows"]}
    require(list(lookup)==list(measured)==[c["id"] for c in cases],"Changed prior case order")
    by_id={c["id"]:c for c in cases}
    model_before=ev.verify_models(work/"models")
    host_sha=ev.digest(host)
    config=ev.read_json(work/"models"/"dettato-grouper"/"config.json")["decode"]
    results=[]
    for name,expected in zip(CASES[track],EXPECTED[track]):
        case=by_id[name]
        original=lookup[name]
        proof=measured[name]
        prior_midi=prior_folder/(name+".long.mid")
        require(original["measured"] is True and original["diagnostic_parity_pass"] is expected
                and proof["diagnostic_parity_pass"] is expected
                and original["midi_sha256"]==proof["native_midi_sha256"]==ev.digest(prior_midi)
                and original["source_sha256"]==case["source_sha256"]==proof["source_sha256"],
                "Prior exact source/MIDI/gate differs")
        wav=work/"corpus"/case["file"]
        midi=evidence/(name+".context-native.mid")
        env=scope.clean_environment(os.environ)
        env["PIANINO_DETTATO_CONTEXT_TRACE"]="1"
        label=name+".context-native"
        nr,stdout=ev.measured([host,"--dettato-native-instrument-study",work/"models",wav,midi],
                              evidence,label,1200,env)
        scope.process_succeeded(nr,name)
        require(ev.digest(midi)==original["midi_sha256"],"Observed native MIDI changed from ordinary prior run")
        status=json.loads(stdout.strip())
        notes=ev.inspect_native_smf(midi.read_bytes(),case["seconds"])["notes"]
        require(status["status"]=="completed" and status["notes"]==len(notes),"Wrong native status")
        with wave.open(str(wav),"rb") as f:
            rate,frames=f.getframerate(),f.getnframes()
        log=evidence/(label+".stderr.txt")
        diagnostic=ev.native_diagnostics(log)
        ev.validate_source_geometry(diagnostic,frames,rate,len(notes))
        lines=log.read_text(encoding="utf-8").splitlines()
        parts=ev.instrument_partitions(lines,diagnostic)
        naming=ev.instrument_naming(lines,parts)
        components=ev.instrument_components(lines,naming)
        study=dict(partition_stage_counts=parts,pre_merge_naming=naming,posterior_components=components)
        cr,_=ev.measured([sys.executable,Path(ev.__file__).resolve(),"reference-context-child",
                           "--work",work,"--source",source,"--case",name,"--observe-context-grouper"],
                          evidence,name+".context-upstream",1200,scope.clean_environment(os.environ))
        scope.process_succeeded(cr,name)
        reference=ev.read_json(evidence/(name+".reference-contexts.json"))
        ctx=parity.compare_context_reference(lines,diagnostic,study,reference,case["source_sha256"],
                                              frames,rate,ev.SOURCE,host_sha,config)
        local=ev.program_scope_report(notes,[],reference["contexts"],frames,rate)
        previous_map=original["program_scope"]["notes"]
        scope_result=align_scope(previous_map,local["notes"])
        result=dict(id=name,prior_strict_parity=expected,prior_pitch_parity=original["parity_pitch"],
                    prior_program_parity=original["parity_program"],
                    prior_midi_sha256=original["midi_sha256"],native_process=nr,context_process=cr,
                    native_midi_exact=True,context_pre_writer=ctx,scope=scope_result)
        results.append(result)
        print("REAL_CONTEXT_LOCALIZED",json.dumps(dict(id=name,states=scope_result["states"],
              contexts=[dict(segment=x["segment_info"],native_rows=x["native_rows"],
                             upstream_rows=x["upstream_rows"],partial=x.get("paired_subset"),
                             complete=x.get("input_note_pairing_complete"),
                             first=x.get("first_observed_bit_difference")) for x in ctx["contexts"]],
              prior_strict_parity=expected),allow_nan=False),flush=True)
    require(ev.verify_models(work/"models")==model_before and ev.digest(host)==host_sha,"Model or host changed")
    expanded.check_stage(root,work,full)
    require(ev.digest(prior_folder/"long-evaluation.json")==previous_sha and
            ev.digest(prior_folder/"expanded-measurement.json")==measurement_sha,"Prior evidence changed")
    ev.write_json(evidence/"real-context-localization.json",dict(schema=SCHEMA,track=track,results=results,
                  prior_evaluation_sha256=previous_sha,prior_measurement_sha256=measurement_sha,
                  model_lock_sha256=ev.LOCK,native_sha256=host_sha,source_commit=ev.SOURCE,
                  complete=True,production_default_changed=False,release_accepted=False))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("root","work","host","source","prior-folder","full"):
        p.add_argument("--"+name,type=Path,required=True)
    p.add_argument("--track",choices=tuple(CASES),required=True)
    a=p.parse_args()
    run(a.root,a.work,a.host,a.source,a.prior_folder,a.full,a.track)
