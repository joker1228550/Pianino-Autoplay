"""Exact retained Portable: normal, non-CI launch with isolated process environment.
Two synthetic profiles, explicit native GUI file imports, independent scale settings,
close/reopen, no real user data, no game/audio, no production acceptance claim."""
import ctypes as C
from ctypes import wintypes as W
import hashlib,json,os,pathlib,struct,subprocess,sys,time
from accessibility_window import Client
from accessibility_receipt import require,tree
from browser_window import Win32,MAIN_CLASS

P=pathlib.Path
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def inventory(p):
    if not p.exists():return {}
    return {str(x.relative_to(p)).replace("\\","/"):sha(x) for x in sorted(p.rglob("*")) if x.is_file() and not x.is_symlink()}
def midi(path,n):
    track=bytes([0,0x90,n,72,0x60,0x80,n,0,0,0xff,0x2f,0])
    path.write_bytes(b"MThd"+struct.pack(">IHHH",6,0,1,96)+b"MTrk"+struct.pack(">I",len(track))+track)
def wait(pred,why,seconds=20):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        result=pred()
        if result:return result
        time.sleep(.08)
    raise RuntimeError("timeout: "+why)
def main():
    exe=P(sys.argv[1]).resolve(strict=True);out=P(sys.argv[2]);out.mkdir()
    private=out/"synthetic";private.mkdir()
    home=P(os.environ["LOCALAPPDATA"])/"PianinoStudio"
    actual_before=inventory(home)
    parent_env={k:v for k,v in os.environ.items() if not k.upper().startswith("PIANINO_")}
    ui=Win32()
    evidence=dict(diagnostic_only=True,production_acceptance=False,exe_sha256=sha(exe),sessions=[],default_profile_before=actual_before)
    paths={}
    for name,n in [("A",60),("B",64)]:
        root=private/name;root.mkdir()
        for sub in ("Local","Roaming","Temp"): (root/sub).mkdir()
        f=private/("QA-"+name+".mid");midi(f,n)
        paths[name]=(root,f)
    def session(name,label,scale,import_new):
        root,fixture=paths[name]
        folder=out/label;folder.mkdir()
        ev=dict(commands=[],label=label,profile=name,argv=[str(exe)])
        evidence["sessions"].append(ev)
        env=parent_env.copy()
        env.update(LOCALAPPDATA=str(root/"Local"),APPDATA=str(root/"Roaming"),TEMP=str(root/"Temp"),TMP=str(root/"Temp"))
        proc=subprocess.Popen([str(exe)],cwd=exe.parent,env=env,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        ev["pid"]=proc.pid
        client=None;handle=None
        try:
            hwnd=wait(lambda:next(iter(ui.find(proc,MAIN_CLASS)),None),"normal startup",25)
            require(proc.poll() is None,"normal process exited")
            handle=ui.open_process(0x00101000,False,proc.pid)
            require(handle and ui.process_id(handle)==proc.pid,"normal process identity")
            size=W.DWORD(32768);image=C.create_unicode_buffer(32768)
            require(ui.process_image(handle,0,image,C.byref(size)) and P(image.value).resolve()==exe,"wrong process image")
            ev["hwnd"]=int(hwnd)
            ui.foreground(hwnd)
            client=Client(folder,ev,startup_timeout=45)
            client.call("bind","bind",hwnd=int(hwnd),pid=proc.pid)
            def nodes(label,pred):
                def get():
                    require(proc.poll() is None and ui.is_window(hwnd),"normal owner exited")
                    r=client.call(label,"snapshot",allow_error=True)
                    if r.get("ok") is not True:return None
                    n=tree(r["result"],proc.pid)
                    return n if pred(n) else None
                return wait(get,label,20)
            def invoke(id):
                client.call(id,"invoke",id=id)
            nodes("home",lambda n:"home.controls" in n and "home.music" in n)
            invoke("home.controls")
            nodes("controls",lambda n:"controls.find" in n)
            invoke("controls.find")
            nodes("find",lambda n:n.get("controls.find",{}).get("value")=="")
            client.call("search appearance","set-value",id="controls.find",text="масштаб текст")
            nodes("result",lambda n:"controls.open-appearance" in n)
            invoke("controls.open-appearance")
            start=nodes("appearance",lambda n:"appearance.save" in n and "appearance.scales" in n)
            key="appearance.scale."+str(scale)
            ev["scale_before"]=start["appearance.scales"].get("selection")
            if import_new:
                client.call("select scale","select",id=key)
                nodes("scale chosen",lambda n:n.get("appearance.scales",{}).get("selection")==[key])
                invoke("appearance.save")
            else:
                require(ev["scale_before"]==[key],"saved scale not restored")
                # Back without changing the previously stored choice.
                invoke("appearance.cancel")
            nodes("controls after appearance",lambda n:"controls.cancel" in n and "appearance.save" not in n)
            invoke("controls.cancel")
            nodes("home after controls",lambda n:"home.music" in n)
            invoke("home.music")
            n=nodes("library",lambda n:"library.action.add" in n)
            rows=lambda n:[v for k,v in n.items() if k.startswith("library.song.")]
            if import_new:
                require(not rows(n),"new test profile library not empty")
                # The helper targets only this PID/HWND and confirms the real native picker.
                ps=folder/"chooser.ps1"
                # Existing helper deliberately expects >=2 files for library
                # tests. Derive only the filename formatter for one absolute
                # synthetic MIDI; preserve native owner/chooser checks.
                source=P(__file__).with_name("library_dialog.ps1").read_text(encoding="utf-8")
                substitutions=[
                    ('if (paths == null || (cover ? paths.Length != 1 : paths.Length < 2))','if (paths == null || paths.Length != 1)'),
                    ('if (cover) return paths[0];','if (cover || paths.Length == 1) return paths[0];'),
                ]
                for before,after in substitutions:
                    require(source.count(before)==1,"file dialog helper changed")
                    source=source.replace(before,after)
                helper=folder/"one-file-dialog.ps1"
                helper.write_text(source,encoding="utf-8")
                ev["dialog_helper_sha256"]=sha(helper)
                def quoted(p):return "'"+str(p).replace("'","''")+"'"
                ps.write_text("$ErrorActionPreference='Stop'\n. "+quoted(helper)+"\nInvoke-PianinoLibraryDialog -Process ([Diagnostics.Process]::GetProcessById("+str(proc.pid)+")) -Owner ([IntPtr]"+str(int(hwnd))+") -Paths @("+quoted(fixture)+") | ConvertTo-Json -Compress\n",encoding="utf-8")
                chooser=subprocess.Popen(["pwsh","-NoProfile","-NonInteractive","-File",str(ps)],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,encoding="utf-8",errors="replace")
                try:
                    invoke("library.action.add")
                    log,_=chooser.communicate(timeout=35)
                    (folder/"chooser.txt").write_text(log,encoding="utf-8")
                    require(chooser.returncode==0,"owned file dialog failed: "+log[-500:])
                finally:
                    if chooser.poll() is None:chooser.kill();chooser.wait()
                n=nodes("one imported song",lambda n:len(rows(n))==1)
            else:
                require(len(rows(n))==1,"previous import did not survive restart")
            ev["library_rows"]=[dict(id=v["automation_id"],name=v.get("name"),help=v.get("help")) for v in rows(n)]
            invoke("library.action.back")
            nodes("home after library",lambda n:"home.controls" in n)
            client.finish();client=None
            require(ui.post(hwnd,0x10,0,0),"normal close refused")
            require(proc.wait(timeout=15)==0,"normal close failed")
            ev["exit"]=0
            store=root/"Local/PianinoStudio/NeonPreview"
            ev["inventory"]=inventory(store)
            require("appearance-settings.v1" in ev["inventory"] and "Music/music.pnlib" in ev["inventory"],"normal stored profile missing expected files")
            return ev
        finally:
            if client is not None:client.cleanup()
            if handle:ui.close_handle(handle)
            if proc.poll() is None:proc.terminate();proc.wait(timeout=10)
    try:
        a=session("A","A-original",125,True)
        original_before=inventory(paths["A"][0])
        b=session("B","B-disposable",110,True)
        require(original_before==inventory(paths["A"][0]),"B mutated original A")
        b2=session("B","B-restart",110,False)
        require(original_before==inventory(paths["A"][0]),"B restart mutated original A")
        a2=session("A","A-restart",125,False)
        require(a["inventory"]["Music/music.pnlib"]==a2["inventory"]["Music/music.pnlib"] and b["inventory"]["Music/music.pnlib"]==b2["inventory"]["Music/music.pnlib"],"library changed across normal restart")
        require(a["inventory"]["Music/music.pnlib"]!=b["inventory"]["Music/music.pnlib"],"separate library identity not proven")
        require(a["inventory"]["appearance-settings.v1"]!=b["inventory"]["appearance-settings.v1"],"separate saved settings not proven")
        require(a["inventory"]["appearance-settings.v1"]==a2["inventory"]["appearance-settings.v1"] and b["inventory"]["appearance-settings.v1"]==b2["inventory"]["appearance-settings.v1"],"reopened settings changed")
        require(actual_before==inventory(home),"normal host default profile touched")
        evidence["passed"]=True
    finally:
        evidence["default_profile_after"]=inventory(home)
        (out/"isolation.json").write_text(json.dumps(evidence,indent=2,ensure_ascii=False),encoding="utf-8")
if __name__=="__main__":main()
