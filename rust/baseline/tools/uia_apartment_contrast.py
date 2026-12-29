"""Matched standalone apartment contrast, actual external MTA client.
Not Pianino code, not a revised T34 product receipt or changed criterion.
"""
import argparse, json, re, subprocess, time, hashlib, statistics
from pathlib import Path
from accessibility_window import Client
from accessibility_receipt import require
from browser_window import Win32
from portable_mixed_soak import Resources, resource_summary
from diagnostic_handle_types import OwnedHandleTypes, calibrate_known_types

CLASS="Pianino.ThreadContrast.Root"
MODAL_CLASS="Pianino.Neon.Diagnostics"
OPEN=0x8001
CLOSE=0x8002
METRIC=0x8003
MODAL=0x8005
N=33
TOTAL=100
EDIT="controls.contrast.101"
CLOSE_ID="controls.contrast.133"
EVENT_ID=20004
VALUE_PROP=30045

def wait(fn,reason,seconds=8):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        x=fn()
        if x:return x
        time.sleep(.02)
    raise ValueError(reason)

def readback(rows,index,pid,previous):
    require(isinstance(rows,list),"actual cross-process tree missing")
    expected={f"controls.contrast.{101+i}":f"Cycle {index} item {i+1}" for i in range(N)}
    roots=[r for r in rows if r["automation_id"]=="pianino.studio"]
    require(len(roots)==1 and roots[0]["process_id"]==pid,"root not traversed")
    found={r["automation_id"]:r for r in rows if r["automation_id"] in expected}
    require(set(found)==set(expected),"fragment generation incomplete")
    ids={tuple(r["runtime_id"]) for r in found.values()}
    require(len(ids)==N and not ids.intersection(previous),"stale runtime identity reused")
    for k,r in found.items():
        require(r["process_id"]==pid and r["name"]==expected[k] and r["enabled"]
                and r["parent"]=="pianino.studio" and r["native_window_handle"]==0,
                "actual owned virtual child differs")
        if k==EDIT:
            require(r["control_type"]==50004 and 10002 in r["patterns"] and r["value"]=="",
                    "ValuePattern or fresh edit unavailable")
        else:
            require(r["control_type"]==50000 and 10000 in r["patterns"],"InvokePattern unavailable")
    return ids

def ui_error(response,expected):
    # Genuine managed client HRESULT or typed .NET wrapper, never synthetic.
    h=response.get("hresult")
    typ=response.get("error","")
    names={"stale":("ElementNotAvailableException",0x80040201),
           "disabled":("ElementNotEnabledException",0x80040200)}
    name,code=names[expected]
    require(response.get("ok") is False and (typ.endswith(name) or
            isinstance(h,int) and (h&0xffffffff)==code),
            f"actual {expected} refusal differs: {response}")

def screen(rows,cold):
    require(len(rows)==TOTAL and [r["index"] for r in rows]==list(range(1,TOTAL+1)) and
            all(r["phase"]==("warmup" if r["index"]<=50 else "measured") for r in rows),
            "warmup or measured cycle count differs")
    original=resource_summary(rows)
    ms=rows[50:]
    keys=("handles","gdi","user_objects","private_bytes")
    windows=[{k:statistics.median(r[k] for r in ms[i:i+10]) for k in keys} for i in range(0,50,10)]
    first,last=windows[0],windows[-1]
    violations=[(i+1,k,w[k],first[k]) for i,w in enumerate(windows) for k in keys[:3] if w[k]>first[k]]
    cg=(last["private_bytes"]-cold["private_bytes"])/cold["private_bytes"]
    mg=(last["private_bytes"]-first["private_bytes"])/first["private_bytes"]
    return dict(original_formula_passed=original["private_growth_within_10_percent"] and original["handle_medians_not_increased"],
                original_formula_resources=original,windows=windows,violations=violations,
                cold_private_growth=cg,measured_private_growth=mg,
                v2_short_screen_passed=not violations and last["private_bytes"]*10<=cold["private_bytes"]*11 and last["private_bytes"]*10<=first["private_bytes"]*11)

