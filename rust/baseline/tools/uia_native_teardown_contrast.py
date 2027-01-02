"""Native-client lifetime barriers with managed same-run fingerprint reference; not product acceptance."""
import argparse, json, subprocess, time, threading, queue, re, hashlib
from pathlib import Path
from uia_client_turnover_contrast import run as managed_run, delta
from uia_apartment_contrast import N,CLASS,OPEN,METRIC,Win32,Resources,OwnedHandleTypes,calibrate_known_types,require,wait

def native_run(target,probe,out,mode,ui):
    out.mkdir();data=dict(mode=mode,cycles=[],phases=[],commands=[])
    data["target_sha256"]=hashlib.sha256(target.read_bytes()).hexdigest();data["probe_sha256"]=hashlib.sha256(probe.read_bytes()).hexdigest()
    h=None;client=None
    with (out/"target.log").open("wb") as tlog,(out/"probe-stderr.txt").open("wb") as clog:
        proc=subprocess.Popen([str(target),"custom-sta" if mode=="custom" else "native"],stdout=tlog,stderr=subprocess.STDOUT)
        data["pid"]=proc.pid
        try:
            windows=wait(lambda:ui.find(proc,CLASS),"owner missing");require(len(windows)==1,"duplicate owner")
            hwnd=windows[0];data["hwnd"]=int(hwnd)
            h=ui.open_process(0x00101410,False,proc.pid);require(h and ui.process_id(h)==proc.pid,"observer PID mismatch")
            resources=Resources(h);types=OwnedHandleTypes(h)
            def owned():require(proc.poll() is None and ui.find(proc,CLASS)==[hwnd],"owner changed")
            def metric(k):owned();return ui.message(hwnd,METRIC,k)
            def sample():
                owned()
                return dict(**resources.sample(),handle_types=types.sample(),registry=metric(7),created=metric(2),dropped=metric(3),disconnected=metric(4),
                            errors=metric(5),invokes=metric(11),owner_callbacks=metric(9),foreign_callbacks=metric(10))
            def phase(name,alive):
                require((client.poll() is None)==alive,"client lifetime boundary wrong")
                data["phases"].append(dict(phase=name,client_alive=alive,**sample()))
            require(ui.message(hwnd,OPEN)==1,"open refused");wait(lambda:metric(0)==1 and metric(7)==N,"tree not opened")
            data["before_client"]=sample()
            client=subprocess.Popen([str(probe),str(int(hwnd)),str(proc.pid),mode],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=clog,text=True,encoding="utf-8",bufsize=1)
            data["client_pid"]=client.pid
            q=queue.Queue()
            def read():
                for line in client.stdout:q.put(line.rstrip("\r\n"))
                q.put(None)
            threading.Thread(target=read,daemon=True).start()
            def receive():
                try:line=q.get(timeout=20)
                except queue.Empty:raise ValueError("native client phase timeout")
                require(line is not None,"native client ended early")
                return line
            def command(cmd):
                require(client.poll() is None,"native client ended early")
                client.stdin.write(cmd+"\n");client.stdin.flush();line=receive()
                data["commands"].append(dict(request=cmd,response=line))
                return line
            require(receive()=="ready","native client init failed")
            phase("client_ready",True)
            prior=None
            for i in range(1,51):
                row=command("cycle").split()
                require(row[:2]==["cycle",str(i)] and len(row)==35,"native response shape")
                ids=row[2:];require(len(set(ids))==33 and all(re.fullmatch(r"(?:-?\d+,)+",v) for v in ids),"invalid runtime identity")
                require(prior is None or ids==prior,"fixed tree changed ID")
                prior=ids
                wait(lambda:metric(11)==i,"actual Invoke not delivered")
                time.sleep(.15)
                s=sample()
                require(s["registry"]==33 and s["created"]==(34 if mode=="custom" else 0) and s["disconnected"]==0 and s["errors"]==0,"provider lifecycle changed")
                data["cycles"].append(dict(index=i,ids=ids,**s))
            phase("after_final_call",True)
            for name in ("elements","automation","com"):
                require(command(name)==name,"native barrier failed")
                phase("after_"+name,True)
            require(command("exit")=="exit","native normal exit ack missing")
            client.stdin.close();require(client.wait(timeout=10)==0,"native helper exit failed")
            phase("after_exit",False)
            require(ui.post(hwnd,0x8002,1,0),"close post failed");wait(lambda:metric(7)==0,"tree retirement failed")
            phase("after_retire",False)
            require(ui.post(hwnd,0x10,0,0),"shutdown post failed")
            require(proc.wait(timeout=10)==0 and not ui.is_window(hwnd),"unclean target exit")
            data["exit"]=proc.returncode;data["client_exit"]=client.returncode
        finally:
            if client is not None and client.poll() is None:client.kill();client.wait(timeout=10)
            if h:ui.close_handle(h)
            if proc.poll() is None:proc.terminate();proc.wait(timeout=10)
            (out/"result.json").write_text(json.dumps(data,indent=2,allow_nan=False),encoding="utf-8")
    m=re.fullmatch(r"created=(\d+) dropped=(\d+) disconnected=(\d+) errors=(\d+)\s*",(out/"target.log").read_text(encoding="utf-8"));require(m is not None,"missing final refs")
    refs=list(map(int,m.groups()));n=34 if mode=="custom" else 0
    require(refs==[n,n,n,0],"final refs unbalanced")
    data["final_native_refs"]=refs;data["completed"]=True
    (out/"result.json").write_text(json.dumps(data,indent=2,allow_nan=False),encoding="utf-8")
    return data

def main():
    ap=argparse.ArgumentParser();ap.add_argument("target",type=Path);ap.add_argument("probe",type=Path);ap.add_argument("out",type=Path);args=ap.parse_args()
    args.out.mkdir(parents=True,exist_ok=False);ui=Win32();before=calibrate_known_types()
    (args.out/"calibration-before.json").write_text(json.dumps(before))
    managed=managed_run(args.target.resolve(),args.out/"managed-fixed","fixed-sta-same",ui)
    results=[native_run(args.target.resolve(),args.probe.resolve(),args.out/("native-"+m),m,ui) for m in ("custom","native")]
    after=calibrate_known_types();(args.out/"calibration-after.json").write_text(json.dumps(after));require(before==after and before.get("status")=="observed","calibration changed")
    mapping={str(v):k for k,v in before["types"].items()}
    phases={x["phase"]:x for x in managed["phases"]}
    summary=dict(diagnostic_only=True,product_acceptance=False,strict_gate_unchanged=True,
        managed_quit=delta(phases["before_final_quit"],phases["after_final_quit"],mapping),arms=[])
    for d in results:
        p=d["phases"]
        summary["arms"].append(dict(mode=d["mode"],pid=d["pid"],final_native_refs=d["final_native_refs"],
            phases=[dict(before=a["phase"],after=b["phase"],**delta(a,b,mapping)) for a,b in zip(p,p[1:])]))
    (args.out/"summary.json").write_text(json.dumps(summary,indent=2));print(json.dumps(summary,sort_keys=True))
if __name__=="__main__":main()
