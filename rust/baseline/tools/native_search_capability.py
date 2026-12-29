"""Strict feasibility gate for hybrid native search; no resource cycles before exact UIA contract."""
import argparse, ctypes as C, json, subprocess, time, hashlib
from pathlib import Path
from ctypes import wintypes as W
from accessibility_window import Client
from accessibility_receipt import require
from browser_window import Win32
from portable_mixed_soak import Resources,resource_summary
from diagnostic_handle_types import OwnedHandleTypes,calibrate_known_types
import statistics

CLASS="Pianino.NativeSearch.Root"
MODAL="Pianino.Neon.Diagnostics"
METRIC=0x8001
OPEN_LATER=0x8005
FIND="controls.find"
RESULT="controls.open-diagnostics"
QUERY="диагностика отчёт"

def wait(fn,label,seconds=8):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        x=fn()
        if x:return x
        time.sleep(.02)
    raise ValueError(label)

def raw(root,child,pid,folder,label):
    script=Path(__file__).with_name("native_search_raw_uia.ps1")
    p=subprocess.run(["powershell.exe","-NoLogo","-NoProfile","-NonInteractive","-Mta","-File",str(script),
                      "-Owner",str(root),"-PidExpected",str(pid),"-Child",str(child)],
                     capture_output=True,timeout=30)
    (folder/f"{label}-raw.stdout").write_bytes(p.stdout)
    (folder/f"{label}-raw.stderr").write_bytes(p.stderr)
    require(p.returncode==0,"actual independent native HWND/tree UIA readback failed")
    d=json.loads(p.stdout.decode("utf-8-sig"))
    (folder/f"{label}-raw.json").write_text(json.dumps(d,indent=2,ensure_ascii=False),encoding="utf-8")
    return d

def exact(d,semantic,native,role,pattern):
    require(d["root"]["automation_id"]=="pianino.studio","hybrid root identity changed")
    direct=d["direct"];tree=d["tree"]
    require(direct["hwnd"]==native and direct["automation_id"]==semantic,
            f"native annotation not exposed as exact UIA AutomationId: {direct}")
    found=[r for r in tree if r["automation_id"]==semantic]
    require(len(found)==1 and found[0]["hwnd"]==native and found[0]["control_type"]==role
            and pattern in found[0]["patterns"] and not found[0]["offscreen"],
            "custom root tree lacks exactly one actual native child with required identity/pattern")
    require(len({tuple(r["runtime"]) for r in tree})==len(tree),"duplicate root child identity")

def apply_screen(rows,cold):
    require(len(rows)==100 and [x["index"] for x in rows]==list(range(1,101)),"wrong fixed actual cycles")
    ms=rows[50:];keys=("handles","gdi","user_objects","private_bytes")
    windows=[{k:statistics.median(r[k] for r in ms[i:i+10]) for k in keys} for i in range(0,50,10)]
    first,last=windows[0],windows[-1]
    violations=[(i+1,k,w[k],first[k]) for i,w in enumerate(windows) for k in keys[:3] if w[k]>first[k]]
    return dict(windows=windows,violations=violations,original=resource_summary(rows),
                cold_growth=(last["private_bytes"]-cold["private_bytes"])/cold["private_bytes"],
                measured_growth=(last["private_bytes"]-first["private_bytes"])/first["private_bytes"],
                strict_v2_short=not violations and last["private_bytes"]*10<=cold["private_bytes"]*11 and
                last["private_bytes"]*10<=first["private_bytes"]*11)

def failure(r,kind):
    h=r.get("hresult");name=r.get("error","")
    cases={"stale":("ElementNotAvailableException",0x80040201),
           "disabled":("ElementNotEnabledException",0x80040200),
           "invalid":("ArgumentException",0x80070057)}
    typ,code=cases[kind]
    require(r.get("ok") is False and (name.endswith(typ) or isinstance(h,int) and (h&0xffffffff)==code),
            f"native UIA {kind} contract changed: {r}")

def keyboard(hwnd,ui,vk):
    # One owned foreground target only, real OS queue injection on CI desktop,
    # no user PC or retry. Not physical IME/keyboard acceptance.
    require(ui.get_foreground()==hwnd,"keyboard target is not owner foreground")
    class KEYBDINPUT(C.Structure):
        _fields_=[("wVk",W.WORD),("wScan",W.WORD),("dwFlags",W.DWORD),("time",W.DWORD),("extra",C.c_size_t)]
    class MOUSEINPUT(C.Structure):
        _fields_=[("dx",W.LONG),("dy",W.LONG),("data",W.DWORD),("flags",W.DWORD),("time",W.DWORD),("extra",C.c_size_t)]
    class HARDWAREINPUT(C.Structure):
        _fields_=[("msg",W.DWORD),("lo",W.WORD),("hi",W.WORD)]
    class VALUE(C.Union):
        _fields_=[("ki",KEYBDINPUT),("mi",MOUSEINPUT),("hi",HARDWAREINPUT)]
    class INPUT(C.Structure):
        _fields_=[("type",W.DWORD),("u",VALUE)]
    values=(INPUT*2)()
    for i in range(2):
        values[i].type=1;values[i].u.ki=KEYBDINPUT(vk,0,2 if i else 0,0,0)
    send=ui.user.SendInput
    send.argtypes=[W.UINT,C.POINTER(INPUT),C.c_int];send.restype=W.UINT
    require(send(2,values,C.sizeof(INPUT))==2,"actual OS keyboard injection refused")

