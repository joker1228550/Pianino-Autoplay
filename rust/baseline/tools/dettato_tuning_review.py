"""Review immutable tuning-plan reuse and the test-only portable estimator."""
import argparse
import json
import math
from pathlib import Path

from dettato_corpus import write_json
from dettato_cross_platform import valid_sha, float_bits, compare_frontends
from dettato_numeric_review import COMMIT, checked as checked_numeric, synthetic_report
from dettato_recording_summary import read, require

PREFIX = "M1_TUNING_STUDY "
PRIOR = "6bbb35728df06cb145679a40c0d90bfcfb214ebe"
CASES = (
    ("flat-16k",16000,32000,433,True),
    ("sharp-44100",44100,88200,448,True),
    ("reference-48000",48000,96000,440,False),
    ("silence-16k",16000,32000,0,False),
    ("short-16k",16000,2048,440,False),
)


def checked(report):
    require(report["schema"]=="pianino-dettato-tuning-study-v1"
            and report["repeatable"] is True and report["native_resampler"] is True
            and all(report[k] is False for k in ("inference","promoted","release_accepted")),
            "Wrong tuning study scope")
    plan=report["plan"]
    require(plan["exact"] is True and plan["trials"]==7
            and all(type(plan[k]) is int and plan[k]>0 for k in
                    ("build_median_ns","fresh_median_ns","cached_median_ns")),
            "Invalid immutable plan measurement")
    rows=report["cases"]
    require(isinstance(rows,list) and len(rows)==len(CASES),"Incomplete tuning cohort")
    for r,(name,rate,frames,hz,active) in zip(rows,CASES):
        require((r["id"],r["rate"],r["frames"],r["frequency"],r["active"])
                ==(name,rate,frames,hz,active)
                and type(r["active"]) is bool and valid_sha(r["source_pcm"])
                and valid_sha(r["mono_pcm"]) and r["mono_frames"]==round(frames*16000/rate),
                "Wrong fixed input or resampled clock")
        if rate==16000:
            require(r["source_pcm"]==r["mono_pcm"],"Equal rate changed the input")
        values=[]
        for policy in ("native","portable"):
            t=r[policy]
            require(set(t)=={"tuning_bits","retuned_frames","retuned_pcm"}
                    and isinstance(t["tuning_bits"],list) and len(t["tuning_bits"])==4
                    and valid_sha(t["retuned_pcm"]),"Invalid tuning receipt")
            c,s,shift,ratio=map(float_bits,t["tuning_bits"])
            require(-50<=c<=50 and 0<=s<=1 and .9<=ratio<=1.1
                    and shift==(-c if abs(c)>=10 and s>=.12 else 0)
                    and (ratio!=1)==active
                    and math.isclose(ratio,2**(shift/1200),rel_tol=1e-14)
                    and t["retuned_frames"]==round(r["mono_frames"]*(16000/ratio)/16000),
                    "Invalid tuning decision or source clock")
            if not active:
                require(t["retuned_pcm"]==r["mono_pcm"],"Inactive tuning changed samples")
            if name in ("silence-16k","short-16k"):
                require((c,s,shift,ratio)==(0.,0.,0.,1.),"Invalid empty/short tuning")
            if active:
                require(abs(c-1200*math.log2(hz/440))<2,"Wrong detuning estimate")
            values.append((c,s))
        a,b=values
        for field,value,limit in (("cents_delta",abs(a[0]-b[0]),.001),
                                  ("strength_delta",abs(a[1]-b[1]),.00001)):
            require(type(r[field]) in (float,int) and 0<=r[field]<limit
                    and r[field]==value,"Contradictory tuning difference")
        require(type(r["pcm_max_abs"]) in (float,int) and 0<=r["pcm_max_abs"]<.0001,
                "Invalid PCM comparison")
    return rows


