"""Stock-button semantic capability only. No resource test or product acceptance."""
import argparse, hashlib, json, re, subprocess, time
from pathlib import Path
from ctypes import wintypes as W
import ctypes as C
from browser_window import Win32
from accessibility_receipt import require
CLASS="Pianino.NativeSearch.Root";METRIC=0x8001
def wait(fn):
    deadline=time.monotonic()+8
    while time.monotonic()<deadline:
        x=fn()
        if x:return x
        time.sleep(.02)
    raise ValueError("owned window/action timeout")
def run(target,query,folder,mode,ui):
    folder.mkdir();d=dict(mode=mode,root_provider=bool(mode&1),paint=bool(mode&2),annotation=bool(mode&4))
    with (folder/"target.log").open("wb") as log:
        proc=subprocess.Popen([str(target),str(mode)],stdout=log,stderr=subprocess.STDOUT);d["pid"]=proc.pid
        hwnd=None
        try:
            roots=wait(lambda:ui.find(proc,CLASS));require(len(roots)==1,"duplicate owned window");hwnd=roots[0]
            def metric(i):
                require(proc.poll() is None and ui.find(proc,CLASS)==[hwnd],"owned window changed")
                return ui.message(hwnd,METRIC,i)
            child=wait(lambda:metric(1));d["hwnd"]=int(hwnd);d["child"]=child
            require(metric(0)==mode and metric(3)==int(bool(mode&4)) and metric(2)==0,"mode/initial counters differ")
            if mode&2:wait(lambda:metric(4))
            style=ui.user.GetWindowLongPtrW;style.argtypes=[W.HWND,C.c_int];style.restype=C.c_ssize_t
            d["style"]=int(style(child,-16));require(d["style"]&15==0 and ui.visible(child),"not a visible stock BS_PUSHBUTTON")
            p=subprocess.run([str(query),str(int(hwnd)),str(child),str(proc.pid)],capture_output=True,timeout=40)
            (folder/"probe.stdout").write_bytes(p.stdout);(folder/"probe.stderr").write_bytes(p.stderr)
            d["query_exit"]=p.returncode
            require(p.returncode==0,"native probe failed; no capability result")
            proof=json.loads(p.stdout);d["raw"]=proof
            direct=proof["direct"]
            require(direct["hwnd"]==child and direct["pid"]==proc.pid and proof["root"]["pid"]==proc.pid,"direct/root identity mismatch")
            role=direct["type"]==50000 and direct["invoke"] and direct["enabled"] and not direct["offscreen"]
            require(role==proof["attempted"],"unexpected attempt")
            if role:
                require(proof["invoke_hr"]==0,"actual Invoke HRESULT failed")
                wait(lambda:metric(2)==1)
            time.sleep(.15)
            require(metric(2)==int(role),"action not exactly once")
            d["actions"]=metric(2);d["paint_count"]=metric(4)
            matches=proof["matches"]
            d["direct_role"]=role
            d["tree_role"]=len(matches)==1 and matches[0]==direct and role
            d["exact_id"]=d["tree_role"] and direct["id"]=="controls.find" and proof["exact_id_count"]==1
            require(ui.post(hwnd,0x10,0,0),"normal quit post refused")
            require(proc.wait(timeout=10)==0 and not ui.is_window(hwnd),"unclean target exit")
            d["target_exit"]=proc.returncode
        finally:
            if proc.poll() is None:
                if hwnd:ui.post(hwnd,0x10,0,0)
                try:proc.wait(timeout=10)
                except subprocess.TimeoutExpired:proc.kill();proc.wait(timeout=10)
            (folder/"result.json").write_text(json.dumps(d,indent=2,ensure_ascii=False),encoding="utf-8")
    m=re.fullmatch(r"final (\d+) (\d+) (\d+) (\d+) (\d+) (\d+) (\d+) (\d+)\s*",(folder/"target.log").read_text(encoding="utf-8"))
    require(m is not None,"missing final refs")
    refs=list(map(int,m.groups()));root=int(bool(mode&1));annotation=int(bool(mode&4))
    require(refs[:6]==[root,root,root,0,annotation,annotation] and refs[6]==d["actions"],"final application counters not balanced")
    require((refs[7]>0)==bool(mode&2),"paint toggle not actually exercised")
    d["final"]=refs;d["completed"]=True
    (folder/"result.json").write_text(json.dumps(d,indent=2,ensure_ascii=False),encoding="utf-8")
    return d
def main():
    ap=argparse.ArgumentParser();ap.add_argument("target",type=Path);ap.add_argument("query",type=Path);ap.add_argument("out",type=Path);a=ap.parse_args()
    a.out.mkdir(parents=True,exist_ok=False)
    ui=Win32()
    arms=[run(a.target.resolve(),a.query.resolve(),a.out/f"mode-{mode}",mode,ui) for mode in range(8)]
    summary=dict(diagnostic_only=True,strict_gate_unchanged=True,product_acceptance=False,resource_test_ran=False,
        target_sha=hashlib.sha256(a.target.read_bytes()).hexdigest(),query_sha=hashlib.sha256(a.query.read_bytes()).hexdigest(),
        arms=[dict(mode=d["mode"],role=d["direct_role"],tree_role=d["tree_role"],exact_id=d["exact_id"],id=d["raw"]["direct"]["id"],type=d["raw"]["direct"]["type"],pattern=d["raw"]["direct"]["invoke"],actions=d["actions"],tree_count=len(d["raw"]["matches"])) for d in arms])
    (a.out/"summary.json").write_text(json.dumps(summary,indent=2,ensure_ascii=False),encoding="utf-8");print(json.dumps(summary,ensure_ascii=False))
if __name__=="__main__":main()
