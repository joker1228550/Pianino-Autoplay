"""Compare historical-log candidates and actual tuning-plan boundaries.

A primitive or padded-input result is not a neural/MIDI acceptance gate.
Keep every candidate separate and preserve the old native controls.
"""
import argparse
import hashlib
import json
from pathlib import Path

from dettato_corpus import write_json
from dettato_cross_platform import valid_sha
from dettato_numeric_review import COMMIT
from dettato_recording_summary import read, require
from dettato_tuning_review import checked as checked_tuning

LOG_POLICIES = ("split", "fused", "wide")
LOG_CASES = ((16000,32000,32000),(44100,44100,16000))
TUNING_CASES = ((16000,32000,433),(44100,88200,448))
PLAN_CHAINS = (
    ("interpolation", ("grid","tap_indices","tap_fractions","tap_weights")),
    ("fft", ("fft_roots","window")),
)
PLAN_KEYS = {key for _,chain in PLAN_CHAINS for key in chain}
STAGES = ("first_complex","spectra","salience","peak_indices","peak_values",
          "vectors","accumulator","result")
POLICIES = ("native","portable")


def scope(row,schema):
    require(row["schema"]==schema
            and all(row[k] is False for k in ("inference","promoted","release_accepted")),
            "Wrong arithmetic receipt scope")


def log_values(row,count):
    require(type(row["values"]) is int and row["values"]==count
            and valid_sha(row["native"]),"Wrong fixed log vector")
    for name in LOG_POLICIES:
        p=row[name]
        require(set(p)=={"sha256","changed","max_ulp"} and valid_sha(p["sha256"])
                and type(p["changed"]) is int and 0<=p["changed"]<=count
                and type(p["max_ulp"]) is int and 0<=p["max_ulp"]<=0xffffffff
                and (p["changed"]==0)==(p["sha256"]==row["native"])
                and (p["changed"]==0)==(p["max_ulp"]==0),
                "Contradictory log candidate difference")


def checked_log(report):
    scope(report,"pianino-dettato-log-compat-v1")
    primitive=report["primitive"]
    require(valid_sha(primitive["input"]),"Invalid primitive operands")
    log_values(primitive,131072)
    cases=report["cases"]
    require(isinstance(cases,list) and len(cases)==len(LOG_CASES),"Incomplete padded cohort")
    for row,(rate,frames,mono) in zip(cases,LOG_CASES):
        require((row["rate"],row["frames"],row["mono_frames"])==(rate,frames,mono)
                and valid_sha(row["source"]) and valid_sha(row["mono"]),"Wrong log source")
        if rate==16000:
            require(row["source"]==row["mono"],"Equal rate changed input")
        starts=list(range(0,mono+64000,32000))
        require(isinstance(row["windows"],list) and
                [r["start"] for r in row["windows"]]==starts,"Wrong actual padded window schedule")
        for w in row["windows"]:
            require(valid_sha(w["padded_pcm"]) and valid_sha(w["power"]),"Invalid padded window")
            log_values(w,9*800*288)
    return report


def compare_logs(linux,windows):
    a,b=checked_log(linux),checked_log(windows)
    require(a["primitive"]["input"]==b["primitive"]["input"],"Different log operands")
    def compare_pair(x,y):
        return {k:dict(cross_os_exact=x[k]["sha256"]==y[k]["sha256"],
                       linux_native_exact=x[k]["changed"]==0,
                       windows_native_exact=y[k]["changed"]==0,
                       linux_changed=x[k]["changed"],windows_changed=y[k]["changed"],
                       linux_max_ulp=x[k]["max_ulp"],windows_max_ulp=y[k]["max_ulp"])
                for k in LOG_POLICIES}
    primitive=compare_pair(a["primitive"],b["primitive"])
    rows=[]
    for l,w in zip(a["cases"],b["cases"]):
        require(l["source"]==w["source"] and l["mono"]==w["mono"],
                "Different fixed source or mono input")
        windows=[]
        for x,y in zip(l["windows"],w["windows"]):
            require(x["padded_pcm"]==y["padded_pcm"],"Padded PCM differs")
            windows.append(dict(start=x["start"],power_exact=x["power"]==y["power"],
                native_log_exact=x["native"]==y["native"],policies=compare_pair(x,y)))
        rows.append(dict(rate=l["rate"],frames=l["frames"],windows=windows))
    eligible=[k for k in ("split","fused") if
        primitive[k]["cross_os_exact"] and primitive[k]["linux_native_exact"]
        and all(w["power_exact"] and w["policies"][k]["cross_os_exact"]
                and w["policies"][k]["linux_native_exact"] for r in rows for w in r["windows"])]
    return dict(primitive=primitive,cases=rows,
                candidates_matching_linux_native_and_cross_os=eligible,
                historical_midi_verified=False)