def run(exe,out,arm,ui):
    out.mkdir()
    e=dict(mode=arm,cycles=[],clients=[],exe_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
           diagnostic_only=True,product_acceptance=False)
    client=None;handle=None
    with (out/"target.log").open("wb") as f:
        proc=subprocess.Popen([str(exe),arm],stdout=f,stderr=subprocess.STDOUT)
        e["pid"]=proc.pid
        try:
            ws=wait(lambda:ui.find(proc,CLASS),"owner HWND not visible")
            require(len(ws)==1,"duplicate owner")
            hwnd=ws[0];e["owner"]=int(hwnd)
            handle=ui.open_process(0x00101410,False,proc.pid)
            require(handle and ui.process_id(handle)==proc.pid,"wrong owned process handle")
            resources=Resources(handle); types=OwnedHandleTypes(handle)
            def owned():
                require(proc.poll() is None and ui.find(proc,CLASS)==[hwnd],"owner changed")
            def metric(i):
                owned()
                return ui.message(hwnd,METRIC,i)
            def sample():
                return dict(**resources.sample(),handle_types=types.sample(),
                            created=metric(2),dropped=metric(3),disconnected=metric(4),
                            disconnect_failed=metric(5),registry=metric(7),transition=metric(8))
            def start(n):
                p=out/f"client-{n}";p.mkdir()
                c=dict(commands=[]);e["clients"].append(c)
                return Client(p,c,startup_timeout=45,command_limit=8192 if n==1 else 256)
            require(metric(6)==int(arm=="mta") and metric(0)==0,"wrong owner mode")
            e["owner_thread"]=metric(16);e["service_thread"]=metric(17)
            require(e["owner_thread"]>0 and (e["service_thread"]>0 and e["service_thread"]!=e["owner_thread"] if arm=="mta" else e["service_thread"]==0),
                    "actual separate service thread absent")
            client=start(1)
            prior=set();start_time=time.monotonic()
            for i in range(1,TOTAL+1):
                require(time.monotonic()-start_time<600,"standalone bounded scenario deadline")
                if i==76:
                    e["client_before_switch"]=sample()
                    client.finish();client=None
                    e["client_after_switch"]=sample()
                    client=start(2)
                require(metric(0)==i-1 and metric(1)==0 and metric(8)==0,"prior generation not closed")
                require(ui.message(hwnd,OPEN)==1,"new generation refused")
                wait(lambda:metric(0)==i and metric(1)==1 and metric(8)==0,"generation unavailable")
                root=client.call(f"bind_{i}","bind",hwnd=int(hwnd),pid=proc.pid)["result"]
                require(root["process_id"]==proc.pid,"root PID changed")
                rows=client.call(f"tree_{i}","snapshot")["result"]["nodes"]
                prior=readback(rows,i,proc.pid,prior)
                if i==1:e["cold"]=sample()
                # Actual UIA SetFocus and ValuePattern on each cycle. Model
                # and native HWND authority must agree; not a test-only path.
                client.call(f"focus_{i}","focus",id=EDIT)
                wait(lambda:metric(9)==0 and ui.get_foreground()==hwnd,"actual focus not established")
                observe_event=i in (1,76)
                if observe_event:client.call(f"subscribe_{i}","watch-values")
                new=f"Cycle {i} value"
                before=metric(11)
                client.call(f"value_{i}","set-value",id=EDIT,text=new)
                wait(lambda:metric(11)==before+1,"actual value mutation not seen")
                row=client.call(f"readback_{i}","node",id=EDIT)["result"]
                require(row["value"]==new and row["focused"] is True and row["enabled"] is True,
                        "actual Value/Focus readback differs")
                event_seen=False
                if observe_event:
                    # Bounded observation only; never retry the action.
                    deadline=time.monotonic()+5
                    n=0
                    while time.monotonic()<deadline:
                        result=client.call(f"events_{i}_{n}","events")["result"];n+=1
                        require(result["overflow"] is False,"event archive overflow")
                        if any(r["automation_id"]==EDIT and r["event_id"]==EVENT_ID and r["property_id"]==VALUE_PROP for r in result["records"]):
                            event_seen=True;break
                        time.sleep(.05)
                    require(event_seen,"real property subscription did not receive Value event")
                    client.call(f"unsubscribe_{i}","unwatch")
                guard=i%10==0
                stale_refused=False;modal_refused=False
                if guard:
                    key=f"old-{i}"
                    kept=client.call(f"keep_{i}","keep",id=CLOSE_ID,key=key)["result"]
                    require(kept["retained_invoke"] is True,"old actual Invoke not retained")
                    close_count=metric(15)
                    require(ui.message(hwnd,MODAL)==1,"modal creation refused")
                    m=wait(lambda:ui.find(proc,MODAL_CLASS),"actual modal HWND missing")
                    require(len(m)==1,"duplicate modal");panel=m[0]
                    wait(lambda:metric(10)==1 and not ui.enabled(hwnd),"modal owner enabled")
                    old=metric(14)
                    ui.message(hwnd,0x10)
                    require(metric(14)==old+1 and ui.is_window(panel),"disabled owner WM_CLOSE escaped guard")
                    modal_count=metric(12)
                    ui.message(hwnd,CLOSE,i)
                    require(metric(12)==modal_count+1 and metric(15)==close_count,"modal close request escaped owner guard")
                    reply=client.call(f"blocked_invoke_{i}","retained-invoke",key=key,allow_error=True)
                    ui_error(reply,"disabled")
                    require(metric(15)==close_count and metric(0)==i and metric(1)==1 and not ui.enabled(hwnd),
                            "disabled modal allowed owner close")
                    modal_refused=True
                    client.call(f"modal_bind_{i}","bind-native-settings",hwnd=int(panel),pid=proc.pid)
                    client.call(f"modal_close_{i}","invoke",id="114")
                    wait(lambda:not ui.is_window(panel) and ui.enabled(hwnd) and metric(10)==0,"actual modal close/owner return failed")
                    client.call(f"owner_rebind_{i}","bind",hwnd=int(hwnd),pid=proc.pid)
                    stale=metric(13)
                    ui.message(hwnd,CLOSE,i-1)
                    require(metric(13)==stale+1 and metric(15)==close_count and metric(1)==1,
                            "stale native generation escaped guard")
                begin=time.monotonic()
                client.call(f"close_{i}","invoke",id=CLOSE_ID)
                wait(lambda:metric(1)==0 and metric(8)==0 and metric(15)==i,"actual UIA close incomplete")
                close_ms=round((time.monotonic()-begin)*1000)
                if guard:
                    reply=client.call(f"stale_invoke_{i}","retained-invoke",key=key,allow_error=True)
                    ui_error(reply,"stale")
                    require(metric(15)==i and metric(1)==0,"stale Invoke changed closed generation")
                    stale_refused=True
                time.sleep(.15)
                r=sample()
                require(r["registry"]==0 and r["transition"]==0 and r["disconnect_failed"]==0
                        and r["created"]==1+N*i and r["disconnected"]==r["dropped"]==N*i,
                        "settled custom reference count differs")
                r.update(index=i,phase="warmup" if i<=50 else "measured",pid=proc.pid,owner=int(hwnd),
                         client_pid=client.process.pid,close_ms=close_ms,tree_count=N,actual_value=new,
                         actual_focus=True,modal_refused=modal_refused,stale_refused=stale_refused,
                         actual_value_event=event_seen)
                e["cycles"].append(r)
                with (out/"cycles.jsonl").open("a",encoding="utf-8") as stream:stream.write(json.dumps(r)+"\n")
            e["resources"]=screen(e["cycles"],e["cold"])
            e["before_quit"]=sample();client.finish();client=None;e["after_quit"]=sample()
            require(ui.post(hwnd,0x10,0,0),"post owner shutdown refused")
            require(proc.wait(timeout=15)==0 and not ui.is_window(hwnd),"owner/MTA failed clean shutdown")
            e["exit"]=proc.returncode
        finally:
            if client is not None:client.cleanup()
            if handle:ui.close_handle(handle)
            if proc.poll() is None:proc.terminate();proc.wait(timeout=10)
            (out/"result.json").write_text(json.dumps(e,indent=2),encoding="utf-8")
    log=(out/"target.log").read_text()
    lines=log.splitlines()
    final=[int(x) for x in lines[0].split()[1:]]
    require(lines[0].startswith("final ") and len(final)==11 and final[:4]==[3301,3301,3301,0]
            and final[4]>=10 and final[5]>=10 and final[6]==10 and final[7:9]==[100,100]
            and final[9]==e["owner_thread"] and final[10]==e["service_thread"],
            "final native references/guards/operation count differs")
    traces=[]
    for l in lines[1:]:
        bits=l.split();require(bits[0]=="trace" and len(bits)==7,"native trace malformed")
        kind,tid,apt,qual,hr,count=map(int,bits[1:])
        require(kind in range(1,16) and tid>0 and count>0 and hr==0,"native callback lacked known COM apartment")
        traces.append(dict(kind=kind,tid=tid,apartment=apt,qualifier=qual,hr=hr,count=count))
    for kind in (3,5,8,12,13,14):
        actual=[t for t in traces if t["kind"]==kind]
        require(actual and all((t["tid"]!=e["owner_thread"] and t["apartment"]==1 if arm=="mta" else t["tid"]==e["owner_thread"] and t["apartment"] in (0,3))
                               for t in actual),
                "actual callback did not use intended apartment/owner thread")
    e["final_native"]=final;e["callback_trace"]=traces;e["parity_passed"]=True
    (out/"result.json").write_text(json.dumps(e,indent=2),encoding="utf-8")
    return e

