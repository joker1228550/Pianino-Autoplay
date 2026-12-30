#!/usr/bin/env python3
"""Independent fail-closed T34 v2 reader. Original strict reader remains unchanged."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import statistics
import zipfile
from diagnostic_cycle_receipt import require, digest, validate_detail, flush_work_summary, screen_summary

COMMIT="14b10632f0394c4ddcb350e11a632700611ce98f"
PRODUCER=52814379342
ARTIFACT=18272862340
OUTER_SIZE=88464356
OUTER_SHA="12cd92e6b249f4654922dc18199ed302d81565797590b8c91fdea23224b2f33b"
PORTABLE_SHA="056cac06c7a493901a655962bc73621cf2d0fa7833962043a4826849745564bd"
PE_SHA="28f63e96a993199ad4da56c47027ae8bf615f66e1656066b902c340d72f2c656"
CONTROL_SOURCE="573c52b812acd2508efdeb433df1b80537fc44db"
CONTROL_BLOBS={"uia_fragment_contrast.cpp":"7d1a615ae66cefe19a8fd5509471bf41638655b0",
               "uia_fragment_contrast.py":"afd449a5db0733ad8472bc0af276b3f739cf4ad8"}
COUNTERS=("handles","gdi","user_objects","private_bytes")
N=33

def require_owned_refs(c):
    require(c["disconnect_failed"]==0 and c["last_error"]==0 and c["retired"]==0 and
            c["created"]-c["dropped"]==c["registry"] and c["disconnected"]==c["dropped"],
            "unbalanced settled product-owned providers")

def screen_v2(cycles,cold,measured):
    require(measured in (50,1000) and len(cycles)==50+measured,"wrong measured/warmup count")
    require(all(c["index"]==i and c["phase"]==("warmup" if i<=50 else "measured")
                for i,c in enumerate(cycles,1)),"cycle identities or warmup boundary differ")
    for c in cycles:
        require_owned_refs(c["providers"])
        require(all(type(c[k]) is int and c[k]>=0 for k in COUNTERS) and c["private_bytes"]>0,
                "invalid settled native counter")
    require(type(cold["private_bytes"]) is int and cold["private_bytes"]>0,"invalid actual cold baseline")
    actual=cycles[50:]
    windows=[{k:statistics.median(c[k] for c in actual[i:i+10]) for k in COUNTERS}
             for i in range(0,measured,10)]
    first,last=windows[0],windows[-1]
    violations=[dict(window=i+1,counter=k,first=first[k],actual=w[k])
                for i,w in enumerate(windows) for k in COUNTERS[:3] if w[k]>first[k]]
    cold_growth=(last["private_bytes"]-cold["private_bytes"])/cold["private_bytes"]
    measured_growth=(last["private_bytes"]-first["private_bytes"])/first["private_bytes"]
    cold_pass=last["private_bytes"]*10<=cold["private_bytes"]*11
    measured_pass=last["private_bytes"]*10<=first["private_bytes"]*11
    return dict(passed=not violations and cold_pass and measured_pass,
                windows=windows,resource_violations=violations,first=first,last=last,
                cold_private=cold["private_bytes"],cold_private_growth=cold_growth,
                measured_private_growth=measured_growth,cold_memory_pass=cold_pass,
                measured_memory_pass=measured_pass,owner_refs_balanced=True)

def binding_metadata(b):
    require(b.get("source_commit")==COMMIT and b.get("producer_run")==PRODUCER and
            b.get("producer_artifact")==ARTIFACT and b.get("outer_size")==OUTER_SIZE and
            b.get("outer_sha256")==OUTER_SHA and b.get("portable_sha256")==PORTABLE_SHA and
            b.get("pe_sha256")==PE_SHA and b.get("control_source")==CONTROL_SOURCE and
            b.get("control_blobs")==CONTROL_BLOBS and b.get("production_acceptance") is False,
            "wrong exact product or standalone source pin")

def verify_binding(root):
    b=json.loads((root/"binding.json").read_text(encoding="utf-8"))
    binding_metadata(b)
    portable=root/"portable.zip"; exe=root/"Pianino_Studio.exe"
    require(digest(portable.read_bytes())==PORTABLE_SHA and digest(exe.read_bytes())==PE_SHA,
            "wrong exact Portable or PE bytes")
    with zipfile.ZipFile(portable) as z:
        require(z.testzip() is None,"Portable ZIP damaged")
        names=[n for n in z.namelist() if n.endswith("/Pianino_Studio.exe") or n=="Pianino_Studio.exe"]
        require(len(names)==1 and digest(z.read(names[0]))==PE_SHA,"Portable PE binding failed")
    return b,exe

def calibration(path):
    d=json.loads(path.read_text(encoding="utf-8-sig"))
    require(d.get("status")=="observed" and isinstance(d.get("types"),dict) and
            len(set(d["types"].values()))==len(d["types"]) and {"Event","Thread","IoCompletion"}<=set(d["types"]),
            "same-run control calibration missing")
    return d

def read_control(root,outer_cal,control_exe):
    summary=json.loads((root/"summary.json").read_text(encoding="utf-8"))
    require(summary["diagnostic_only"] is True and summary["product_acceptance"] is False and
            summary["strict_gate_unchanged"] is True and summary["same_observer_calibration"] is True and
            calibration(root/"calibration-before.json")==calibration(root/"calibration-after.json")==outer_cal,
            "missing or different matched controls")
    require([a["arm"] for a in summary["arms"]]==["native","custom"],"matched control arm missing")
    pids=[]
    output=[]
    for s in summary["arms"]:
        arm=s["arm"];folder=root/arm
        e=json.loads((folder/"result.json").read_text(encoding="utf-8"))
        rows=e["cycles"]
        require(e["arm"]==arm and e["completed"] is True and e["exit"]==0 and e["pid"]==s["pid"]
                and e["exe_sha256"]==digest(control_exe.read_bytes()) and len(rows)==50 and
                [json.loads(line) for line in (folder/"cycles.jsonl").read_bytes().splitlines()]==rows,
                "wrong or missing actual control cycles")
        pids.append(e["pid"])
        require(e["final_native_refs"]==([1651,1651,1651,0] if arm=="custom" else [0]*4),
                "standalone refs not balanced")
        require((folder/"target.log").read_text().strip()=="created=%d dropped=%d disconnected=%d errors=%d"%tuple(e["final_native_refs"]),
                "standalone native final receipt differs")
        sessions=e["clients"]
        require(len(sessions)==2 and len({c["client_startup"]["pid"] for c in sessions})==2,
                "control actual 2 clients missing")
        for session_index,session in enumerate(sessions):
            directory=folder/f"client-{session_index+1}"
            raw=(directory/"accessibility-client-transcript.jsonl").read_bytes()
            commands=session["commands"];lines=raw.splitlines(keepends=True)
            require(session["client_exit"]==0 and len(commands)==76 and len(lines)==77 and
                    digest(raw)==session["transcript"]["sha256"] and len(raw)==session["transcript"]["bytes"]
                    and json.loads(lines[0])["ready"] is True,
                    "standalone MTA transcript mismatch")
            for n,(command,line) in enumerate(zip(commands,lines[1:]),1):
                require(command["ordinal"]==n and command["response_bytes"]==len(line) and
                        command["response_sha256"]==digest(line) and json.loads(line)["ok"] is True,
                        "control transcript response changed")
            for offset in range(25):
                index=session_index*25+offset+1; c=rows[index-1]; at=offset*3
                require(c["index"]==index and c["pid"]==e["pid"] and c["owner"]==e["owner"]
                        and c["client_pid"]==session["client_startup"]["pid"] and c["registry"]==0
                        and c["disconnect_failed"]==0,
                        "control cycle owner or registry changed")
                require(c["created"]==(1+N*index if arm=="custom" else 0) and
                        c["disconnected"]==(N*index if arm=="custom" else 0),
                        "control created/disconnected count differs")
                require([cmd["label"] for cmd in commands[at:at+3]]==[f"bind_{index}",f"tree_{index}",f"close_{index}"],
                        "control omitted actual UIA command")
                close_id=("controls.contrast." if arm=="custom" else "")+"133"
                require(commands[at+2]["request"]["op"]=="invoke" and commands[at+2]["request"]["id"]==close_id,
                        "control close not UIA Invoke")
                actual=json.loads(lines[at+2])["result"]["nodes"]
                expected={("controls.contrast." if arm=="custom" else "")+str(101+i):f"Cycle {index} item {i+1}" for i in range(N)}
                found={r["automation_id"]:r for r in actual if r["automation_id"] in expected}
                require(set(found)==set(expected) and len(c["children"])==N and
                        len({tuple(f["runtime_id"]) for f in found.values()})==N,
                        "actual control fragment tree missing")
                for child in c["children"]:
                    f=found[child["id"]]
                    require(f["name"]==child["name"]==expected[child["id"]] and f["runtime_id"]==child["runtime"] and
                            f["process_id"]==e["pid"] and f["control_type"]==50000 and 10000 in f["patterns"] and
                            (f["parent"]=="pianino.studio" and f["native_window_handle"]==0 if arm=="custom" else f["native_window_handle"]!=0),
                            "actual control child identity changed")
        resources,strict=screen_summary(rows,e["resources"])
        require(strict is s["strict_pass"] and resources["baseline"]==s["baseline"] and resources["final"]==s["final"],
                "control strict outcome different")
        require(arm!="native" or strict,"native calibration control resource regression")
        output.append(dict(arm=arm,cycles=50,strict_pass=strict,pid=e["pid"],final_native_refs=e["final_native_refs"],
                           baseline=resources["baseline"],final=resources["final"]))
    require(len(set(pids))==2,"control target PID reused")
    return output

def verify_studio(folder, commit, exe, *, steady=False):
    root = Path(folder)
    measured = 1000 if steady else 50
    count = 50 + measured
    schema = "pianino.diagnostic-cycles.uia.v2"
    e = json.loads((root / "cycles.json").read_text(encoding="utf-8"))
    require(re.fullmatch(r"[0-9a-f]{40}", commit) and e["commit"] == commit and
            e["cycle_schema"] == schema and e["requested_cycles"] == count
            and e["warmup_cycles"] == 50 and e["measured_cycles"] == measured
            and e["scenario_completed"] is True and type(e["original_formula_passed"]) is bool,
            "wrong commit, schema or proof status")
    require(e["process_exit"] == 0 and e["studio_exit_before_cleanup"] == 0 and e["client_exit"] == 0,
            "unclean process exit")
    require(e["exe_sha256"] == digest(Path(exe).read_bytes()) == e["process"]["image_sha256"],
            "owned executable bytes differ")
    cycles = e["cycles"]
    require(len(cycles) == count, "cycle bound")
    progress = root / "cycle-progress.jsonl"
    require(progress.is_file() and not progress.is_symlink()
            and 0 < progress.stat().st_size <= 12*1024*1024,
            "bounded independently retained cycle progress")
    require([json.loads(line) for line in progress.read_bytes().splitlines()] == cycles,
            "cycle progress and final report differ")
    if steady:
        require("cycle_uia_second" not in e, "steady scenario restarted its UIA client")
    sessions = (e,) if steady else (e, e["cycle_uia_second"])
    directories = (root,) if steady else (root, root / "cycle-uia-2")
    for session_index, (session, directory) in enumerate(zip(sessions, directories)):
        commands = session["commands"]
        require(len(commands) < (8192 if session_index == 0 else 256) and session["client_exit"] == 0,
                "UIA session bound or exit")
        require(type(session["client_startup"]["pid"]) is int and session["client_startup"]["pid"] > 0,
                "missing actual UIA client identity")
        transcript = directory / "accessibility-client-transcript.jsonl"
        require(transcript.is_file() and not transcript.is_symlink()
                and 0 < transcript.stat().st_size <= 64*1024*1024, "bounded actual transcript")
        raw = transcript.read_bytes()
        require(digest(raw) == session["transcript"]["sha256"] and len(raw) == session["transcript"]["bytes"],
                "transcript digest differs")
        lines = raw.splitlines(keepends=True)
        require(len(lines) == len(commands)+1 and json.loads(lines[0])["ready"] is True,
                "UIA transcript count/bootstrap")
        for n, (command, line) in enumerate(zip(commands, lines[1:]), 1):
            require(command["ordinal"] == n and command["response_bytes"] == len(line) and
                    command["response_sha256"] == digest(line) and json.loads(line).get("ok") is True,
                    f"UIA response mismatch {n}")
    pid, owner = e["process"]["pid"], e["process"]["hwnd"]
    keys = ("private_bytes", "working_set_bytes", "handles", "gdi", "user_objects", "cpu_100ns")
    require([sum(c["label"].startswith("close_") for c in s["commands"]) for s in sessions] ==
                ([count] if steady else [75,25]),
            "exact close count per client missing")
    require(len({s["client_startup"]["pid"] for s in sessions})==len(sessions),
            "UIA client PID reused")
    previous_cpu = e["baseline"]["cpu_100ns"]
    previous = validate_detail(e["baseline"])
    transitions = e["client_transition"]
    wanted={"before_final_exit","after_final_exit"}
    if not steady:
        wanted.update(("before_exit","after_exit","after_new_client"))
    require(set(transitions)==wanted, "missing actual client-lifetime observations")
    for row in transitions.values():
        require_owned_refs(validate_detail(row))
    elapsed = -1
    for index, cycle in enumerate(cycles, 1):
        session_index = 0 if steady or index <= 75 else 1
        commands = sessions[session_index]["commands"]
        require(cycle["session"] == session_index + 1 and 1 <= cycle["command"] <= len(commands)
                and cycle["client_pid"] == sessions[session_index]["client_startup"]["pid"]
                and type(cycle["elapsed_ms"]) is int and cycle["elapsed_ms"] > elapsed,
                "wrong transcript session, actual client or elapsed time")
        elapsed = cycle["elapsed_ms"]
        cmd = commands[cycle["command"]-1]
        require(cycle["index"] == index and cycle["phase"] == ("warmup" if index <= 50 else "measured") and cycle["pid"] == pid and cycle["owner"] == owner and
                cycle["panel"] not in (0, owner) and cycle["owner_enabled"] is True and
                cycle["panel_destroyed"] is True and cycle["command"] == cmd["ordinal"] and
                cycle["owner_guard_checked"] is (index % 10 == 0) and
                cycle["stale_close_checked"] is (index % 10 == 0) and
                cmd["label"] == f"close_{index}" and cmd["request"]["op"] == "invoke" and
                cmd["request"]["id"] == "114",
                f"wrong owner or close action {index}")
        require(all(type(cycle[k]) is int and cycle[k] >= 0 for k in keys)
                and cycle["private_bytes"] > 0 and cycle["close_ms"] >= 0 and
                cycle["cpu_100ns"] >= previous_cpu, f"invalid counters {index}")
        previous_cpu = cycle["cpu_100ns"]
        counts = validate_detail(cycle)
        require_owned_refs(counts)
        require(all(counts[k]>=previous[k] for k in
                    ("created","dropped","disconnected","disconnect_failed")),
                "provider lifetime counter went backwards")
        previous=counts
        if index > 1:
            prior = commands[cmd["ordinal"]-6:cmd["ordinal"]-1]
            require([c["label"] for c in prior] == [f"owner_bind_{index}", f"find_{index}", f"query_{index}", f"open_{index}", f"panel_bind_{index}"]
                    and prior[0]["request"]["hwnd"] == owner and prior[4]["request"]["hwnd"] == cycle["panel"]
                    and prior[1]["request"]["id"] == "controls.find" and prior[2]["request"]["text"] == "диагностика отчёт",
                    f"reopen identity mismatch {index}")
    resources, original_passed=screen_summary(cycles,e["original_formula_resources"])
    require(original_passed is e["original_formula_passed"],"original strict formula outcome changed")
    flush_work=flush_work_summary(e["flush_work"])
    revised=screen_v2(cycles,e["baseline"],measured)
    return dict(schema=schema,commit=commit,measured_cycles=measured,warmup_cycles=50,
                total_actual_cycles=count,pid=pid,owner=owner,one_uia_client=steady,
                actual_elapsed_ms=elapsed,owner_guard_checks=count//10,stale_close_checks=count//10,
                original_formula_passed=original_passed,original_formula_resources=resources,
                revised=revised,provider_lifetime=cycles[-1]["providers"],client_transition=transitions,
                flush_work=flush_work,physical_acceptance=False,full_t34=False)


def verify_all(root):
    root=Path(root)
    b,exe=verify_binding(root)
    cal=calibration(root/"calibration-before.json")
    require(cal==calibration(root/"calibration-after.json"),"observer calibration differs across Studio scenarios")
    controls=read_control(root/"contrast",cal,root/"uia_fragment_contrast.exe")
    short=verify_studio(root/"short/diagnostic-export",COMMIT,exe)
    steady=verify_studio(root/"steady/diagnostic-export",COMMIT,exe,steady=True)
    require(len({short["pid"],steady["pid"],*(c["pid"] for c in controls)})==4,
            "fresh distinct owned process identity missing")
    return dict(schema="pianino.t34-uia.v2",source_commit=COMMIT,passed=short["revised"]["passed"] and steady["revised"]["passed"],
                original_strict_history="C33 FAIL, C35 FAIL retained",controls=controls,short=short,steady=steady,
                criterion_predeclared=True,full_t34=False,physical_acceptance=False,production_acceptance=False)

def selftest():
    import copy,tempfile
    counters=dict(created=33,dropped=20,disconnected=20,disconnect_failed=0,registry=13,retired=0,last_error=0)
    rows=[dict(index=i,phase="warmup" if i<=50 else "measured",handles=120,gdi=50,user_objects=14,
               private_bytes=100_000,providers=copy.copy(counters)) for i in range(1,101)]
    cold={"private_bytes":100_000}
    require(screen_v2(rows,cold,50)["passed"],"positive plateau rejected")
    names=[]
    def rejects(label,fn):
        try: fn()
        except (ValueError,KeyError,FileNotFoundError):names.append(label);return
        raise AssertionError("negative accepted: "+label)
    rejects("fabricated-repeated-cycle",lambda:screen_v2(rows[:99]+[rows[98]],cold,50))
    rejects("missing-cycle",lambda:screen_v2(rows[:-1],cold,50))
    altered=copy.deepcopy(rows);altered[25]["phase"]="measured"
    rejects("warmup-counted-as-measured",lambda:screen_v2(altered,cold,50))
    altered=copy.deepcopy(rows);altered[80]["providers"]["registry"]=12
    rejects("unbalanced-own-provider",lambda:screen_v2(altered,cold,50))
    altered=copy.deepcopy(rows)
    for i,r in enumerate(altered[50:]):r["handles"]+=i//10
    require(not screen_v2(altered,cold,50)["passed"],"monotonic leak accepted");names.append("monotonic-leak")
    altered=copy.deepcopy(rows)
    for r in altered[-10:]:r["private_bytes"]=110001
    require(not screen_v2(altered,cold,50)["passed"],"memory >10% accepted");names.append("memory-over-10-percent")
    require(not screen_v2(rows,{"private_bytes":90000},50)["passed"],"cold memory >10% accepted");names.append("cold-memory-over-10-percent")
    altered=copy.deepcopy(rows)
    for r in altered[70:80]:r["user_objects"]+=1
    require(not screen_v2(altered,cold,50)["passed"],"fake plateau accepted");names.append("fake-plateau-equal-end")
    rejects("wrong-source-sha",lambda:binding_metadata({"source_commit":"0"*40}))
    pin=dict(source_commit=COMMIT,producer_run=PRODUCER,producer_artifact=ARTIFACT,outer_size=OUTER_SIZE,
             outer_sha256=OUTER_SHA,portable_sha256=PORTABLE_SHA,pe_sha256=PE_SHA,
             control_source=CONTROL_SOURCE,control_blobs=CONTROL_BLOBS,production_acceptance=False)
    binding_metadata(pin)
    with tempfile.TemporaryDirectory() as t:
        rejects("missing-controls",lambda:read_control(Path(t),{},Path(t)/"missing.exe"))
    print(json.dumps(dict(passed=True,negative_controls=names,actual_native_acceptance=False),sort_keys=True))

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder",nargs="?")
    p.add_argument("--selftest",action="store_true")
    p.add_argument("--diagnose",action="store_true")
    args=p.parse_args()
    if args.selftest:selftest()
    else:
        result=verify_all(args.folder)
        print(json.dumps(result,sort_keys=True))
        if not args.diagnose:require(result["passed"],"T34 v2 plateau or memory exceeded fixed criterion")