def digest_fields(row,keys):
    require(set(row)==set(keys) and all(valid_sha(v) for v in row.values()),
            "Incomplete numeric stage fingerprints")


def checked_boundaries(report,study):
    scope(report,"pianino-dettato-tuning-boundaries-v1")
    require(report["replay_exact"] is True and report["repeatable"] is True,
            "Unverified tuning replay")
    plans=report["plans"]
    require(set(plans)==set(POLICIES),"Incomplete plan policies")
    for p in plans.values():
        digest_fields(p,PLAN_KEYS)
    fixed=checked_tuning(study)
    rows=report["cases"]
    require(isinstance(rows,list) and len(rows)==len(TUNING_CASES),"Incomplete active tuning cohort")
    for r,(rate,frames,hz),s in zip(rows,TUNING_CASES,fixed):
        require((r["rate"],r["frames"],r["frequency"])==(rate,frames,hz)
                and r["source"]==s["source_pcm"] and r["mono"]==s["mono_pcm"]
                and valid_sha(r["fixed_ratio_pcm"]),"Wrong active tuning input")
        for policy in POLICIES:
            digest_fields(r[policy],STAGES)
            # Same source and bits as the separately collected estimator,
            # so a diagnostic replay cannot describe a different algorithm.
            data=b"".join(bytes.fromhex(v)[::-1] for v in s[policy]["tuning_bits"])
            require(r[policy]["result"]==hashlib.sha256(data).hexdigest(),
                    "Stage replay does not bind the actual tuning result")
    return report


def differing(a,b,keys):
    return [k for k in keys if a[k]!=b[k]]


def chain(a,b,keys):
    diff=differing(a,b,keys)
    return dict(first_different=diff[0] if diff else None,differing=diff)


def compare_boundaries(linux,windows,study_l,study_w):
    a,b=checked_boundaries(linux,study_l),checked_boundaries(windows,study_w)
    plans={p:{name:chain(a["plans"][p],b["plans"][p],keys)
              for name,keys in PLAN_CHAINS} for p in POLICIES}
    cases=[]
    for x,y in zip(a["cases"],b["cases"]):
        require(x["source"]==y["source"] and x["mono"]==y["mono"],"Different tuning PCM")
        cases.append(dict(rate=x["rate"],frequency=x["frequency"],
            fixed_ratio_pcm_exact=x["fixed_ratio_pcm"]==y["fixed_ratio_pcm"],
            policies={p:chain(x[p],y[p],STAGES) for p in POLICIES}))
    return dict(plans=plans,cases=cases,root_cause_proven=False)


def extract(path,prefix):
    require(path.is_file() and path.stat().st_size<=4*1024*1024,"Invalid diagnostic log")
    rows=[l.split(prefix,1)[1] for l in path.read_text(encoding="utf-8").splitlines() if prefix in l]
    require(len(rows)==1,"Missing or duplicate arithmetic receipt")
    return json.loads(rows[0])


def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="action",required=True)
    c=sub.add_parser("collect")
    for name in ("log","tuning","study","output"):
        c.add_argument("--"+name,type=Path,required=True)
    r=sub.add_parser("compare")
    for name in ("linux","windows","output"):
        r.add_argument("--"+name,type=Path,required=True)
    r.add_argument("--commit",required=True)
    a=p.parse_args()
    if a.action=="collect":
        log=checked_log(extract(a.log,"M1_LOG_COMPAT "))
        tuning=checked_boundaries(extract(a.tuning,"M1_TUNING_BOUNDARIES "),read(a.study))
        result=dict(schema="pianino-dettato-arithmetic-boundaries-v1",log=log,tuning=tuning)
    else:
        require(COMMIT.fullmatch(a.commit),"Invalid expected commit")
        for folder in (a.linux,a.windows):
            require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip()==a.commit,
                    "Arithmetic artifacts have different commits")
        l,w=(read(folder/"dettato-arithmetic-boundaries.json") for folder in (a.linux,a.windows))
        require(l["schema"]==w["schema"]=="pianino-dettato-arithmetic-boundaries-v1",
                "Wrong combined receipt")
        result=dict(schema="pianino-dettato-arithmetic-review-v1",commit=a.commit,
            log=compare_logs(l["log"],w["log"]),
            tuning=compare_boundaries(l["tuning"],w["tuning"],
                read(a.linux/"dettato-tuning-study.json"),read(a.windows/"dettato-tuning-study.json")),
            inference=False,historical_midi_verified=False,production_math_changed=False,
            promoted=False,release_accepted=False)
        print("M1_ARITHMETIC_REVIEW",json.dumps(result,allow_nan=False,separators=(",",":")),flush=True)
    write_json(a.output,result)


if __name__=="__main__":
    main()