def main():
    p=argparse.ArgumentParser();p.add_argument("exe",type=Path);p.add_argument("out",type=Path)
    a=p.parse_args();a.out.mkdir(parents=True,exist_ok=False)
    ui=Win32();cal=calibrate_known_types();(a.out/"calibration-before.json").write_text(json.dumps(cal))
    # Same one Windows runner, fresh target/client PIDs, actual workload,
    # identical medians and exact no-tolerance v2 short window formula.
    arms=[run(a.exe.resolve(),a.out/m,m,ui) for m in ("sta","mta")]
    after=calibrate_known_types();(a.out/"calibration-after.json").write_text(json.dumps(after))
    require(cal==after and cal.get("status")=="observed","same-run calibration differs")
    summaries=[dict(mode=e["mode"],pid=e["pid"],cycles=len(e["cycles"]),parity_passed=e["parity_passed"],
                    final_native=e["final_native"],owner_thread=e["owner_thread"],service_thread=e["service_thread"],
                    callback_trace=e["callback_trace"],resources=e["resources"]) for e in arms]
    result=dict(diagnostic_only=True,product_acceptance=False,full_t34=False,criterion_unchanged=True,
                same_calibration=True,arms=summaries,
                prototype_gate_passed=summaries[1]["resources"]["v2_short_screen_passed"] and
                    not summaries[0]["resources"]["v2_short_screen_passed"])
    (a.out/"summary.json").write_text(json.dumps(result,indent=2))
    print(json.dumps(result,sort_keys=True))

if __name__=="__main__":main()
