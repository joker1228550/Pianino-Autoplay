"""Real original-weight A/B of the explicit pitched frontend math candidate.

Reuse the fixed source cohort and strict independent native SMF reader.
Only aggregate metrics and hashes leave the temporary evidence directory.
Never change decoder thresholds, historical MIDI pins or release policy.
"""
import argparse
from collections import defaultdict
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from dettato_build_comparison import environment, measured_host
from dettato_corpus import write_json
from dettato_cross_platform import (FIELDS, REAL_CASE, REAL_SOURCE, SMOKE_MIDI,
                                    SMOKE_SOURCE, midi_fingerprints, valid_sha)
from dettato_eval import LOCK, annotation_comparison, create_corpus, digest, inspect_native_smf, verify_models
from dettato_musicnet_verified import bounded_read
from dettato_policy_audit import KNOWN
from dettato_recording_summary import counts, metrics, read, require
from dettato_frontend_math_review import compare as compare_math
from dettato_cross_os_proof import PRIOR_CORPUS
from dettato_numeric_review import COMMIT

PHASES = ("transcriber", "evidence", "grouper_input")
POLICIES = ("native", "portable")
FIXED = {
    "pitched-smoke": (SMOKE_SOURCE, 16000, 24000, SMOKE_MIDI),
    REAL_CASE: (REAL_SOURCE, 44100, 1238528, KNOWN[REAL_SOURCE][0]),
}
WINDOWS_REAL = "092a3413e1f08ea1c32d01883f609f9aa655ca7c8059b3f6a32f03d2cf56c4ec"


def validate_trace(row, frames, rate):
    total = (frames+16*rate-1)//(16*rate)
    require(type(row["segments"]) is int and row["segments"]==total
            and type(row["notes"]) is int and 0<row["notes"]<=200000,
            "Invalid trace geometry")
    trace=row["trace"]
    require(isinstance(trace,list) and len(trace)==3*total,"Incomplete context trace")
    for i,batch in enumerate(trace):
        require(set(batch)=={"segment","phase","count","lineage","onsets","offsets","confidence"}
                and batch["segment"]==i//3+1 and batch["phase"]==PHASES[i%3]
                and type(batch["count"]) is int and 0<=batch["count"]<=4096
                and all(valid_sha(batch[k]) for k in ("lineage","onsets","offsets","confidence")),
                "Invalid stage fingerprint")
        if i%3==2:
            require(batch["count"]==trace[i-1]["count"],"Grouper lineage count differs")
    stitch=row["stitched"]
    require(set(stitch)=={"count","lineage","onsets","offsets"}
            and stitch["count"]==row["notes"]
            and all(valid_sha(stitch[k]) for k in ("lineage","onsets","offsets")),
            "Invalid unrounded stitched fingerprint")


def identity_except_offset(a,b):
    return (a["notes"]==b["notes"] and a["end_tick"]==b["end_tick"]
            and a["routing"]==b["routing"] and a["without"]["offset"]==b["without"]["offset"])


def offset_delta(a,b):
    """Sorted offsets within identical non-offset event keys.

    Repeated equal-identity notes are explicitly ambiguous; the sorted
    multiset comparison is not a claim about physical note pairing.
    """
    def groups(clock):
        out=defaultdict(list)
        for n in clock["notes"]:
            key=(round(n["on"]*9600),n["pitch"],n["program"],n["drum"],n["velocity"])
            out[key].append(round(n["off"]*9600))
        return {k:sorted(v) for k,v in out.items()}
    left,right=groups(a),groups(b)
    if set(left)!=set(right) or any(len(v)!=len(right[k]) for k,v in left.items()):
        return None
    delta=[abs(x-y) for k,v in left.items() for x,y in zip(v,right[k])]
    return dict(notes=len(delta),changed_offsets=sum(x!=0 for x in delta),
                max_abs_ticks=max(delta,default=0),sum_abs_ticks=sum(delta),
                ambiguous_identity_groups=sum(len(v)>1 for v in left.values()))


def quality(case,notes):
    truth=case["truth"]
    programs=sorted({(n["drum"],n["program"]) for n in truth+notes})
    return dict(pitch=annotation_comparison(case,notes),
                program=annotation_comparison(case,notes,True),
                per_program=[dict(drum=drum,program=program,metrics=annotation_comparison(
                    dict(case,truth=[n for n in truth if (n["drum"],n["program"])==(drum,program)]),
                    [n for n in notes if (n["drum"],n["program"])==(drum,program)],True))
                    for drum,program in programs])


