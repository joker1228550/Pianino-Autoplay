"""Reproduce stage J without running any archive, model, user program or Windows API."""
from copy import deepcopy
import hashlib
import json
from pathlib import Path
from skill_replay import stats, check

ROOT=Path(__file__).resolve().parents[2]
EVIDENCE=ROOT/"rust/progress/Studio-3187-20261216-J.json"
PINS={"k":[49747626907,"d515793dec507c78ac0029fb93f406bd2525f505"],"t":[49743942379,"052bfdc62233c0a3f3a8343ab7f0f4242996d461"],"u":[49745127370,"3b8fbc2b60b68a407bb864e03cacf3c1a0f6e1b0"],"m":[49745419264,"acb774891c8b60191fb931e7146c295ddaf2b34c"],"l":[49746021440,"5242115ecc47b180e932538c78c8125be2fe9e35"],"r":[49745949973,"5e7bfdb26ce2104a1c0bb4bb69dc24886ff4b3e5"],"f":[49745528724,"a620ac28457edf863bb982326184d539658136af"]}
BUILD="dd0df5669e8d311122fee3d10b12f2aa64180fff"
ZIP="3e236598d5e25bd64905c8ffe6cfba80ea66b33050d1a641db716b0c29ca7ca8"


def overlaps(a,b):
    return max(0,min(a[1],b[1])-max(a[0],b[0]))


def spans(values):
    check(all(type(a) is int and type(b) is int and 0<a<b for a,b in values)
          and all(x[1]<=y[0] for x,y in zip(values,values[1:])),"invalid operation clock")


def scope(doc):
    for k,row in doc.items():
        check([row["run"],row["source"]]==PINS[k] and
              row["release_accepted"] is row["hardware_verified"] is False,"scope")
        if k in ("m","l","r","f"):
            env=row["environment"]
            check(int(env["run"])==row["run"] and env["workflow_commit"]==row["source"]
                  and env["candidate_sha256"]==ZIP and env["physical_playback_verified"] is
                  env["full_T24_accepted"] is env["full_T34_accepted"] is False,"wrong binary")
    check(doc["m"]["inputs"]==doc["l"]["inputs"]==doc["r"]["inputs"]==doc["f"]["inputs"] and doc["m"]["inputs"][3]==
          hashlib.sha256((ROOT/"rust/fixtures/p06-transcribed.mid").read_bytes()).hexdigest(),
          "unmatched input")
    check(set(doc)==set(PINS),"incomplete evidence")
    digests=[
        "88bdd21a7fc51b019fcadb9348b5cbfcca81288e02b9b13917df317b95cb3d3d",
        "38afc1ad3a17745a980e7c5d6a7d93c84ab57a95affc388b4fcceb646f8d39db",
        ZIP,
    ]
    signatures=[f"INTERNAL_SIGNATURE_PASS sequence={i} digest={digest} refusals=15 ephemeral-key"
                for i,digest in enumerate(digests,1)]
    for label in ("u","k"):
        trial=doc[label]
        check([line for line in trial["checks"] if line.startswith("INTERNAL_SIGNATURE_PASS")]==signatures,
              "wrong channel or package")
        check(trial["link"].startswith("https://github.com/joker1228550/Pianino-Autoplay/actions/runs/"
              +str(trial["run"])+"/artifacts/") and trial["link"].split("/")[-1].isdigit(),"wrong run")
    evidence=doc["k"]["checks"]
    check("INTENT_PASS supervisor lost before PID, no duplicate, retry or promotion" in evidence
          and "IDLE_RECEIPT_PASS native library acknowledged after 32 seconds" in evidence
          and [v for v in evidence if not v.startswith(("IDLE_RECEIPT_PASS","INTENT_PASS"))]
          ==doc["u"]["checks"],"incomplete interrupted trial")
    check(doc["m"]["loaded"]["digests"]["index"]==doc["r"]["loaded"]["digests"]["index"],
          "index mismatch on repeat")
    u=doc["u"]
    for tag in ("SUPERVISOR_PASS","STAGED_FILES_PASS","PORTABLE_TRIAL_PASS","T35_PACKAGES_PASS 100",
                "CHAIN_PASS",f"DELIVERY_PASS {BUILD} {ZIP} 6 files, unsigned"):
        check(sum(line.startswith(tag) for line in u["checks"])==1,"incomplete trial")
    check(len([s for s in u["checks"] if s.startswith("INTERNAL_SIGNATURE_PASS")])==3,"trial pins")
    check({h["host"] for h in doc["t"]["hosts"]}=={"windows","linux"},"missing host")
    for h in doc["t"]["hosts"]:
        check(h["commit"]==doc["t"]["source"] and h["notes"]==345 and h["window"]==0
              and h["cell"]==35600 and h["reads"]==0 and h["positive"]==20101
              and h["matched"]=="pcm notes taps power pcen pitch_features demix profile after_demix after_profile".split()
              and h["release_accepted"] is h["full_T18_accepted"] is False,"wrong reader")
        check(h["changes"]=={k:{"demix":int(k=="positive"),"profile":0}
              for k in ("same","positive","stress","foreign")},"read control")


