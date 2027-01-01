"""Matched synchronized custom STA/MTA contrast and native BUTTON; diagnostic only, not product acceptance."""
import argparse, ctypes as C, json, re, subprocess, time, hashlib
from pathlib import Path
from ctypes import wintypes as W
from accessibility_window import Client
from accessibility_receipt import require
from browser_window import Win32
from portable_mixed_soak import Resources, resource_summary
from diagnostic_handle_types import OwnedHandleTypes, calibrate_known_types

N=33
CLASS="Pianino.Neon.Diagnostics"
OPEN=0x8001
METRIC=0x8003

def wait(fn, reason):
    end=time.monotonic()+8
    while time.monotonic()<end:
        result=fn()
        if result: return result
        time.sleep(.02)
    raise ValueError(reason)

def readback(rows, arm, index, pid):
    require(isinstance(rows,list),"actual UIA tree missing")
    prefix="controls.contrast." if arm.startswith("custom") else ""
    wanted={prefix+str(101+i): f"Cycle {index} item {i+1}" for i in range(N)}
    if arm.startswith("custom"):
        roots=[r for r in rows if r["automation_id"]=="pianino.studio"]
        require(len(roots)==1 and roots[0]["process_id"]==pid, "custom UIA root not traversed")
    found={r["automation_id"]:r for r in rows if r["automation_id"] in wanted}
    require(set(found)==set(wanted),"UIA lost generation children")
    require(len({tuple(r["runtime_id"]) for r in found.values()})==N,"fragment runtime identities collide")
    for k,r in found.items():
        require(r["process_id"]==pid and r["name"]==wanted[k] and r["control_type"]==50000
                and r["enabled"] and 10000 in r["patterns"],"invalid actual UIA button")
        if arm.startswith("custom"):
            require(r["parent"]=="pianino.studio" and r["native_window_handle"]==0,"not virtual child of custom fragment")
        else:
            require(r["native_window_handle"]!=0,"standard BUTTON missing native HWND")
    return [dict(id=k,runtime=found[k]["runtime_id"],name=found[k]["name"]) for k in sorted(found)]

def run(exe, out, arm, ui):
    out.mkdir()
    evidence=dict(arm=arm, cycles=[], clients=[], exe_sha256=hashlib.sha256(exe.read_bytes()).hexdigest())
    client=None
    handle=None
    with (out/"target.log").open("wb") as logs:
        proc=subprocess.Popen([str(exe),arm],stdout=logs,stderr=subprocess.STDOUT)
        evidence["pid"]=proc.pid
        try:
            windows=wait(lambda:ui.find(proc,CLASS),"standalone owner not found")
            require(len(windows)==1,"duplicate standalone owner")
            hwnd=windows[0]
            evidence["owner"]=int(hwnd)
            handle=ui.open_process(0x00101410,False,proc.pid)
            require(handle and ui.process_id(handle)==proc.pid,"observer PID mismatch")
            resources=Resources(handle)
            types=OwnedHandleTypes(handle)
            def owned():
                require(proc.poll() is None and ui.find(proc,CLASS)==[hwnd],"standalone owner changed")
            def metric(i):
                owned()
                return ui.message(hwnd,METRIC,i)
            def sample():
                owned()
                return dict(**resources.sample(),handle_types=types.sample(),
                            created=metric(2),dropped=metric(3),disconnected=metric(4),
                            disconnect_failed=metric(5),registry=metric(7),
                            owner_callbacks=metric(9),foreign_callbacks=metric(10))
            def start_client(number):
                folder=out/f"client-{number}";folder.mkdir()
                data=dict(commands=[])
                evidence["clients"].append(data)
                return Client(folder,data,startup_timeout=45)
            client=start_client(1)
            prior_runtime=None
            require(metric(6)==int(arm.startswith("custom")) and metric(8)==int(arm=="custom-mta") and metric(0)==0 and metric(1)==0,"wrong target mode")
            evidence["baseline"]=sample()
            origin=time.monotonic()
            for index in range(1,51):
                require(time.monotonic()-origin<240,"50 cycle deadline")
                if index==26:
                    evidence["client_transition_before"]=sample()
                    client.finish();client=None
                    evidence["client_transition_after"]=sample()
                    client=start_client(2)
                require(metric(0)==index-1 and metric(1)==0,"unclosed prior generation")
                require(ui.message(hwnd,OPEN)==1,"open request refused")
                wait(lambda:metric(0)==index and metric(1)==1,"actual generation open failed")
                bind="bind" if arm.startswith("custom") else "bind-native-settings"
                root=client.call(f"bind_{index}",bind,hwnd=int(hwnd),pid=proc.pid)["result"]
                require(root["process_id"]==proc.pid,"foreign UIA root")
                rows=client.call(f"tree_{index}","snapshot")["result"]["nodes"]
                found=readback(rows,arm,index,proc.pid)
                if arm.startswith("custom"):
                    identities={tuple(r["runtime"]) for r in found}
                    require(prior_runtime is None or not identities.intersection(prior_runtime),"stale custom generation identity reused")
                    prior_runtime=identities
                    require(metric(2)==1+N*index,"custom requested nodes not actually materialized")
                close_id=("controls.contrast." if arm.startswith("custom") else "")+str(100+N)
                # Same external UIA Invoke path; custom posts CloseMsg from
                # the Invoke callback, native BUTTON posts it from WM_COMMAND.
                start=time.monotonic()
                client.call(f"close_{index}","invoke",id=close_id)
                wait(lambda:metric(1)==0 and metric(7)==0,"UIA Invoke did not close generation")
                elapsed=round((time.monotonic()-start)*1000)
                time.sleep(.15)
                curr=sample()
                require(curr["registry"]==0 and curr["disconnect_failed"]==0,"unretired application registry")
                if arm.startswith("custom"):
                    require(curr["disconnected"]==N*index and curr["created"]==1+N*index,"lost custom provider disconnect")
                else:
                    require(not any(curr[k] for k in ("created","dropped","disconnected")) and
                            all(not ui.child(hwnd,101+i) for i in range(N)),"native control not destroyed")
                row=dict(index=index, pid=proc.pid, owner=int(hwnd), close_ms=elapsed,
                         client_pid=client.process.pid, children=found, **curr)
                evidence["cycles"].append(row)
                with (out/"cycles.jsonl").open("a",encoding="utf-8") as f:
                    f.write(json.dumps(row,allow_nan=False)+"\n")
            evidence["resources"]=resource_summary(evidence["cycles"])
            evidence["before_client_quit"]=sample()
            cb=evidence["before_client_quit"]
            if arm=="custom-sta": require(cb["owner_callbacks"]>0 and cb["foreign_callbacks"]==0,"STA callback affinity not demonstrated")
            if arm=="custom-mta": require(cb["foreign_callbacks"]>0,"MTA contrast did not actually use foreign callback threads")
            client.finish();client=None
            evidence["after_client_quit"]=sample()
            owned()
            require(ui.post(hwnd,0x10,0,0),"cannot post owned shutdown")
            require(proc.wait(timeout=10)==0 and not ui.is_window(hwnd),"standalone process failed clean shutdown")
            evidence["exit"]=proc.returncode
            evidence["completed"]=True
        finally:
            if client is not None:client.cleanup()
            if handle:ui.close_handle(handle)
            if proc.poll() is None:
                proc.terminate();proc.wait(timeout=10)
            (out/"result.json").write_text(json.dumps(evidence,indent=2,allow_nan=False),encoding="utf-8")
    text=(out/"target.log").read_text(encoding="utf-8")
    m=re.fullmatch(r"created=(\d+) dropped=(\d+) disconnected=(\d+) errors=(\d+)\s*",text)
    require(m is not None,"missing final native reference receipt")
    final=list(map(int,m.groups()))
    evidence["final_native_refs"]=final
    require(final==([1+N*50]*3+[0] if arm.startswith("custom") else [0]*4),
            "standalone final provider references did not balance")
    (out/"result.json").write_text(json.dumps(evidence,indent=2,allow_nan=False),encoding="utf-8")
    return evidence