def quality_nonregression(a,b):
    if [(r["drum"],r["program"]) for r in a["per_program"]]!=[
        (r["drum"],r["program"]) for r in b["per_program"]]:
        return False
    pairs=[(a[k],b[k]) for k in ("pitch","program")]+[
        (x["metrics"],y["metrics"]) for x,y in zip(a["per_program"],b["per_program"])]
    for x,y in pairs:
        if any(y[k]<x[k] for k in ("onset_f1","offset_f1")):
            return False
        for k in ("onset_mae_ms","offset_mae_ms"):
            if x[k] is not None and (y[k] is None or y[k]>x[k]):
                return False
    return True


def validate_metrics(q, reference, predicted):
    c=counts(q,reference)
    require(q["predicted"]==predicted,"Wrong predicted note count")
    m=metrics(c)
    for key in ("precision","recall","onset_f1"):
        require(type(q[key]) in (int,float) and math.isfinite(q[key])
                and math.isclose(q[key],m[key],abs_tol=1e-12,rel_tol=1e-12),"Invalid onset metric")
    require(type(q["offset_f1"]) in (int,float) and 0<=q["offset_f1"]<=q["onset_f1"]+1e-12,
            "Invalid offset score")
    for key in ("onset_mae_ms","offset_mae_ms","velocity_mae"):
        value=q[key]
        require(value is None or type(value) in (int,float) and math.isfinite(value) and value>=0,
                "Invalid error metric")


def validate_quality(q,notes,unknown_velocity):
    truth=q["pitch"]["reference"]
    require(type(truth) is int and 0<truth<=200000,"Invalid annotated source count")
    for key in ("pitch","program"):
        validate_metrics(q[key],truth,notes)
    programs=q["per_program"]
    require(isinstance(programs,list) and 1<=len(programs)<=129,"Invalid instrument scores")
    keys=[(r["drum"],r["program"]) for r in programs]
    require(keys==sorted(set(keys))
            and all(type(d) is bool and type(p) is int and 0<=p<128 for d,p in keys),
            "Invalid instrument identity")
    rows=[r["metrics"] for r in programs]
    for row in rows:
        validate_metrics(row,row["reference"],row["predicted"])
    require(sum(r["reference"] for r in rows)==truth
            and sum(r["predicted"] for r in rows)==notes
            and sum(r["matched"] for r in rows)==q["program"]["matched"],
            "Instrument totals differ")
    if unknown_velocity:
        require(all(r["velocity_mae"] is None for r in [q["pitch"],q["program"]]+rows),
                "Unannotated velocity must remain unknown")


def check_fingerprints(f,notes,frames,rate):
    require(set(f)=={"notes","end_tick","all_events","routing","without","marginal"}
            and f["notes"]==notes and f["end_tick"]==round(frames*9600/rate)
            and valid_sha(f["all_events"]) and valid_sha(f["routing"]),"Invalid event fingerprint")
    for key in ("without","marginal"):
        require(set(f[key])==set(FIELDS) and all(valid_sha(v) for v in f[key].values()),
                "Incomplete event projections")


def decode_host(stdout,case,policy,fixed=FIXED):
    require(len(stdout)<=34*1024*1024,"Oversized native study receipt")
    row=json.loads(stdout)
    _,rate,frames,_=fixed[case["id"]]
    require(row["schema"]=="pianino-dettato-frontend-inference-v1"
            and row["policy"]==policy and row["rate"]==rate and row["frames"]==frames
            and row["dense_kernel"]=="wide"
            and row["checkpoint"] is False and row["writes"] is False and row["activation"] is False,
            "Wrong explicit research host receipt")
    validate_trace(row,frames,rate)
    text=row.pop("midi_hex")
    require(isinstance(text,str) and len(text)<=32*1024*1024 and len(text)%2==0
            and re.fullmatch(r"[0-9a-f]+",text),"Invalid local MIDI transport")
    data=bytes.fromhex(text)
    require(hashlib.sha256(data).hexdigest()==row["midi_sha256"],"MIDI receipt mismatch")
    clock=inspect_native_smf(data,frames/rate)
    require(len(clock["notes"])==row["notes"],"MIDI and stitched counts differ")
    row["midi_fingerprints"]=midi_fingerprints(clock)
    row["quality"]=quality(case,clock["notes"])
    return row,clock


