"""Measure 1,000 validated actions on 10,000 songs with and without index builds."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess
import json
import os
import sys
import tempfile
import time

from mixed_history import setup, clock, stage, ZIP, BUILD
from portable_practice import W, api, check, sampler
from portable_trial import TrialWindow
from library_scale_fixture import generate
from recognition_queue_disk import digest


def measured_index(args):
    # Bound the interval by observations of a live child handle. Leave
    # creation, validation and directory cleanup outside the counted time.
    with tempfile.TemporaryFile() as out:
        with subprocess.Popen(args,stdout=out,stderr=subprocess.STDOUT) as proc:
            start=clock()
            end=start
            while True:
                stamp=clock()
                if proc.poll() is not None:
                    break
                end=stamp
                if end-start>120_000_000_000:
                    raise TimeoutError("index did not settle")
                time.sleep(.01)
            check(proc.returncode==0 and end>start,"unverified process")
        out.seek(0)
        return out.read().decode("utf-8").replace("\r\n","\n"),start,end


def measure(exe,profile,label,action):
    spans=[]
    running=[label=="busy"]
    def worker():
        while running[0]:
            with tempfile.TemporaryDirectory(dir=profile.parent) as tmp:
                spans.append(action(Path(tmp)))

    index=profile/"Index/music.pnlib"
    before=digest(index.read_bytes())
    draw=api("UpdateWindow",W.BOOL,W.HWND)
    # TrialWindow supplies the ordinary library environment. Use the
    # fixture's original location to preserve all embedded source paths.
    class Library(TrialWindow):
        def __init__(self):
            self.hwnd=None
            self.process=subprocess.Popen([exe,"--ci"],cwd=exe.parent,
                env=dict(os.environ,LOCALAPPDATA=str(profile),APPDATA=str(profile),
                         PIANINO_LIBRARY_DIR=str(profile/"Index")))

    with Library() as app, ThreadPoolExecutor(max_workers=1) as pool:
        app.wait(app.locate,"start page")
        app.message(app.hwnd,7)
        check(app.metric(315)==1,"not home")
        sample=sampler(app)
        times=[]
        def step(tag,command,metric,value):
            start=clock()
            command()
            check(draw(app.hwnd),"synchronous paint")
            end=clock()
            actual=app.metric(metric)
            check(actual==value,f"{tag}: expected {value}, got {actual}")
            times.append([tag,start,end])

        def cycle():
            step("library",app.library,190,1)
            app.wait(lambda:app.metric(191)==10000 and app.metric(298)==0,"library settled")
            check(app.metric(192)==10000,"lost songs")
            step("last",lambda:app.tap(0x23),263,10000)
            step("first",lambda:app.tap(0x24),263,1)
            step("next",lambda:app.tap(0x28),263,2)
            step("previous",lambda:app.tap(0x26),263,1)
            for _ in range(30):
                app.tap(9)
                if app.metric(294)==1:
                    break
            else:
                raise ValueError("cannot reach add")
            app.tap(9)
            check(app.metric(293)==1,"missing folder")
            app.tap(9)
            for n in range(1,4):
                step("search"+str(n),lambda:app.message(app.hwnd,0x102,ord("9"),1),192,
                     expected[n-1])
            step("cancel",lambda:app.tap(27),192,10000)
            step("home",lambda:app.tap(27),315,1)
        expected=[sum("9"*n in f"{i:05d}" for i in range(1,10001)) for n in (1,2,3)]
        task=pool.submit(worker)
        try:
            for _ in range(5):
                cycle()
            times.clear()
            samples=[sample()]
            for i in range(160):
                cycle()
                if i%10==9:
                    samples.append(sample())
        finally:
            running[0]=False
            task.result()
    check(len(times)==1600 and digest(index.read_bytes())==before,"modified source or lost command")
    check(len({s[2] for s in spans})==int(label=="busy"),"index consistency")
    eligible=[]
    for n in range(160):
        first,last=times[n*10][1],times[n*10+9][2]
        if label=="idle" or any(a<=first and last<=b for a,b,_ in spans):
            eligible.append(n)
    print("LIB_ELIGIBLE",label,len(eligible),flush=True)
    selected=sorted(end-start for n in eligible[:100] for _,start,end in times[10*n:10*n+10])
    if len(selected)==1000:
        print("LIB_PERCENTILES",label,selected[949],selected[989],flush=True)
    check(len(eligible)>=100,"need 100 whole groups while indexing")
    for k in range(0,len(times),40):
        print("LIB_STEPS",label,k,json.dumps(times[k:k+40],separators=(",",":")),flush=True)
    for k in range(0,len(spans),40):
        print("LIB_JOBS",label,k,json.dumps([s[:2] for s in spans[k:k+40]]),flush=True)
    print("LIB_DONE",label,json.dumps(dict(samples=samples,matched=expected,commands=len(times),
          source=before,jobs=len(spans),index=spans[0][2] if spans else None)),flush=True)


if __name__=="__main__":
    package,ref=map(Path,sys.argv[1:])
    with tempfile.TemporaryDirectory() as scratch:
        root=Path(scratch)
        stage(package,root/"App",ZIP,BUILD)
        worker=root/"App/pianino-profile.exe"
        action,_,unchanged=setup(root,ref,worker,measured_index)
        profile=root/"Large"
        profile.mkdir()
        generate(profile)
        for label in ("idle","busy"):
            measure(root/"App/Pianino_Studio.exe",profile,label,action)
            unchanged()