def summarize(evidence, mapping):
    r=evidence["resources"]
    stable=evidence["cycles"][3:]
    from statistics import median
    first,last=stable[:3],stable[-3:]
    hists=[row["handle_types"] for row in first+last]
    require(all(h["status"]=="observed" for h in hists),"type histogram unavailable")
    keys=set().union(*(h["by_type"] for h in hists))
    delta={mapping.get(k,"unclassified:"+k):int(median(h["by_type"].get(k,0) for h in hists[3:])-median(h["by_type"].get(k,0) for h in hists[:3])) for k in keys}
    return dict(arm=evidence["arm"], cycles=len(evidence["cycles"]), pid=evidence["pid"],
                strict_pass=r["private_growth_within_10_percent"] and r["handle_medians_not_increased"],
                baseline=r["baseline"],final=r["final"],private_growth=r["private_growth"],type_delta={k:v for k,v in delta.items() if v},
                final_native_refs=evidence["final_native_refs"],
                owner_callbacks=evidence["before_client_quit"]["owner_callbacks"],foreign_callbacks=evidence["before_client_quit"]["foreign_callbacks"])

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument("exe",type=Path);ap.add_argument("out",type=Path)
    args=ap.parse_args();args.out.mkdir(parents=True,exist_ok=False)
    ui=Win32()
    before=calibrate_known_types()
    (args.out/"calibration-before.json").write_text(json.dumps(before))
    observations=[run(args.exe.resolve(),args.out/arm,arm,ui) for arm in ("native","custom-sta","custom-mta")]
    after=calibrate_known_types()
    (args.out/"calibration-after.json").write_text(json.dumps(after))
    require(before==after and before.get("status")=="observed","same-run calibration changed")
    mapping={str(v):k for k,v in before["types"].items()}
    summary=dict(diagnostic_only=True,product_acceptance=False,strict_gate_unchanged=True,
                 same_observer_calibration=True,arms=[summarize(e,mapping) for e in observations])
    (args.out/"summary.json").write_text(json.dumps(summary,indent=2))
    print(json.dumps(summary,sort_keys=True))

if __name__=="__main__":main()