def measure_case(host,models,case,wav,evidence,platform):
    source,rate,frames,historical=FIXED[case["id"]]
    require(case["source_sha256"]==source and digest(wav)==source
            and case["rate"]==rate and case["seconds"]==frames/rate,"Wrong fixed source")
    rows={}
    clocks={}
    order=POLICIES if case["id"]=="pitched-smoke" else POLICIES[::-1]
    for policy in order:
        name=case["id"]+"-"+policy
        proc,stdout=measured_host([host,"--"+policy,models,wav],evidence,name,1200,environment())
        require(proc["exit_code"]==0 and proc["timeout"] is False and proc["peak_rss_kib"] is not None,
                "Research inference failed: "+name)
        row,clock=decode_host(stdout,case,policy)
        row["process"]=proc
        rows[policy]=row
        clocks[policy]=clock
        require(digest(wav)==source,"Source changed during inference")
    expected_native=WINDOWS_REAL if platform=="windows" and case["id"]==REAL_CASE else historical
    a,b=rows["native"],rows["portable"]
    result=dict(case=case["id"],source_sha256=source,policies=rows,
                native_reproduced=a["midi_sha256"]==expected_native,
                portable_historical_exact=b["midi_sha256"]==historical,
                identity_except_offset=identity_except_offset(a["midi_fingerprints"],b["midi_fingerprints"]),
                offset_delta=offset_delta(clocks["native"],clocks["portable"]),
                quality_nonregression=quality_nonregression(a["quality"],b["quality"]))
    print("M1_FRONTEND_REAL_CASE",json.dumps({k:v for k,v in result.items() if k!="policies"},
          allow_nan=False),flush=True)
    return result


def run(host,work,output):
    require(not output.exists(),"Use new evidence path")
    platform="windows" if sys.platform=="win32" else "linux"
    models=work/"models"
    weights=verify_models(models)
    exe=digest(host)
    probe=subprocess.run([str(host),"--capability"],capture_output=True,text=True,timeout=30)
    require(probe.returncode==0 and probe.stdout.strip()==
        "PIANINO_FRONTEND_RESEARCH_V1;dispatch=none;checkpoint=none;writes=none","Wrong research executable")
    corpus,sha=bounded_read(work/"evidence"/"corpus.json")
    require(sha==PRIOR_CORPUS,"Historical MusicNet source proof differs")
    real=[c for c in corpus if c["id"]==REAL_CASE]
    require(len(real)==1,"Missing real control")
    with tempfile.TemporaryDirectory(prefix="pn-frontend-ab-") as name:
        temp=Path(name)
        (temp/"evidence").mkdir()
        smoke=temp/"smoke"
        smoke.mkdir(); (smoke/"evidence").mkdir()
        create_corpus(smoke,"smoke")
        short,_=bounded_read(smoke/"evidence"/"corpus.json")
        require(len(short)==1 and short[0]["id"]=="pitched-smoke","Wrong smoke control")
        result=[measure_case(host,models,c,folder/c["file"],temp/"evidence",platform)
                for c,folder in ((short[0],smoke/"corpus"),(real[0],work/"corpus"))]
    require(verify_models(models)==weights and digest(host)==exe
            and digest(work/"evidence"/"corpus.json")==sha,"Research inputs changed")
    write_json(output,dict(schema="pianino-dettato-frontend-inference-study-v1",
                platform=platform,host_sha256=exe,model_lock_sha256=LOCK,
                corpus_sha256=sha,complete=True,results=result,raw_midi_retained=False,
                production_dispatch_changed=False,promoted=False,release_accepted=False))


def checked(report,platform):
    require(report["schema"]=="pianino-dettato-frontend-inference-study-v1"
            and report["platform"]==platform and valid_sha(report["host_sha256"])
            and report["model_lock_sha256"]==LOCK and report["corpus_sha256"]==PRIOR_CORPUS
            and report["complete"] is True and report["raw_midi_retained"] is False
            and all(report[k] is False for k in ("production_dispatch_changed","promoted","release_accepted")),
            "Wrong original-weight candidate receipt")
    rows=report["results"]
    require(isinstance(rows,list) and len(rows)==2 and {r["case"] for r in rows}==set(FIXED),
            "Incomplete fixed inference cohort")
    for r in rows:
        source,rate,frames,historical=FIXED[r["case"]]
        require(r["source_sha256"]==source and set(r["policies"])==set(POLICIES),"Wrong source or policy")
        for key,row in r["policies"].items():
            require(row["schema"]=="pianino-dettato-frontend-inference-v1"
                    and row["policy"]==key and row["frames"]==frames and row["rate"]==rate
                    and row["dense_kernel"]=="wide" and valid_sha(row["midi_sha256"])
                    and all(row[k] is False for k in ("checkpoint","writes","activation"))
                    and "midi_hex" not in row,"Malformed native receipt")
            validate_trace(row,frames,rate)
            check_fingerprints(row["midi_fingerprints"],row["notes"],frames,rate)
            validate_quality(row["quality"],row["notes"],r["case"]==REAL_CASE)
            proc=row["process"]
            require(proc["exit_code"]==0 and proc["timeout"] is False
                    and type(proc["wall_seconds"]) in (int,float) and math.isfinite(proc["wall_seconds"])
                    and proc["wall_seconds"]>0 and type(proc["peak_rss_kib"]) is int
                    and proc["peak_rss_kib"]>0,"Invalid process measurement")
        a,b=(r["policies"][key] for key in POLICIES)
        expected_native=WINDOWS_REAL if platform=="windows" and r["case"]==REAL_CASE else historical
        identity=identity_except_offset(a["midi_fingerprints"],b["midi_fingerprints"])
        require(r["native_reproduced"] is (a["midi_sha256"]==expected_native)
                and r["portable_historical_exact"] is (b["midi_sha256"]==historical)
                and r["identity_except_offset"] is identity
                and r["quality_nonregression"] is quality_nonregression(a["quality"],b["quality"]),
                "Inconsistent acceptance decision")
        if a["midi_sha256"]==b["midi_sha256"]:
            require(a["midi_fingerprints"]==b["midi_fingerprints"],"Identical MIDI has different projections")
        delta=r["offset_delta"]
        if identity:
            require(isinstance(delta,dict) and delta["notes"]==a["notes"]
                    and all(type(x) is int and x>=0 for x in delta.values())
                    and 0<=delta["changed_offsets"]<=delta["notes"]
                    and delta["max_abs_ticks"]<=delta["sum_abs_ticks"]
                    and delta["sum_abs_ticks"]<=delta["changed_offsets"]*delta["max_abs_ticks"]
                    and (delta["changed_offsets"]==0)==(delta["sum_abs_ticks"]==0),
                    "Invalid release-difference aggregate")
    return {r["case"]:r for r in rows}