def mixed(row):
    for label in ("idle","loaded"):
        trial=row[label]
        jobs=trial["jobs"]
        for task in ("index","pitch"):
            spans(jobs[task])
            check(len(jobs[task])==trial["counts"][task] and bool(jobs[task])==(label=="loaded"),
                  "wrong background count")
        ui=trial["ui"]
        spans([r[:2] for r in ui])
        check([k for a,b,k in ui]==["Stopped"]+7*["Finished"]+
              ["review","practice_500","cancel_clear_500","Finished"],"bad practice sequence")
        if label=="loaded":
            check(trial["digests"]["pitch"]==row["inputs"][3],"MIDI not verified")
            for a,b,name in ui:
                shared=sum(max(0,min(x[1],y[1],b)-max(x[0],y[0],a))
                           for x in jobs["pitch"] for y in jobs["index"] if overlaps(x,y))
                check(0<=shared<=b-a and (name=="Stopped" or shared>0),"no common time")
        check(trial["physical"] is False and len(trial["stages"])==50,"wrong timing sample")
        stages=trial["stages"]
        check(all(0<a<=b<=c for a,b,c in stages)
              and stats([c for a,b,c in stages])==trial["inside"]
              and stats([b-a for a,b,c in stages])==trial["dispatch"],"bad preview clock")
        check([p["mode"] for p in trial["panels"]]==[label+"_"+s for s in
              ("review","practice_500","cancel_clear_500")],"missing panel")
        for p in trial["panels"]:
            check(p["cycles"]==50 and p["warmup"]==20 and p["dpi"]==96 and
                  len(p["samples"])==6,"bad cycle count")
            for side in ("open","close"):
                raw=p[side+"_ns"]
                check(len(raw)==50 and all(type(t) is int and t>0 for t in raw)
                      and stats(raw)==p["latency_ms"][side],"changed samples")
            for i,limit in enumerate((8,4,4)):
                seq=[s[i] for s in p["samples"]]
                check(seq[-1]-seq[0]<=limit and not all(x<y for x,y in zip(seq,seq[1:])),
                      "resource growth")
            check(p["samples"][-1][3]*10<=p["samples"][0][3]*11,"private bytes")