def collect(log):
    lines=[l.split(PREFIX,1)[1] for l in log.splitlines() if PREFIX in l]
    require(len(lines)==1,"Missing or duplicate tuning receipt")
    r=json.loads(lines[0])
    checked(r)
    return r


def compare(linux,windows):
    rows=[]
    for a,b in zip(checked(linux),checked(windows)):
        require(a["source_pcm"]==b["source_pcm"],"Fixed source input differs")
        same=a["mono_pcm"]==b["mono_pcm"]
        policies={}
        for key in ("native","portable"):
            x,y=a[key],b[key]
            policies[key]=dict(tuning_exact=same and x["tuning_bits"]==y["tuning_bits"],
                retuned_exact=same and x["retuned_pcm"]==y["retuned_pcm"]
                    and x["retuned_frames"]==y["retuned_frames"])
        rows.append(dict(id=a["id"],active=a["active"],mono_exact=same,policies=policies))
    return dict(schema="pianino-dettato-tuning-review-v1",cases=rows,
                portable_all_exact=all(all(r["policies"]["portable"].values()) for r in rows),
                plan_measurements={k:dict(v["plan"],speedup=v["plan"]["fresh_median_ns"]/
                    v["plan"]["cached_median_ns"]) for k,v in (("linux",linux),("windows",windows))},
                native_resampler=True,production_math_changed=False,
                historical_midi_verified=False,inference=False,promoted=False,release_accepted=False)


def historical(current,prior):
    a,b=checked_numeric(current),checked_numeric(prior)
    require(set(a)==set(b),"Different historical numeric schema")
    return sorted(k for k in a if a[k]!=b[k])


def historical_frontend(current,prior):
    a,b=synthetic_report(current),synthetic_report(prior)
    return [dict(rate=rate,frames=frames,**compare_frontends(a[rate,frames],b[rate,frames]))
            for rate,frames in sorted(a)]


def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="action",required=True)
    c=sub.add_parser("collect")
    c.add_argument("--log",type=Path,required=True)
    c.add_argument("--output",type=Path,required=True)
    r=sub.add_parser("compare")
    for name in ("linux","windows","prior-linux","prior-windows","output"):
        r.add_argument("--"+name,type=Path,required=True)
    r.add_argument("--commit",required=True)
    a=p.parse_args()
    if a.action=="collect":
        require(a.log.is_file() and a.log.stat().st_size<=1024*1024,"Invalid tuning log")
        write_json(a.output,collect(a.log.read_text(encoding="utf-8")))
        return
    require(COMMIT.fullmatch(a.commit),"Invalid expected commit")
    for folder,commit in ((a.linux,a.commit),(a.windows,a.commit),
                          (a.prior_linux,PRIOR),(a.prior_windows,PRIOR)):
        require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip()==commit,
                "Wrong exact numeric control commit")
    result=compare(read(a.linux/"dettato-tuning-study.json"),read(a.windows/"dettato-tuning-study.json"))
    result["native_regression"]={}
    for platform,current,prior in (("linux",a.linux,a.prior_linux),("windows",a.windows,a.prior_windows)):
        diff=historical(read(current/"dettato-numeric-components.json"),
                        read(prior/"dettato-numeric-components.json"))
        frontend=historical_frontend(read(current/"dettato-frontend-synthetic.json"),
                                     read(prior/"dettato-frontend-synthetic.json"))
        result["native_regression"][platform]=dict(changed_components=diff,frontend=frontend,
            exact=not diff and all(r["exact"] for r in frontend))
    result["native_historical_controls_exact"]=all(r["exact"] for r in result["native_regression"].values())
    result["commit"]=a.commit
    result["prior_commit"]=PRIOR
    write_json(a.output,result)
    print("M1_TUNING_REVIEW",json.dumps(result,allow_nan=False,separators=(",",":")),flush=True)
    require(result["native_historical_controls_exact"],"Native historical numeric controls changed")


if __name__=="__main__":
    main()
