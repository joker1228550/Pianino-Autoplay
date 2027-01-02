"""Compare original dynamic search versus reduced mode 7, with native and managed UIA clients."""
import argparse,json,subprocess,time,re
from pathlib import Path
from browser_window import Win32
from accessibility_receipt import require
CLASS="Pianino.NativeSearch.Root";METRIC=0x8001
def wait(fn,seconds=8):
    deadline=time.monotonic()+seconds
    while time.monotonic()<deadline:
        v=fn()
        if v:return v
        time.sleep(.02)
    raise ValueError("owned window/action timeout")
def run(target,probe,out,fixture,client,ui,mode):
    out.mkdir();d=dict(fixture=fixture,client=client,mode=mode)
    with (out/"target.log").open("wb") as log:
        proc=subprocess.Popen([str(target)]+([str(mode)] if fixture=="reduced" else []),stdout=log,stderr=subprocess.STDOUT);d["pid"]=proc.pid
        hwnd=None
        try:
            roots=wait(lambda:ui.find(proc,CLASS));require(len(roots)==1,"duplicate owner");hwnd=roots[0]
            def metric(i):
                require(proc.poll() is None and ui.find(proc,CLASS)==[hwnd],"owner changed")
                return ui.message(hwnd,METRIC,i)
            child=wait(lambda:metric(1 if fixture=="reduced" else 2));d.update(hwnd=int(hwnd),child=child)
            require(metric(0)==mode and metric(3)==int(bool(mode&28)) and metric(2)==0,"unexpected mode or initial action")
            if client=="native":
                argv=[str(probe),str(int(hwnd)),str(child),str(proc.pid)]
            else:
                argv=["powershell.exe","-NoLogo","-NoProfile","-NonInteractive","-Mta","-File",str(Path(__file__).with_name("stock_client_parity_managed.ps1")),"-Owner",str(int(hwnd)),"-PidExpected",str(proc.pid),"-Child",str(child)]
            q=subprocess.run(argv,capture_output=True,timeout=40)
            (out/"probe.stdout").write_bytes(q.stdout);(out/"probe.stderr").write_bytes(q.stderr)
            d["probe_exit"]=q.returncode;require(q.returncode==0,"observer failed, no semantic result")
            raw=json.loads(q.stdout.decode("utf-8-sig"));d["raw"]=raw
            x=raw["direct"];require(x["hwnd"]==child,"wrong direct HWND")
            if client=="native":
                require(x["pid"]==proc.pid,"native PID differs")
                role=x["type"]==50000 and x["invoke"] and x["enabled"] and not x["offscreen"]
                same=raw["matches"];n=raw["exact_id_count"];identity=x["id"]
                require(not role or raw["invoke_hr"]==0,"native Invoke HRESULT failed")
            else:
                role=x["control_type"]==50000 and 10000 in x["patterns"] and x["enabled"] and not x["offscreen"]
                same=[v for v in raw["tree"] if v["hwnd"]==child and not v["offscreen"]]
                n=sum(v["automation_id"]=="controls.find" for v in raw["tree"]);identity=x["automation_id"]
            require(role==raw["attempted"],"wrong action attempt")
            same_role=len(same)==1 and same[0]["runtime"]==x["runtime"] and (same[0]["type"]==50000 and same[0]["invoke"] and same[0]["id"]==identity if client=="native" else same[0]["control_type"]==50000 and 10000 in same[0]["patterns"] and same[0]["automation_id"]==identity)
            d.update(role=role,tree_role=role and same_role,identity=identity,exact_id=role and same_role and n==1 and identity=="controls.find",tree_count=len(same))
            if fixture=="reduced":
                if role:wait(lambda:metric(2)==1)
                require(metric(2)==int(role),"reduced action count differs")
            else:
                if role:wait(lambda:metric(1)==1 and metric(3)!=0)
                require(metric(1)==int(role) and (not ui.is_window(child))==role,"original actual search activation differs")
            d["action_verified"]=role
            require(ui.post(hwnd,0x10,0,0),"quit refused")
            require(proc.wait(timeout=10)==0 and not ui.is_window(hwnd),"unclean exit")
            d["target_exit"]=proc.returncode
        finally:
            if proc.poll() is None:
                if hwnd:ui.post(hwnd,0x10,0,0)
                try:proc.wait(timeout=10)
                except subprocess.TimeoutExpired:proc.kill();proc.wait(timeout=10)
            (out/"result.json").write_text(json.dumps(d,indent=2,ensure_ascii=False),encoding="utf-8")
    line=re.search(r"^final ([0-9 ]+)$",(out/"target.log").read_text(encoding="utf-8"),re.M);require(line is not None,"final owner receipt missing")
    counts=list(map(int,line.group(1).split()))
    root=int(bool(mode&1));ann=int(bool(mode&28))
    require(counts[:6]==[root,root,root,0,ann,ann] and counts[6]==int(role) and (counts[7]>0)==bool(mode&2),"owner refs/annotations not balanced")
    d["counts"]=counts;d["completed"]=True
    (out/"result.json").write_text(json.dumps(d,indent=2,ensure_ascii=False),encoding="utf-8")
    return d
def main():
    p=argparse.ArgumentParser();p.add_argument("target",type=Path);p.add_argument("probe",type=Path);p.add_argument("out",type=Path);a=p.parse_args()
    a.out.mkdir(parents=True,exist_ok=False);ui=Win32()
    modes=[0,1,2,3,4,5,6,7,8,11,16,19]
    arms=[run(a.target.resolve(),a.probe.resolve(),a.out/f"{mode}-{client}","reduced",client,ui,mode) for mode in modes for client in ("native","managed")]
    result=dict(diagnostic_only=True,product_acceptance=False,strict_gate_unchanged=True,resource_test_ran=False,
        arms=[{k:d[k] for k in ("mode","client","role","tree_role","identity","exact_id","tree_count","action_verified")} for d in arms])
    (a.out/"summary.json").write_text(json.dumps(result,indent=2,ensure_ascii=False),encoding="utf-8");print(json.dumps(result,ensure_ascii=False))
if __name__=="__main__":main()