def library(row,index,repeat=True):
    count=160 if repeat else 100
    check(row["idle"]["source"]==row["busy"]["source"] and row["busy"]["index"]==index,
          "index identity")
    keys="library last first next previous search1 search2 search3 cancel home".split()
    for label in ("idle","busy"):
        t=row[label]
        steps=t["steps"]
        check([s[0] for s in steps]==keys*count and t["commands"]==count*10 and
              t["matched"]==[sum("9"*n in f"{i:05d}" for i in range(1,10001))
                              for n in (1,2,3)],"search results")
        spans([s[1:] for s in steps])
        spans(t["spans"])
        check(t["jobs"]==len(t["spans"]) and bool(t["spans"])==(label=="busy"),"job count")
        check(len(t["samples"])==1+count//10 and all(len(r)==4 for r in t["samples"]),"samples")
        samples=t["samples"]
        check(all(all(type(x) is int and x>0 for x in sample) for sample in samples),
              "missing process counters")
        check(samples[-1][:3]==samples[0][:3] and samples[-1][3]*10<=samples[0][3]*11,
              "unrecovered library counters")
        if label=="busy":
            inside=sum(any(start<=a<b<=end for start,end in t["spans"]) for _,a,b in steps)
            check(inside==(1430 if repeat else 866),"changed indexing intervals")
        for tag in ["all"]+keys:
            raw=[b-a for name,a,b in steps if tag=="all" or tag==name]
            check(stats(raw)==t["stats"][tag],"command latency")
        timings=t["stats"]["all"]
        concurrent=sum(any(overlaps([a,b],s)>0 for s in t["spans"]) for _,a,b in steps)
        check(bool(concurrent)==(label=="busy"),"unobserved load")
        if repeat:
            whole=[n for n in range(160) if label=="idle" or any(a<=steps[n*10][1] and
                   steps[n*10+9][2]<=b for a,b in t["spans"])]
            check(len(whole)>=100 and whole==t["eligible"],"insufficient simultaneous actions")
            selected=[step for n in whole[:100] for step in steps[n*10:n*10+10]]
            for tag in ["all"]+keys:
                check(stats([b-a for name,a,b in selected if tag=="all" or name==tag])
                      ==t["selected"][tag],"selected distribution")
            s=t["selected"]["all"]
            check(s["p95"]<=100 and s["p99"]<=200,"interface timing limit")
            check(s["p95"]==t["direct_ns"][0]/1e6 and s["p99"]==t["direct_ns"][1]/1e6,
                  "independent percentile mismatch")


def verify(data):
    scope(data)
    mixed(data["m"])
    mixed(data["r"])
    library(data["f"],data["m"]["loaded"]["digests"]["index"],False)
    library(data["l"],data["m"]["loaded"]["digests"]["index"])


if __name__=="__main__":
    doc=json.loads(EVIDENCE.read_text("utf-8"))
    verify(doc)
    print("J_REVIEW_PASS matched 2628 controls, native trial, 600 panel cycles and 5200 library actions, including 1000 during live indexing")
    cases=[
        ("m.release_accepted",True),
        ("t.hosts.0.reads",1),
        ("t.hosts.1.changes.positive.demix",0),
        ("t.hosts.1.changes.foreign.demix",1),
        ("k.checks.0","missing"),
        ("k.checks.4","missing"),
        ("k.checks.5","missing"),
        ("k.link",doc["u"]["link"]),
        ("r.loaded.digests.index","bad"),
        ("l.busy.samples.16.3",100000000),
        ("l.idle.samples.0.2",9),
        ("u.checks",[]),
        ("u.source","0"*40),
        ("m.loaded.ui.1.2","Stopped"),
        ("m.loaded.digests.pitch","0"*64),
        ("m.loaded.jobs.index",[]),
        ("m.loaded.stages.0.1",0),
        ("m.idle.panels.1.open_ns.17",0),
        ("m.loaded.panels.0.samples.5.0",1000000),
        ("r.loaded.digests.pitch","bad"),
        ("f.idle.commands",5),
        ("l.busy.eligible",[]),
        ("l.busy.selected.all.p95",0),
        ("l.idle.steps.100.0","home"),
        ("l.busy.matched.1",0),
        ("l.busy.stats.all.p99",0),
        ("l.busy.spans",[]),
        ("l.busy.index","0"*64),
        ("l.environment.physical_playback_verified",True),
    ]
    for name,change in cases:
        bad=deepcopy(doc)
        path=[int(x) if x.isdigit() else x for x in name.split(".")]
        target=bad
        for field in path[:-1]:
            target=target[field]
        target[path[-1]]=change
        try:
            verify(bad)
        except ValueError:
            continue
        raise ValueError("accepted mutation "+name)
    print("J_NEGATIVE_PASS",len(cases))