def review(linux,windows,math_l,math_w):
    left,right=checked(linux,"linux"),checked(windows,"windows")
    math_report=compare_math(math_l,math_w)
    cases=[]
    for name in sorted(left):
        a,b=left[name],right[name]
        x,y=(r["policies"]["portable"] for r in (a,b))
        trace=[]
        for l,w in zip(x["trace"],y["trace"]):
            trace.append(dict(segment=l["segment"],phase=l["phase"],
                differing=[k for k in ("count","lineage","onsets","offsets","confidence") if l[k]!=w[k]]))
        cases.append(dict(case=name,source_sha256=a["source_sha256"],
            native_reproduced_both=a["native_reproduced"] and b["native_reproduced"],
            candidate_historical_both=a["portable_historical_exact"] and b["portable_historical_exact"],
            candidate_cross_os_exact=x["midi_sha256"]==y["midi_sha256"],
            identity_except_offset_both=a["identity_except_offset"] and b["identity_except_offset"],
            quality_nonregression_both=a["quality_nonregression"] and b["quality_nonregression"],
            candidate_cross_os_trace=trace,
            candidate_cross_os_stitched_differences=[k for k in x["stitched"] if x["stitched"][k]!=y["stitched"][k]],
            linux_offset_delta=a["offset_delta"],windows_offset_delta=b["offset_delta"]))
    numeric_exact="all_portable" in math_report["candidate_cross_os_exact"]
    eligible=numeric_exact and all(all(r[k] for k in ("native_reproduced_both",
        "candidate_historical_both","candidate_cross_os_exact","identity_except_offset_both",
        "quality_nonregression_both")) for r in cases)
    return dict(schema="pianino-dettato-frontend-inference-review-v1",cases=cases,
                numeric_candidate_exact=numeric_exact,
                candidate_for_further_validation=eligible,
                root_cause_proven=False,heldout_confirmed=False,full_T18_accepted=False,
                automatic_dispatch_changed=False,promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="action",required=True)
    r=sub.add_parser("run")
    for name in ("host","work","output"):
        r.add_argument("--"+name,type=Path,required=True)
    c=sub.add_parser("review")
    for name in ("linux","windows","output"):
        c.add_argument("--"+name,type=Path,required=True)
    c.add_argument("--commit",required=True)
    a=p.parse_args()
    if a.action=="run":
        run(a.host.resolve(strict=True),a.work.resolve(strict=True),a.output)
    else:
        require(COMMIT.fullmatch(a.commit),"Invalid commit")
        for folder in (a.linux,a.windows):
            require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip()==a.commit,
                    "Different exact source commits")
        proof_l,proof_w=(read(folder/"source-proof.json") for folder in (a.linux,a.windows))
        require(proof_l==proof_w and proof_l["corpus_json_sha256"]==PRIOR_CORPUS
                and proof_l["all_proof_fields_equal"] is True,"Different verified source proofs")
        result=review(read(a.linux/"inference.json"),read(a.windows/"inference.json"),
                      read(a.linux/"math.json"),read(a.windows/"math.json"))
        result["commit"]=a.commit
        write_json(a.output,result)
        print("M1_FRONTEND_REAL_REVIEW",json.dumps(result,allow_nan=False),flush=True)


if __name__=="__main__":
    main()
