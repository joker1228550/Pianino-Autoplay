"""Owned native modal comparative diagnostic. No application execution or acceptance."""
import argparse, ctypes as C, json, os, queue, subprocess, threading, time
from ctypes import wintypes as W
from pathlib import Path
from hashlib import sha256
from accessibility_window import Client
from diagnostic_handle_types import OwnedHandleTypes, calibrate_known_types
from portable_mixed_soak import Resources, resource_summary
from diagnostic_cycle_receipt import require

user=C.WinDLL("user32",use_last_error=True)
kernel=C.WinDLL("kernel32",use_last_error=True)
def api(dll,name,result,*types):
    f=getattr(dll,name); f.restype=result; f.argtypes=types; return f
ENUM=C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
enum=api(user,"EnumWindows",W.BOOL,ENUM,W.LPARAM)
pidof=api(user,"GetWindowThreadProcessId",W.DWORD,W.HWND,C.POINTER(W.DWORD))
ownerof=api(user,"GetWindow",W.HWND,W.HWND,W.UINT)
iswindow=api(user,"IsWindow",W.BOOL,W.HWND)
enabled=api(user,"IsWindowEnabled",W.BOOL,W.HWND)
classname=api(user,"GetClassNameW",C.c_int,W.HWND,W.LPWSTR,C.c_int)
child=api(user,"GetDlgItem",W.HWND,W.HWND,C.c_int)
post=api(user,"PostMessageW",W.BOOL,W.HWND,W.UINT,W.WPARAM,W.LPARAM)
openproc=api(kernel,"OpenProcess",W.HANDLE,W.DWORD,W.BOOL,W.DWORD)
close=api(kernel,"CloseHandle",W.BOOL,W.HANDLE)
getpid=api(kernel,"GetProcessId",W.DWORD,W.HANDLE)
class StandardClient(Client):
    script="t34_standard_reference_client.ps1"
def owner_pid(hwnd):
    p=W.DWORD(); require(pidof(hwnd,C.byref(p))!=0,"owned HWND vanished"); return p.value
def wc(hwnd):
    b=C.create_unicode_buffer(128); require(classname(hwnd,b,len(b))>0,"missing owned class"); return b.value
def wait(proc,pred,what):
    deadline=time.monotonic()+8
    while time.monotonic()<deadline:
        require(proc.poll() is None,"owned fixture exited: "+what)
        value=pred()
        if value:return value
        time.sleep(.025)
    raise ValueError("bounded wait: "+what)
def modal(pid,main):
    found=[]
    @ENUM
    def visit(hwnd,_):
        p=W.DWORD()
        if pidof(hwnd,C.byref(p)) and p.value==pid and hwnd!=main and ownerof(hwnd,4)==main:
            if wc(hwnd)=="PianinoT34StandardModal":found.append(hwnd)
        return True
    require(enum(visit,0),"enumeration failed")
    require(len(found)<2,"ambiguous owned modal")
    return found[0] if found else None

