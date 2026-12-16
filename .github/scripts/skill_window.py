"""Drive only the owned Neon window with real elapsed time, no clock mutation."""
import json
from pathlib import Path
import shutil
import sys
import tempfile
import time

from compare_charts import Attempt, check, midi, stage
from portable_practice import C, W, api, get_client, get_dpi
from portable_ranked import read


class Window(Attempt):
    def geometry(self):
        rect = W.RECT()
        check(get_client(self.hwnd, C.byref(rect)) and get_dpi(self.hwnd)==96, "unexpected DPI")
        return {"client":[rect.right,rect.bottom]}

    def capture(self, path):
        import base64
        import hashlib
        import os
        from collections import Counter
        from recognition_window import high_contrast, png_bytes
        width,height = self.geometry()["client"]
        target = Path(os.environ["PIANINO_DIRECT_CLIENT_FRAME"])
        source = Path(os.environ["PIANINO_CLIENT_FRAME"])
        check(self.message(self.hwnd,0x815a)==1, "owned client did not draw")
        raw, src = target.read_bytes(),source.read_bytes()
        check(len(raw)==len(src)==width*height*4 and
              all(raw[k::4]==src[k::4] for k in range(3)), "RGB mismatch")
        target.unlink()
        source.unlink()
        high = high_contrast()
        rgb = bytearray(width*height*3)
        rgb[0::3],rgb[1::3],rgb[2::3] = raw[2::4],raw[1::4],raw[0::4]
        colors = Counter(zip(rgb[0::3],rgb[1::3],rgb[2::3]))
        print("PALETTE",path.name,width,height,len(colors),colors.most_common(10),flush=True)
        # Small view of the isolated test client only, for manual visual QA.
        small = b"".join(rgb[(y*width+x)*3:(y*width+x)*3+3]
                         for y in range(0,height,2) for x in range(0,width,2))
        data = png_bytes((width+1)//2,(height+1)//2,small)
        print("FRAME_VIEW",path.name,base64.b64encode(data).decode(),flush=True)
        check(width>=640 and height>=400 and len(colors)>=16 and
              sum(n for (r,g,b),n in colors.items() if g>180 and b>150 and r<135)>40 and
              sum(n for (r,g,b),n in colors.items() if min(r,g,b)>185)>100 and
              sum(n for (r,g,b),n in colors.items() if max(r,g,b)<80)>width*height//2,
              "missing cyan controls, text or dark canvas")
        data = png_bytes(width, height, rgb)
        with path.open("xb") as file:
            file.write(data)
        return {"file": path.name, "sha256": hashlib.sha256(data).hexdigest(),
                "width": width, "height": height, "colors": len(colors),
                "theme": "system-high-contrast" if high else "neon",
                "owned_rgb_match": True}

    def primary(self):
        w,h = self.geometry()["client"]
        scale = min(1.,w/850,h/500)
        point = ((h-round(56*scale))<<16) | (w-round(144*scale))
        self.message(self.hwnd,0x201,1,point)
        self.message(self.hwnd,0x202,0,point)

    def open_test(self, click=False):
        self.tap(0x75)
        self.wait(lambda:self.metric(50)==1,"visual calibration")
        if click:
            self.primary()
        else:
            self.tap(9)
        self.wait(lambda:self.metric(400)==1,"skill instructions")

    def stroke(self, at, keys, shifted):
        limit = time.monotonic()+6
        while self.metric(401)<at:
            check(time.monotonic()<limit, "exercise clock stopped")
            time.sleep(.002)
        before = self.metric(402)
        def key(vk,scan,down,repeat=False):
            flags = (scan<<16)|1|(0 if down else 0xc0000000)|(int(repeat)<<30)
            self.message(self.hwnd,0x100 if down else 0x101,vk,flags)
        if shifted:
            key(16,42,True)
        for name in keys:
            key(ord(name),30 if name=="A" else 16+"QWERTYUIOP".index(name),True)
        key(ord(keys[0]),30 if keys[0]=="A" else 16+"QWERTYUIOP".index(keys[0]),True,True)
        if shifted:
            key(16,42,False)
        for name in reversed(keys):
            key(ord(name),30 if name=="A" else 16+"QWERTYUIOP".index(name),False)
        check(self.metric(402)==before+1, f"missed group at {at}, {keys}, count {before}")

    def complete(self, output):
        self.tap(13)
        self.wait(lambda:self.metric(400)==2,"exercise started")
        t=900.
        for rate in (2,4,6,8):
            for i,letter in enumerate("ERRYEIITUPEEOTAR"):
                shift = i in (6,11)
                self.stroke(round(t),"Q" if shift else letter,shift)
                t+=1000/rate
            if rate==2:
                print("SKILL_FRAME",json.dumps(self.capture(output/"notes.png")),flush=True)
            t+=1100
        for chord in ["ET","RU","ETU","YIP"]:
            for _ in range(2):
                self.stroke(round(t),chord,False)
                t+=800
        self.wait(lambda:self.metric(400)==3,"review")
        check(self.metric(402)==72 and self.metric(403)==3,"missing chord or note")


def exercise(work, output, package, sha, source, debug=None):
    import os
    os.environ.update(PIANINO_DIRECT_CLIENT_FRAME=str(work/"direct.bgra"),
                      PIANINO_CLIENT_FRAME=str(work/"client.bgra"))
    base = work/"staged"
    stage(package,base,sha,source)
    exe = base/"Pianino_Studio.exe"
    if debug:
        other = work/"debug"
        other.mkdir()
        exe = other/"pianino-neon.exe"
        shutil.copyfile(base/"bank.bin",other/"bank.bin")
        shutil.copyfile(debug,exe)
    song = work/"Этюд.mid"
    notes = midi(100,190)
    song.write_bytes(notes)
    profile = work/"user"
    profile.mkdir()
    skills = profile/"takes/Skills"
    history = profile/"takes/Records/neon-performance-results3187.json"
    old = work/"original.json"
    original = json.loads(Path("rust/progress/Studio-3187-20261216-skills.json").read_bytes())
    before = json.dumps(original["profiles"]["stable"]).encode()
    old.write_bytes(before)
    output.mkdir()
    with Window(exe,profile,song,100,old) as app:
        app.wait(app.locate,"owned skill window")
        app.message(app.hwnd,7)
        check(app.metric(404)==20125,"prior calibration missing")
        app.open_test()
        app.tap(13)
        app.wait(lambda:app.metric(400)==2,"start for focus loss")
        app.message(app.hwnd,8)
        app.wait(lambda:app.metric(50)==0,"focus must discard run")
        app.message(app.hwnd,7)
        app.open_test(True)
        app.primary()
        app.wait(lambda:app.metric(400)==2,"start by mouse")
        app.message(app.hwnd,0x100,16,(42<<16)|1)
        app.tap(27)
        app.message(app.hwnd,0x101,16,(42<<16)|0xc0000001)
        check(app.metric(400)==0 and app.metric(404)==20125 and not skills.exists(),"cancel changed profile")
        app.open_test()
        app.tap(13)
        app.wait(lambda:app.metric(400)==4,"empty run must fail",seconds=36)
        app.tap(13)
        check(app.metric(400)==4 and app.metric(404)==20125 and not skills.exists(),"empty run accepted")
        print("SKILL_FRAME",json.dumps(app.capture(output/"failed.png")),flush=True)
        app.tap(0x52)
        app.wait(lambda:app.metric(400)==1,"retry")
        print("SKILL_FRAME",json.dumps(app.capture(output/"instructions.png")),flush=True)
        app.complete(output)
        print("SKILL_FRAME",json.dumps(app.capture(output/"review.png")),flush=True)
        check(app.metric(404)==20125 and not skills.exists() and not history.exists(),"auto-apply")
        # Only the isolated temporary test profile is used. Exercise a failed
        # write followed by a retry from the same card in the smallest window.
        resize = api("SetWindowPos", W.BOOL, W.HWND, W.HWND, C.c_int, C.c_int,
                     C.c_int, C.c_int, W.UINT)
        check(resize(app.hwnd,None,0,0,880,554,0x16),"compact window")
        app.wait(lambda:app.geometry()["client"][0]<900,"compact client")
        skills.parent.mkdir(exist_ok=True)
        with skills.open("xb") as marker:
            marker.write(b"keep")
        app.tap(13)
        check(app.metric(400)==3 and app.metric(404)==20125 and skills.read_bytes()==b"keep"
              and old.read_bytes()==before and not history.exists(),"failed write changed state")
        print("SKILL_FRAME",json.dumps(app.capture(output/"retry.png")),flush=True)
        skills.unlink()
        app.primary()
        app.wait(lambda:app.metric(50)==0,"explicit confirmation")
        print("SKILL_SAVE_RETRY_PASS original preserved, same result saved")
        saved, = skills.glob("*/neon-performance3187.json")
        content = saved.read_bytes()
        doc = json.loads(content)
        for k in ["Schema","Layout","Correct","Wrong","Total","MaxTravel","ChordKeys",
                  "VerifiedChords","NotesPerSecond"]:
            check(doc[k]==original["profiles"]["stable"][k],k)
        offset = round(doc["TimingOffsetMs"]*1000)
        check(app.metric(404)==offset and old.read_bytes()==before,"wrong profile applied")
        app.tap(0x71)
        app.wait(lambda:app.phase()=="Playing" and app.metric(57)==offset,"Virtual Piano offset")
        app.wait(lambda:app.phase()=="Finished" and history.exists(),"finish after calibration")
        _,snapshot = read(history)
        first = snapshot["Recent"][0]
        app.tap(8)
        app.tap(0x75)
        app.tap(9)
        check(app.metric(400)==0,"wrong layout offered the key test")
        app.tap(27)
        app.tap(0x71)
        app.wait(lambda:app.phase()=="Playing" and app.metric(57)==0,"Studio must ignore Virtual offset")
        app.tap(0x73)
        app.wait(lambda:app.phase()=="Stopped","stop studio")
        check(read(history)[1]==snapshot,"stop changed history")
    with Window(exe,profile,song,100,saved) as app:
        app.wait(app.locate,"restart from confirmed profile")
        app.message(app.hwnd,7)
        check(app.metric(404)==offset,"reloaded offset")
        app.tap(0x71)
        app.wait(lambda:app.phase()=="Finished" and len(read(history)[1]["Recent"])==2,"replay")
    last = read(history)[1]
    check(last["Recent"][0]["Chart"]==first["Chart"] and len(last["Records"])==1,"different key")
    # The same saved exercise is available through the UI without CLI preload.
    os.environ["PIANINO_SKILL_INPUT"]=str(saved)
    with Window(exe,profile,song,100) as app:
        app.wait(app.locate,"restart without arguments")
        app.message(app.hwnd,7)
        check(app.metric(404)==-1,"silently activated")
        app.open_test()
        app.tap(0x25)
        check(app.metric(400)==5 and app.metric(404)==-1,"activated before consent")
        app.primary()
        check(app.metric(400)==0 and app.metric(404)==offset,"selected different offset")
        app.tap(0x71)
        app.wait(lambda:app.phase()=="Finished" and len(read(history)[1]["Recent"])==3,"third attempt")
    last = read(history)[1]
    check({row["Chart"] for row in last["Recent"]}=={first["Chart"]} and
          len(last["Records"])==1,"selection changed ranking")
    print("SAVED_SELECTION_PASS same chart, three attempts and one best")
    check(song.read_bytes()==notes and saved.read_bytes()==content and old.read_bytes()==before,
          "input changed")
    print("NEON_SKILL_PASS",json.dumps(dict(mode="debug" if debug else "zip",profile=doc,
          chart=first["Chart"],saved_attempts=3,records=1,physical_keyboard_verified=False)),flush=True)


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Path(tmp),Path("skill-frames"),Path(sys.argv[1]),*sys.argv[2:])
