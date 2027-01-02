"""Isolated T34 client turnover contrast. Not a product gate or fix."""
import argparse, hashlib, json, re, subprocess, time
from pathlib import Path
from uia_apartment_contrast import N, CLASS, OPEN, METRIC, Client, Win32, Resources, OwnedHandleTypes, calibrate_known_types, require, wait, readback
from statistics import median

ARMS=("fixed-sta-same","fixed-sta-restart","rebuild-sta-restart","fixed-native-restart")
def run(exe,out,arm,ui):
    out.mkdir()
    custom="native" not in arm
    rebuild=arm.startswith("rebuild")
    restart=arm.endswith("restart")
    data=dict(arm=arm,cycles=[],phases=[],clients=[],exe_sha256=hashlib.sha256(exe.read_bytes()).hexdigest())
    client=None
    handle=None
    with (out/"target.log").open("wb") as log:
        proc=subprocess.Popen([str(exe),"custom-sta" if custom else "native"],stdout=log,stderr=subprocess.STDOUT)
        data["pid"]=proc.pid
        try:
            windows=wait(lambda:ui.find(proc,CLASS),"owner missing")
            require(len(windows)==1,"duplicate owner")
            hwnd=windows[0];data["owner"]=int(hwnd)
            handle=ui.open_process(0x00101410,False,proc.pid)
            require(handle and ui.process_id(handle)==proc.pid,"observer PID mismatch")
            res=Resources(handle);types=OwnedHandleTypes(handle)
            def owned():
                require(proc.poll() is None and ui.find(proc,CLASS)==[hwnd],"owner changed")
            def metric(k):
                owned()
                return ui.message(hwnd,METRIC,k)
            def sample():
                owned()
                return dict(**res.sample(),handle_types=types.sample(),generation=metric(0),registry=metric(7),
                          created=metric(2),dropped=metric(3),disconnected=metric(4),disconnect_failed=metric(5),
                          owner_callbacks=metric(9),foreign_callbacks=metric(10),invokes=metric(11))
            def phase(name):
                row=dict(phase=name,client_pid=client.process.pid if client else None,**sample())
                data["phases"].append(row)
                return row
            def start_client(n):
                folder=out/f"client-{n}";folder.mkdir(); ev=dict(commands=[])
                data["clients"].append(ev)
                return Client(folder,ev,startup_timeout=45)
            def open_tree(g):
                require(metric(0)==g-1 and metric(1)==0,"prior generation open")
                require(ui.message(hwnd,OPEN)==1,"open refused")
                wait(lambda:metric(0)==g and metric(1)==1,"generation did not open")
            def close_tree(g):
                require(ui.post(hwnd,0x8002,g,0),"owned close failed")
                wait(lambda:metric(1)==0 and metric(7)==0,"generation did not close")
                require(metric(5)==0,"disconnect failure")
            require(metric(6)==int(custom) and metric(8)==0,"incorrect owner mode")
            client=start_client(1)
            if not rebuild:open_tree(1)
            prior=None
            for i in range(1,51):
                g=i if rebuild else 1
                if i==26:
                    phase("before_quit_or_control")
                    if restart:
                        client.finish();client=None
                        phase("after_quit")
                        client=start_client(2)
                    else:
                        # Same observation boundaries, without terminating or replacing client.
                        phase("after_control")
                    phase("after_startup_or_control")
                if rebuild:open_tree(g)
                if i==26:phase("before_bind")
                root=client.call(f"bind_{i}","bind" if custom else "bind-native-settings",hwnd=int(hwnd),pid=proc.pid)["result"]
                require(root["process_id"]==proc.pid,"foreign UIA root")
                if i==26:phase("after_bind")
                rows=client.call(f"tree_{i}","snapshot")["result"]["nodes"]
                found=readback(rows,"custom-sta" if custom else "native",g,proc.pid)
                ids={tuple(r["runtime"]) for r in found}
                if prior is not None:
                    require((not ids.intersection(prior)) if rebuild else ids==prior,"unexpected runtime identity transition")
                prior=ids
                if i==26:phase("after_snapshot")
                before=metric(11)
                require(before==i-1,"unexpected Invoke count")
                client.call(f"invoke_{i}","invoke",id="controls.contrast.101" if custom else "101")
                wait(lambda:metric(11)==i,"non-closing Invoke not delivered")
                require(metric(1)==1 and metric(7)==N,"non-closing invoke changed tree")
                if i==26:phase("after_invoke")
                if i==25:phase("before_midpoint_retire_or_control")
                if rebuild:close_tree(g)
                if i==26:phase("after_retire_or_control")
                time.sleep(.15)
                row=dict(index=i,pid=proc.pid,owner=int(hwnd),client_pid=client.process.pid,children=found,**sample())
                require(row["registry"]==(0 if rebuild else N) and row["disconnect_failed"]==0,"wrong registry")
                expected=1+N*(i if rebuild else 1) if custom else 0
                require(row["created"]==expected and row["disconnected"]==(N*i if custom and rebuild else 0),"wrong provider lifecycle")
                data["cycles"].append(row)
                with (out/"cycles.jsonl").open("a",encoding="utf-8") as f:f.write(json.dumps(row,allow_nan=False)+"\n")
            phase("before_final_quit")
            client.finish();client=None
            phase("after_final_quit")
            if not rebuild:close_tree(1)
            phase("after_final_retire")
            require(ui.post(hwnd,0x10,0,0),"owned shutdown failed")
            require(proc.wait(timeout=10)==0 and not ui.is_window(hwnd),"unclean owner exit")
            data["exit"]=proc.returncode
            data["completed"]=True
        finally:
            if client is not None:client.cleanup()
            if handle:ui.close_handle(handle)
            if proc.poll() is None:proc.terminate();proc.wait(timeout=10)
            (out/"result.json").write_text(json.dumps(data,indent=2,allow_nan=False),encoding="utf-8")
    m=re.fullmatch(r"created=(\d+) dropped=(\d+) disconnected=(\d+) errors=(\d+)\s*",(out/"target.log").read_text(encoding="utf-8"))
    require(m is not None,"missing final refs")
    refs=list(map(int,m.groups()))
    n=1+N*(50 if rebuild else 1) if custom else 0
    require(refs==[n,n,n,0],"final refs not balanced")
    data["final_native_refs"]=refs
    (out/"result.json").write_text(json.dumps(data,indent=2,allow_nan=False),encoding="utf-8")
    return data