def main():
    p=argparse.ArgumentParser();p.add_argument("exe",type=Path);p.add_argument("out",type=Path)
    a=p.parse_args();a.out.mkdir(parents=True,exist_ok=False);exe=a.exe.resolve()
    e=dict(diagnostic_only=True,product_acceptance=False,stage="startup",cycles=[],clients=[],
           exe_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),criterion_unchanged=True)
    ui=Win32();client=None;handle=None;host=None
    with (a.out/"target.log").open("wb") as log:
        proc=subprocess.Popen([str(exe)],stdout=log,stderr=subprocess.STDOUT);e["pid"]=proc.pid
        try:
            roots=wait(lambda:ui.find(proc,CLASS),"visible native root not found")
            require(len(roots)==1,"duplicate owner");host=roots[0];e["owner"]=int(host)
            def owned():
                require(proc.poll() is None and ui.find(proc,CLASS)==[host],"owned root changed")
            def metric(i):
                owned()
                return ui.message(host,METRIC,i)
            def start(n):
                d=a.out/f"client-{n}";d.mkdir()
                c=dict(commands=[]);e["clients"].append(c)
                return Client(d,c,startup_timeout=45,command_limit=8192 if n==1 else 256)
            find=metric(2);require(find and metric(8)==1 and metric(9)==0,"native Find annotation refused")
            e["stage"]="native-identity"
            d=raw(int(host),find,proc.pid,a.out,"idle")
            e["idle_identity"]=d
            exact(d,FIND,find,50000,10000)
            client=start(1)
            client.call("root_bind","bind",hwnd=int(host),pid=proc.pid)
            idle=client.call("find_button","node",id=FIND)["result"]
            require(idle["control_type"]==50000 and idle["native_window_handle"]==find and 10000 in idle["patterns"],"Find button contract")
            client.call("find_invoke","invoke",id=FIND)
            wait(lambda:metric(1)==1 and metric(3)!=0,"actual Find transition failed")
            require(not ui.is_window(find) and metric(2)==0,"old button ghost")
            edit=metric(3)
            e["stage"]="native-edit-identity"
            d=raw(int(host),edit,proc.pid,a.out,"edit")
            e["edit_identity"]=d;exact(d,FIND,edit,50004,10002)
            client.call("edit_focus","focus",id=FIND)
            node=client.call("edit_initial","node",id=FIND)["result"]
            require(node["value"]=="" and node["focused"] and node["native_window_handle"]==edit,
                    "actual edit focus/Value parity absent")
            client.call("search_query","set-value",id=FIND,text=QUERY)
            wait(lambda:metric(4)!=0,"actual native query result failed")
            require(metric(5)==metric(6)==0,"old result ghost")
            result=metric(4)
            e["stage"]="native-result-identity"
            d=raw(int(host),result,proc.pid,a.out,"result")
            e["result_identity"]=d;exact(d,RESULT,result,50000,10000)
            # Old custom ValuePattern requires malformed data refusal, not
            # successful UIA return followed by silently restoring/truncating.
            e["stage"]="native-invalid-value-contract"
            for label,text in (("too_long","я"*65),("control_character","bad\nquery")):
                response=client.call(label,"set-value",id=FIND,text=text,allow_error=True)
                e[label]=response
                current=client.call(label+"_readback","node",id=FIND)["result"]
                require(current["value"]==QUERY,"invalid input changed query")
                failure(response,"invalid")
            e["stage"]="native-keyboard-modal"
            kept=client.call("retain_result","keep",id=RESULT,key="old-result")["result"]
            require(kept["retained_invoke"],"old actual Invoke absent")
            # Native Enter opens selected result. Modal must be a real HWND.
            client.call("edit_focus_again","focus",id=FIND)
            keyboard(host,ui,0x0d)
            modal=wait(lambda:metric(7),"keyboard Enter did not open actual modal")
            require(ui.is_window(modal) and not ui.enabled(host) and metric(11)==1,"modal owner guard")
            before=metric(13)
            ui.message(host,0x10)
            require(metric(13)==before+1 and ui.is_window(modal),"disabled owner WM_CLOSE escaped")
            client.call("modal_bind","bind-native-settings",hwnd=modal,pid=proc.pid)
            client.call("modal_close","invoke",id="114")
            wait(lambda:metric(7)==0 and ui.enabled(host) and metric(12)==1,"modal close/owner return")
            require(not ui.is_window(modal) and not ui.is_window(result) and not ui.is_window(edit),"retired native ghost")
            failure(client.call("old_result_refused","retained-invoke",key="old-result",allow_error=True),"stale")
            client.call("owner_again","bind",hwnd=int(host),pid=proc.pid)
            client.call("reenter_search","invoke",id=FIND)
            wait(lambda:metric(1)==1,"second Find")
            client.call("search_focus","focus",id=FIND)
            keyboard(host,ui,0x1b)
            wait(lambda:metric(1)==0 and metric(2)!=0,"keyboard Escape did not return idle")
            e["stage"]="capability-completed"
            e["parity_passed"]=True
            # Only after all capability controls pass, measure the fixed short
            # screen. Do not treat this synthetic route as product acceptance.
            handle=ui.open_process(0x00101410,False,proc.pid)
            require(handle and ui.process_id(handle)==proc.pid,"owned process handle")
            resources=Resources(handle);types=OwnedHandleTypes(handle)
            def sample():return dict(**resources.sample(),handle_types=types.sample())
            cal=calibrate_known_types();e["calibration_before"]=cal
            for i in range(1,101):
                if i==76:
                    client.finish();client=start(2)
                    client.call("owner_bind_second","bind",hwnd=int(host),pid=proc.pid)
                client.call(f"find_{i}","invoke",id=FIND)
                wait(lambda:metric(1)==1 and metric(3)!=0,"actual search open")
                client.call(f"query_{i}","set-value",id=FIND,text=QUERY)
                wait(lambda:metric(4)!=0,"actual result")
                oldresult=metric(4)
                if i==1:e["cold"]=sample()
                guard=i%10==0
                if guard:
                    client.call(f"keep_{i}","keep",id=RESULT,key=f"old-{i}")
                client.call(f"open_{i}","invoke",id=RESULT)
                modal=wait(lambda:metric(7),"actual modal open")
                require(not ui.enabled(host) and ui.is_window(modal),"modal guard absent")
                if guard:
                    old=metric(13);ui.message(host,0x10)
                    require(metric(13)==old+1 and ui.is_window(modal),"disabled owner guard")
                client.call(f"modal_bind_{i}","bind-native-settings",hwnd=modal,pid=proc.pid)
                client.call(f"close_{i}","invoke",id="114")
                wait(lambda:metric(7)==0 and ui.enabled(host),"actual modal close")
                require(not ui.is_window(modal) and not ui.is_window(oldresult),"retired native ghost")
                if guard:failure(client.call(f"stale_{i}","retained-invoke",key=f"old-{i}",allow_error=True),"stale")
                client.call(f"owner_{i}","bind",hwnd=int(host),pid=proc.pid)
                time.sleep(.15)
                r=sample();r.update(index=i,pid=proc.pid,owner=int(host),owner_guard=guard,
                                    phase="warmup" if i<=50 else "measured")
                e["cycles"].append(r)
                with (a.out/"cycles.jsonl").open("a",encoding="utf-8") as f:f.write(json.dumps(r)+"\n")
            e["resources"]=apply_screen(e["cycles"],e["cold"])
            e["calibration_after"]=calibrate_known_types()
            require(cal==e["calibration_after"] and cal.get("status")=="observed","same-run calibration")
            e["stage"]="measured"
        except BaseException as err:
            e["error"]=type(err).__name__+": "+str(err)
            raise
        finally:
            if client is not None:
                try:client.finish()
                except Exception:pass
            if handle:ui.close_handle(handle)
            if proc.poll() is None and host:
                try:
                    m=ui.message(host,METRIC,7)
                    if m and ui.is_window(m):
                        ui.post(m,0x10,0,0);wait(lambda:not ui.is_window(m),"close proof modal")
                    ui.post(host,0x10,0,0);proc.wait(timeout=10)
                except Exception:pass
            if proc.poll() is None:proc.terminate();proc.wait(timeout=10)
            e["target_exit"]=proc.returncode
            (a.out/"result.json").write_text(json.dumps(e,ensure_ascii=False,indent=2),encoding="utf-8")
            print(json.dumps(dict(stage=e["stage"],cycles=len(e["cycles"]),target_exit=e["target_exit"],
                                  parity_passed=e.get("parity_passed",False),error=e.get("error")),ensure_ascii=False))
    print(json.dumps(e["resources"],sort_keys=True))
    require(e["resources"]["strict_v2_short"],"native candidate resource screen failed")

if __name__=="__main__":main()
