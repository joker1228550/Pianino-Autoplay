"""Exercise inactive skill import exclusively in a temporary local app profile."""
import os
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import shutil

from skill_window import Window, stage, check


class Home(Window):
    def __init__(self, exe, local, source, target):
        self.hwnd=None
        self.process=subprocess.Popen([exe,"--ci","--extended-keys"],cwd=exe.parent,
            env=dict(os.environ,LOCALAPPDATA=str(local),APPDATA=str(local),
                     PIANINO_OLD_APP=str(source),PIANINO_STAGING=str(target),
                     PIANINO_DIRECT_CLIENT_FRAME=str(local/"direct.bgra"),
                     PIANINO_CLIENT_FRAME=str(local/"client.bgra")))

    def choose(self):
        self.wait(self.locate,"home window")
        self.message(self.hwnd,7)
        self.wait(lambda:self.metric(315)==1,"home")
        for _ in range(7):
            self.tap(9)
        self.tap(13)
        self.wait(lambda:self.metric(317)==1,"open transfer")
        # Shared import_area uses 920 logical pixels and tabs at y=top.
        w,h=self.geometry()["client"]
        scale=min(1.,w/850,h/500)
        width=min(round(w/scale)-72,920)
        left=(round(w/scale)-width)//2
        top=(round(h/scale)-520)//2+78
        for x,y in [(left+width-100,top+20),(left+width//2,top+385)]:
            point=(round(y*scale)<<16)|round(x*scale)
            self.message(self.hwnd,0x201,1,point)
            self.message(self.hwnd,0x202,0,point)
        check(self.metric(323)==2,"skill tab")
        # Focus moved to Source. Choose source, destination, skip Back.
        for key in [13,9,13,9,9,13]:
            self.tap(key)
        self.wait(lambda:self.metric(319)==1,"confirmation")


def exercise(work, package, sha, source, debug=None):
    base=work/"staged"
    stage(package,base,sha,source)
    exe=base/"Pianino_Studio.exe"
    if debug:
        isolated=work/"build"
        isolated.mkdir()
        shutil.copyfile(base/"bank.bin",isolated/"bank.bin")
        for name in ("pianino-profile.exe","pianino-neon.exe"):
            shutil.copyfile(Path(debug)/name,isolated/name)
        exe=isolated/"pianino-neon.exe"
    local, origin, out = (work/d for d in ("user","оригинал","копия"))
    for d in (local,origin,out):
        d.mkdir()
    profile="neon-performance3187.json"
    original=origin/profile
    receipt=Path("rust/progress/Studio-3187-20261216-skills.json")
    ref=json.loads(receipt.read_bytes())["profiles"]["stable"]
    content=b"\xef\xbb\xbf"+json.dumps(ref).encode()
    original.write_bytes(content)
    (origin/"other.txt").write_bytes(b"unrelated")
    target=out/"PianinoSkills"/profile
    with Home(exe,local,origin,out) as app:
        app.choose()
        check(not list(out.iterdir()),"write before confirmation")
        app.tap(27)
        check(app.metric(319)==0 and not list(out.iterdir()),"discarded plan published")
        w,h=app.geometry()["client"]
        scale=min(1.,w/850,h/500)
        width=min(round(w/scale)-72,920)
        pt=(round(((round(h/scale)-520)//2+78+385)*scale)<<16)|round(w/2+(width/2-132)*scale)
        app.message(app.hwnd,0x201,1,pt)
        check(app.metric(319)==1,"second confirmation")
        app.tap(13)
        app.wait(lambda:app.metric(318)==0,"worker complete")
        check(app.metric(320)==0 and app.metric(321)==1 and target.is_file(),"failed to import")
        check(list(target.parent.iterdir())==[target] and target.read_bytes()==content,"copy scope")
        app.tap(27)
    for why,data in [("collision",content),("incompatible",b'{"Schema":1,"Layout":"studio"}')]:
        if why=="incompatible":
            out=work/"reject"
            out.mkdir()
            original.write_bytes(data)
        with Home(exe,local,origin,out) as app:
            app.choose()
            app.tap(13)
            app.wait(lambda:app.metric(318)==0,"refusal")
            check(app.metric(320)==1 and app.metric(321)==0,"accepted "+why)
            check(original.read_bytes()==data and target.read_bytes()==content,"changed source or destination")
            if why=="incompatible":
                check(not list(out.iterdir()),"left a rejected copy")
            app.tap(27)
    check(not list(local.rglob(profile)),"silently applied")
    print("NEON_IMPORT_PASS",hashlib.sha256(content).hexdigest(),"preview, cancel, copy, collision, incompatible")


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Path(tmp),Path(sys.argv[1]),*sys.argv[2:])