def delta(a,b,mapping):
    require(a["handle_types"]["status"]==b["handle_types"]["status"]=="observed","missing type observations")
    x=a["handle_types"]["by_type"];y=b["handle_types"]["by_type"]
    return dict(handles=b["handles"]-a["handles"],user=b["user_objects"]-a["user_objects"],gdi=b["gdi"]-a["gdi"],
        groups={mapping.get(k,"unknown:"+k):y.get(k,0)-x.get(k,0) for k in x.keys()|y.keys() if y.get(k,0)!=x.get(k,0)})
def summarize(d,mapping):
    rows=d["cycles"];phases=d["phases"]
    return dict(arm=d["arm"],pid=d["pid"],first=median(x["handles"] for x in rows[3:6]),last=median(x["handles"] for x in rows[-3:]),
        phases=[dict(before=a["phase"],after=b["phase"],**delta(a,b,mapping)) for a,b in zip(phases,phases[1:])],
        final_native_refs=d["final_native_refs"])
def main():
    ap=argparse.ArgumentParser();ap.add_argument("exe",type=Path);ap.add_argument("out",type=Path);args=ap.parse_args()
    args.out.mkdir(parents=True,exist_ok=False);ui=Win32()
    before=calibrate_known_types();(args.out/"calibration-before.json").write_text(json.dumps(before))
    data=[run(args.exe.resolve(),args.out/arm,arm,ui) for arm in ARMS]
    after=calibrate_known_types();(args.out/"calibration-after.json").write_text(json.dumps(after))
    require(before==after and before.get("status")=="observed","calibration changed")
    mapping={str(v):k for k,v in before["types"].items()}
    s=dict(diagnostic_only=True,product_acceptance=False,strict_gate_unchanged=True,arms=[summarize(d,mapping) for d in data])
    (args.out/"summary.json").write_text(json.dumps(s,indent=2));print(json.dumps(s,sort_keys=True))
if __name__=="__main__":main()
