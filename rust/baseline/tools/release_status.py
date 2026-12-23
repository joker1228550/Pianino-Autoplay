#!/usr/bin/env python3
"""Exact release-matrix coverage, not an estimated percentage or permission to publish."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT=Path(__file__).resolve().parents[3]
MATRIX="rust/progress/ACCEPTANCE_RU.md"
SPEC="RUST_MIGRATION_3.18.7_RU.md"
MAIN=tuple(f"T{i:02d}" for i in range(1,44))
P09=tuple(f"T43.{i:02d}" for i in range(1,47))
STATES={"Частично":"partial","Частично, не принят":"partial","Открыт":"open",
        "Снят":"removed","Принят":"accepted"}
SCHEMA="pianino.release-readiness.v1"
FINAL_CONDITIONS=20


def require(condition,message):
    if not condition:
        raise ValueError(message)


def rows(matrix):
    result={}
    for line in matrix.splitlines():
        match=re.match(r"^\| (T\d{2}(?:\.\d{2})?) \| (.*?) \| (.*?) \| (.+)$",line)
        if not match:
            continue
        ident,title,status,evidence=match.groups()
        require(ident not in result,"Duplicate matrix row "+ident)
        require(status in STATES and title and evidence.strip(" |"),"Invalid matrix row "+ident)
        result[ident]=dict(id=ident,title=title,status=STATES[status])
    require(tuple(result)==MAIN+P09,"Missing, unknown or reordered acceptance rows")
    require([r["id"] for r in result.values() if r["status"]=="removed"]==["T31"],
            "Only owner-approved T31 may be removed")
    return result


def checklist(spec):
    start="### 19.2. Чек-лист одной финальной поставки"
    end="### 19.3."
    require(spec.count(start)==1,"Missing or duplicate final checklist")
    body=spec.split(start,1)[1]
    require(end in body,"Missing checklist end")
    body=body.split(end,1)[0]
    result=[]
    for line in body.splitlines():
        if not line.startswith("- ["):
            continue
        m=re.fullmatch(r"- \[([ xX])\] (.+)",line)
        require(m is not None,"Malformed final checklist item")
        result.append(dict(number=len(result)+1,checked=m[1].lower()=="x",title=m[2]))
    require(len(result)==FINAL_CONDITIONS,"Unexpected number of final release conditions")
    require(len({row["title"] for row in result})==FINAL_CONDITIONS,"Duplicate final release condition")
    return result


def summarize(matrix,spec):
    r=rows(matrix)
    checks=checklist(spec)
    main=[r[i] for i in MAIN if i!="T31"]
    p09=[r[i] for i in P09]
    count=lambda values:dict((k,sum(v["status"]==k for v in values))
                              for k in ("accepted","partial","open"))
    m,p=count(main),count(p09)
    require(r["T43"]["status"]!="accepted" or p["accepted"]==46,
            "T43 parent accepted before all mandatory scenarios")
    accepted=sum(c["checked"] for c in checks)
    complete=m["accepted"]==42 and p["accepted"]==46 and accepted==FINAL_CONDITIONS
    return dict(schema=SCHEMA,main_rows=43,active_routes=42,removed=["T31"],
                routes=m,p09_scenarios=46,p09=p,final_conditions=FINAL_CONDITIONS,
                checked_final_conditions=accepted,unchecked_final_conditions=FINAL_CONDITIONS-accepted,
                routes_without_full_acceptance=[x for x in main if x["status"]!="accepted"],
                p09_open=[x for x in p09 if x["status"]=="open"],
                p09_without_full_acceptance=[x for x in p09 if x["status"]!="accepted"],
                final_checklist=checks,documentation_complete=complete,
                actual_candidate_acceptance_verified=False,publication_authorized=False,
                engineering_completion_percent=None)


def from_checkout(root=ROOT):
    root=Path(root)
    raw={name:(root/name).read_bytes() for name in (MATRIX,SPEC)}
    result=summarize(raw[MATRIX].decode("utf-8"),raw[SPEC].decode("utf-8"))
    result["inputs"]={name:hashlib.sha256(data).hexdigest() for name,data in raw.items()}
    result["commit"]=subprocess.check_output(["git","rev-parse","HEAD"],cwd=root,text=True).strip()
    require(re.fullmatch(r"[0-9a-f]{40}",result["commit"]) is not None,"Invalid source commit")
    for name,data in raw.items():
        require(subprocess.check_output(["git","show",f"{result['commit']}:{name}"],cwd=root)==data,
                "Uncommitted acceptance source "+name)
    return result


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output",type=Path)
    args=parser.parse_args()
    report=from_checkout()
    raw=json.dumps(report,ensure_ascii=False,indent=2,allow_nan=False)+"\n"
    if args.output:
        with args.output.open("x",encoding="utf-8",newline="\n") as out:
            out.write(raw)
    print(raw,end="")