def run(exe, root, mode, round_index, commit):
    folder=root/f"round-{round_index}-{mode}"
    folder.mkdir()
    error=(folder/"fixture-stderr.txt").open("wb")
    proc=subprocess.Popen([str(exe)],stdout=subprocess.PIPE,stderr=error,cwd=folder)
    q=queue.Queue()
    def collect():
        for line in proc.stdout:q.put(line)
        q.put(None)
    reader=threading.Thread(target=collect,daemon=True);reader.start()
    def reply():
        raw=q.get(timeout=10)
        require(isinstance(raw,bytes) and 0<len(raw)<=4096 and raw.endswith(b"\n"),"missing fixture acknowledgement")
        with (folder/"fixture-transcript.jsonl").open("ab") as f:f.write(raw)
        return json.loads(raw)
    evidence=dict(schema="pianino.t34.standard-reference.v1",commit=commit,mode=mode,round=round_index,
                  pid=proc.pid,exe_sha256=sha256(exe.read_bytes()).hexdigest(),rows=[],transitions=[],clients=[],
                  diagnostic_only=True,custom_provider=False,studio_executed=False,full_T34_accepted=False,root_cause_proven=False,measurement_complete=False)
    handle=None; client=None
    try:
        start=reply();main=start["hwnd"]
        require(start["pid"]==proc.pid and owner_pid(main)==proc.pid and wc(main)=="PianinoT34StandardReference","wrong owned fixture")
        evidence["owner"]=main
        handle=openproc(0x00101410,False,proc.pid)
        require(handle and getpid(handle)==proc.pid,"wrong owned process resource handle")
        res=Resources(handle); types=OwnedHandleTypes(handle)
        evidence["calibration_before"]=calibrate_known_types()
        def sample():
            require(proc.poll() is None and getpid(handle)==proc.pid,"measurement PID changed")
            return dict(**res.sample(),handle_types=types.sample())
        def new_client(session):
            out=folder/f"client-{session}";out.mkdir()
            e=dict(commands=[]);evidence["clients"].append(e)
            return StandardClient(out,e,startup_timeout=45)
        def observe(cycle,phase):
            evidence["transitions"].append(dict(cycle=cycle,phase=phase,**sample()))
        if mode=="uia-read":client=new_client(1)
        observe(0,"baseline")
        for cycle in range(1,51):
            if cycle==26:
                observe(25,"before_exit")
                if client:client.finish();client=None
                observe(25,"after_exit")
                if mode=="uia-read":client=new_client(2)
                observe(25,"after_new_client")
            require(not modal(proc.pid,main) and enabled(main),"stale modal before open")
            require(post(main,0x8001,cycle,0),"fixture open refused")
            dialog=wait(proc,lambda:modal(proc.pid,main),"modal open")
            require(owner_pid(dialog)==proc.pid and ownerof(dialog,4)==main and not enabled(main),"not exact owned disabled-parent modal")
            def native_ok():
                require(owner_pid(dialog)==proc.pid and ownerof(dialog,4)==main,"modal owner changed while initializing")
                h=child(dialog,1)
                if not h or not enabled(h):
                    return None
                require(owner_pid(h)==proc.pid and wc(h).casefold()=="button","wrong native OK control")
                return h
            button=wait(proc,native_ok,"standard OK control initialized")
            if client:
                r=client.call(f"bind-{cycle}","bind-native-settings",hwnd=int(dialog),pid=proc.pid)
                require(r["result"]==dict(pid=proc.pid,class_name="PianinoT34StandardModal",hwnd=int(dialog)),"wrong UIA bind")
                r=client.call(f"inspect-{cycle}","inspect",id="1")
                v=r["result"]
                require(v["pid"]==proc.pid and v["id"]=="1" and v["class_name"].casefold()=="button" and
                        v["hwnd"]==int(button) and v["enabled"] is True and type(v["patterns"]) is list,"wrong owned UIA control read")
            require(post(button,0xf5,0,0),"native BM_CLICK refused")
            wait(proc,lambda:not iswindow(dialog) and enabled(main),"modal close")
            require(reply()==dict(cycle=cycle,reply=1) and not modal(proc.pid,main),"not actual OK return")
            time.sleep(.15)
            row=dict(index=cycle,pid=proc.pid,owner=main,modal=int(dialog),button=int(button),reply=1,
                     owner_enabled=bool(enabled(main)),modal_destroyed=not bool(iswindow(dialog)),**sample())
            require(row["owner_enabled"] and row["modal_destroyed"],"settled modal state")
            evidence["rows"].append(row)
        observe(50,"before_final_exit")
        if client:client.finish();client=None
        observe(50,"after_final_exit")
        evidence["calibration_after"]=calibrate_known_types()
        evidence["resources"]=resource_summary(evidence["rows"])
        require(post(main,0x10,0,0),"fixture close refused")
        evidence["process_exit"]=proc.wait(timeout=10)
        require(evidence["process_exit"]==0,"fixture exit failed")
        evidence["measurement_complete"]=True
    finally:
        if client:client.cleanup()
        if proc.poll() is None:proc.kill();proc.wait(timeout=10)
        if handle:close(handle)
        error.close()
        (folder/"receipt.json").write_text(json.dumps(evidence,allow_nan=False,indent=2)+"\n")

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("exe",type=Path);p.add_argument("output",type=Path);p.add_argument("commit")
    a=p.parse_args()
    a.output.mkdir()
    for round_index,arms in ((1,("native","uia-read")),(2,("uia-read","native"))):
        for mode in arms:run(a.exe.resolve(strict=True),a.output,mode,round_index,a.commit)
