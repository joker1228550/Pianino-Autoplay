"""Review the test-only deterministic f32 frontend arithmetic candidates.

Exact source and linear-power identity are required before comparing
log/PCEN output. A numerical pass is not musical or release acceptance.
"""
import argparse
import json
import math
from pathlib import Path

from dettato_corpus import write_json
from dettato_eval import require
from dettato_cross_platform import valid_sha
from dettato_numeric_review import COMMIT
from dettato_recording_summary import read

PREFIX = "M1_FRONTEND_MATH_STUDY "
POLICIES = ("native","log_only","power_only","all_portable")
CASES = ((16000,32000,32000),(44100,132300,48000))


def checked(r):
    require(r["schema"]=="pianino-dettato-frontend-math-study-v1"
            and r["scope"]=="fixed-clock-unpadded-no-retune"
            and r["repeatable"] is True and r["inference"] is False
            and r["promoted"] is False and r["release_accepted"] is False,
            "Wrong candidate receipt")
    require(isinstance(r["cases"],list) and len(r["cases"])==len(CASES),
            "Incomplete fixed inputs")
    for row,(rate,frames,mono) in zip(r["cases"],CASES):
        require((row["rate"],row["frames"],row["mono_frames"])==(rate,frames,mono)
                and row["values"]==9*(mono//160)*288
                and valid_sha(row["source_pcm"]) and valid_sha(row["mono_pcm"]),
                "Wrong study geometry")
        if rate==16000:
            require(row["source_pcm"]==row["mono_pcm"],"Equal-rate PCM differs")
        p=row["policies"]
        require(set(p)==set(POLICIES),"Missing arithmetic policy")
        for key in POLICIES:
            s=p[key]
            require(set(s)=={"power","log","group","log_changed","group_changed",
                            "log_max_abs","group_max_abs"}
                    and all(valid_sha(s[k]) for k in ("power","log","group"))
                    and s["power"]==p["native"]["power"],"Candidate changed linear power")
            for stage in ("log","group"):
                count,maximum=s[stage+"_changed"],s[stage+"_max_abs"]
                require(type(count) is int and 0<=count<=row["values"]
                        and type(maximum) in (int,float) and math.isfinite(maximum) and maximum>=0
                        and (count==0)==(s[stage]==p["native"][stage])
                        and (count!=0 or maximum==0),"Contradictory difference metric")
                if key=="native":
                    require(count==0,"Native replay differs")
        require(p["power_only"]["log"]==p["native"]["log"]
                and p["all_portable"]["log"]==p["log_only"]["log"],
                "Independent log and denominator study mixed")
    return r


def collect(text):
    matches=[line.split(PREFIX,1)[1] for line in text.splitlines() if PREFIX in line]
    require(len(matches)==1,"Missing or duplicate math study receipt")
    return checked(json.loads(matches[0]))


def compare(linux,windows):
    left,right=checked(linux)["cases"],checked(windows)["cases"]
    rows=[]
    for a,b in zip(left,right):
        require(all(a[k]==b[k] for k in ("source_pcm","mono_pcm","rate","frames","mono_frames","values")),
                "Cross-platform study inputs differ")
        require(a["policies"]["native"]["power"]==b["policies"]["native"]["power"],
                "Linear power differs before the candidate boundary")
        results=[]
        for key in POLICIES:
            x,y=a["policies"][key],b["policies"][key]
            results.append(dict(policy=key,log_exact=x["log"]==y["log"],
                group_exact=x["group"]==y["group"],
                linux_native_exact=x["log_changed"]==x["group_changed"]==0,
                windows_native_exact=y["log_changed"]==y["group_changed"]==0,
                linux_difference={k:x[k] for k in x if k.endswith(("_changed","_abs"))},
                windows_difference={k:y[k] for k in y if k.endswith(("_changed","_abs"))}))
        rows.append(dict(rate=a["rate"],frames=a["frames"],policies=results))
    eligible=[key for key in POLICIES[1:] if all(
        r["log_exact"] and r["group_exact"] for case in rows for r in case["policies"] if r["policy"]==key)]
    return dict(schema="pianino-dettato-frontend-math-review-v1",cases=rows,
                candidate_cross_os_exact=eligible,
                candidate_requires_musical_ab=True,production_dispatch_changed=False,
                inference=False,promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    sub=p.add_subparsers(dest="action",required=True)
    c=sub.add_parser("collect")
    c.add_argument("--log",type=Path,required=True)
    c.add_argument("--output",type=Path,required=True)
    r=sub.add_parser("compare")
    for name in ("linux","windows","output"):
        r.add_argument("--"+name,type=Path,required=True)
    r.add_argument("--commit",required=True)
    a=p.parse_args()
    if a.action=="collect":
        require(a.log.is_file() and a.log.stat().st_size<=1024*1024,"Invalid math study log")
        result=collect(a.log.read_text(encoding="utf-8"))
    else:
        require(COMMIT.fullmatch(a.commit),"Invalid expected commit")
        for folder in (a.linux,a.windows):
            require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip()==a.commit,
                    "Math receipts belong to different commits")
        result=compare(read(a.linux/"dettato-frontend-math.json"),read(a.windows/"dettato-frontend-math.json"))
        result["commit"]=a.commit
        print("M1_FRONTEND_MATH_REVIEW",json.dumps(result,allow_nan=False,separators=(",",":")),flush=True)
    write_json(a.output,result)


if __name__=="__main__":
    main()
