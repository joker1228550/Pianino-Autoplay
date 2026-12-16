"""Check profile choice, replacement and cancellation in an owned Windows client."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from import_skill_window import Home
from skill_window import Window, stage, check, midi, read, C, W, api
from recognition_window import post


def native(app, path=None):
    # Post rather than send: the file chooser runs a nested UI loop.
    check(post(app.hwnd,0x100,0x25,1),"open native chooser")
    helper = Path("rust/baseline/tools/library_dialog.ps1").resolve()
    command = """
    $ErrorActionPreference = 'Stop'
    . $env:PN_HELPER
    $proc = Get-Process -Id ([int]$env:PN_PID)
    $owner = [IntPtr]([long]$env:PN_OWNER)
    if ($env:PN_INPUT) {
        $r = Invoke-PianinoLibraryDialog -Process $proc -Owner $owner -Skill -Paths @($env:PN_INPUT)
    } else {
        $r = Invoke-PianinoLibraryDialog -Process $proc -Owner $owner -Skill -Cancel
    }
    if (!$r.owner_verified -or !$r.system_dialog) { throw 'owner' }
    Write-Output "OWNED_PICKER_PASS $($r.command)"
    """
    subprocess.run(["pwsh","-NoProfile","-NonInteractive","-Command",command],
                   env=dict(os.environ,PN_PID=str(app.process.pid),PN_OWNER=str(app.hwnd),
                   PN_INPUT=str(path) if path else "",PN_HELPER=str(helper)),timeout=35,check=True)
    app.message(app.hwnd,0x101,0x25,0xc0000001)


def focus(app):
    app.wait(app.locate,"owned client")
    app.message(app.hwnd,7)
    check(app.metric(29)==1,"must start fixed")


def button(app,x):
    w,h = app.geometry()["client"]
    scale = min(1.,w/850,h/500)
    point = ((h-round(56*scale))<<16) | round(x*scale)
    app.message(app.hwnd,0x201,1,point)
    app.message(app.hwnd,0x202,0,point)


def check_state(app,page,offset):
    check((app.metric(400),app.metric(404))==(page,offset),
          f"expected {page}/{offset}, got {app.metric(400)}/{app.metric(404)}")


def finish(app,history,count):
    app.tap(0x71)
    app.wait(lambda:app.phase()=="Playing" and app.metric(57)==20125, "selected offset")
    app.wait(lambda:app.phase()=="Finished","song finish")
    app.wait(lambda:history.is_file() and len(read(history)[1]["Recent"])==count,"saved record")
    return read(history)[1]


def panels(app, work):
    from portable_practice import pressure
    os.environ["PN_TIMING_DIR"]=str(work)
    for key, page, label in [(None,1,"skill_ready"),(0x25,5,"skill_file"),(0x27,6,"skill_reset")]:
        def enter():
            app.open_test()
            if key:
                app.tap(key)
            check_state(app,page,20125)
        def cancel():
            app.tap(27)
            check_state(app,0,20125)
        pressure(app,label,50,enter,cancel)
    os.environ.pop("PN_TIMING_DIR")


def exercise(work, package, sha, source, debug=None):
    folder = work/"staged"
    stage(package,folder,sha,source)
    exe = folder/"Pianino_Studio.exe"
    if debug:
        isolated = work/"debug"
        isolated.mkdir()
        shutil.copyfile(folder/"bank.bin",isolated/"bank.bin")
        for file in ("pianino-profile.exe","pianino-neon.exe"):
            shutil.copyfile(Path(debug)/file,isolated/file)
        exe = isolated/"pianino-neon.exe"
    os.environ.update(PIANINO_DIRECT_CLIENT_FRAME=str(work/"direct.bgra"),
                      PIANINO_CLIENT_FRAME=str(work/"client.bgra"))
    frames = Path("selection-frames")
    frames.mkdir()
    local,src,out = [work/name for name in ("данные","музыкант","экспорт")]
    for directory in (local,src,out):
        directory.mkdir()
    old = json.loads(Path("rust/progress/Studio-3187-20261216-skills.json").read_bytes())
    filename = "neon-performance3187.json"
    raw = b"\xef\xbb\xbf"+json.dumps(old["profiles"]["stable"]).encode()
    (src/filename).write_bytes(raw)
    with Home(exe,local,src,out) as home:
        home.choose()
        home.tap(13)
        home.wait(lambda:home.metric(318)==0 and home.metric(321)==1,"inactive transfer")
        home.tap(27)
    imported = out/"PianinoSkills"/filename
    check(imported.read_bytes()==raw,"different import")
    song = local/"Два аккорда.mid"
    song.write_bytes(midi(100,190))
    history = local/"takes/Records/neon-performance-results3187.json"
    # Use the real file chooser for both cancellation and a successful open.
    os.environ["PIANINO_SKILL_NATIVE"]="1"
    with Window(exe,local,song,100) as app:
        focus(app)
        app.open_test()
        native(app)
        check_state(app,1,-1)
        native(app,imported)
        check_state(app,5,-1)
        print("SELECT_FRAME",json.dumps(app.capture(frames/"imported.png")),flush=True)
        app.tap(13)
        check_state(app,0,20125)
        check(not history.exists(),"selection created attempt")
        first = finish(app,history,1)
        expected = old["cases"]["chords-100.mid/100/1/4"][0]
        check(first["Recent"][0]["Chart"]==expected,"different imported key")
    os.environ.pop("PIANINO_SKILL_NATIVE")
    pending = work/"черновик.json"
    pending.write_bytes(raw)
    os.environ["PIANINO_SKILL_INPUT"]=str(pending)
    prior = history.read_bytes()
    with Window(exe,local,song,100,imported) as app:
        focus(app)
        resize=api("SetWindowPos",W.BOOL,W.HWND,W.HWND,C.c_int,C.c_int,C.c_int,C.c_int,W.UINT)
        check(resize(app.hwnd,None,0,0,880,554,0x16),"resize")
        app.open_test()
        print("SELECT_FRAME",json.dumps(app.capture(frames/"active.png")),flush=True)
        app.tap(27)
        panels(app,work)
        app.open_test()
        button(app,290)
        check_state(app,5,20125)
        app.tap(27)
        check_state(app,0,20125)
        app.open_test()
        app.tap(0x25)
        check_state(app,5,20125)
        app.message(app.hwnd,8)
        app.message(app.hwnd,7)
        check_state(app,0,20125)
        app.open_test()
        app.tap(0x25)
        app.message(app.hwnd,0x219,7)
        check_state(app,0,20125)
        app.open_test()
        for changed in (json.dumps(old["profiles"]["rolled"]).encode(),None):
            pending.write_bytes(raw)
            app.tap(0x25)
            check_state(app,5,20125)
            if changed:
                pending.write_bytes(changed)
            else:
                pending.unlink()
            app.tap(13)
            check_state(app,1,20125)
            check(app.metric(405)==1,"missing stale error")
        for data in (b"{}",b"x"*131073,b"\xff",json.dumps(dict(old["profiles"]["stable"],Layout="studio")).encode()):
            pending.write_bytes(data)
            app.tap(0x25)
            check_state(app,1,20125)
            check(app.metric(405)==1 and pending.read_bytes()==data,"invalid file mutated or accepted")
        pending.write_bytes(raw)
        app.tap(0x27)
        check_state(app,6,20125)
        print("SELECT_FRAME",json.dumps(app.capture(frames/"baseline.png")),flush=True)
        app.tap(27)
        check_state(app,0,20125)
        app.open_test()
        button(app,460)
        check_state(app,6,20125)
        app.primary()
        check_state(app,0,-1)
        check(history.read_bytes()==prior,"history changed during preview")
        app.tap(0x71)
        app.wait(lambda:app.phase()=="Playing" and app.metric(57)==0,"reset baseline")
        app.tap(0x73)
        app.wait(lambda:app.phase()=="Stopped","stop")
    check(history.read_bytes()==prior,"stop created a record")
    song.write_bytes(midi(100,191))
    os.environ["PIANINO_SKILL_INPUT"]=str(imported)
    with Window(exe,local,song,100) as app:
        focus(app)
        check_state(app,0,-1)
        app.open_test()
        app.tap(0x25)
        app.primary()
        check_state(app,0,20125)
        current=finish(app,history,2)
        keys=[item["Chart"] for item in current["Recent"]]
        check(keys[1]==expected and keys[0]!=expected and
              {x["Chart"] for x in current["Records"]}==set(keys),"edited song merged with old record")
    check(imported.read_bytes()==(src/filename).read_bytes()==raw and
          song.read_bytes()==midi(100,191),"input changed")
    print("PROFILE_SELECTION_PASS",json.dumps(dict(keys=keys,sha256=hashlib.sha256(raw).hexdigest(),
          mode="debug" if debug else "zip",physical_input=False)),flush=True)


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as temp:
        exercise(Path(temp),Path(sys.argv[1]),*sys.argv[2:])
