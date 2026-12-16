"""Measure the exact installed worker and Neon under concurrent, verified subprocesses."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import json
import os
import sys
import tempfile
import time

import portable_practice as practice
from portable_practice import check
from compare_charts import stage
import profile_corpus as corpus
import profile_plan as plan
import recognition_queue_disk as rec

ZIP="3e236598d5e25bd64905c8ffe6cfba80ea66b33050d1a641db716b0c29ca7ca8"
BUILD="dd0df5669e8d311122fee3d10b12f2aa64180fff"
REPO=Path(__file__).resolve().parents[2]
clock=time.perf_counter_ns


def stable_index(native, blob):
    # Each materialization owns a different import folder. Verify it, then
    # remove just that path prefix and its length from the comparison.
    fields=(native/"native.manifest").read_text("utf-8").splitlines()
    name,=[v[7:] for v in fields if v.startswith("folder=")]
    # --check-native verified the aggregate fingerprint of all Music files.
    check(name.startswith("pn-import-") and any(v.startswith("index.sha256=") for v in fields),
          "unbound import folder or index")
    check(bytes.fromhex(rec.digest(blob[:-32]))==blob[-32:],"index checksum")
    check(blob.startswith(b"PNMUSIC5") and int.from_bytes(blob[24:28],"little")==128 and
          int.from_bytes(blob[28:32],"little")==0,"index shape")
    data=bytearray(blob[:32])
    pos=32
    for _ in range(128):
        start=pos
        sha=blob[pos+9:pos+41].hex()
        pos+=41
        pos+=4+int.from_bytes(blob[pos:pos+4],"little")
        data.extend(blob[start:pos])
        size=int.from_bytes(blob[pos:pos+4],"little")
        path=blob[pos+4:pos+4+size].decode("utf-8")
        folder,filename=path.split("/")
        check(folder==name and filename.split(".")[0]==sha,"unbound filename")
        data.extend(len(filename).to_bytes(4,"little"))
        data.extend(filename.encode())
        pos+=4+size
    check(pos<=len(blob)-32,"truncated index")
    data.extend(blob[pos:-32])
    return rec.digest(data)


def setup(root,ref,worker,measure_index=None):
    library=root/"source"
    library.mkdir()
    source,rows,files,_=corpus.corpus(ref/"playlist.zip")
    app,local,_,_,_=corpus.make_fixture(library,rows,files)
    args=[worker,app,local,"--plan",library/"Active"]
    fingerprint=plan.fingerprint(corpus.run_cli(args,0))
    staged=library/"Staged"
    receipt=plan.revision_receipt(corpus.run_cli([*args,"--stage",staged,fingerprint],0),staged)
    before=plan.snapshot(staged)
    wav=REPO/"rust/progress/M1-pitch/dusk.wav"
    model=ref/"CandidateA/SongRecognitionWorker/models/basic-pitch-icassp-2022.onnx"
    expected=(REPO/"rust/fixtures/p06-transcribed.mid").read_bytes()
    sha=rec.digest(wav.read_bytes())
    print("MIX_INPUT",source,sha,rec.digest(model.read_bytes()),rec.digest(expected),flush=True)

    def index(directory):
        native=directory/"Indexed"
        args=[worker,"--materialize-library",staged,receipt,native]
        if measure_index is None:
            start=clock()
            text=corpus.run_cli(args,0)
            end=clock()
        else:
            text,start,end=measure_index(args)
        proof=plan.native_receipt(text,native)
        corpus.run_cli([worker,"--check-native",native,proof],0)
        m=plan.verify_native_map(native,staged,receipt)
        check(m["mapped_songs"]==128 and m["mapped_collections"]==3 and m["deferred_hashes"]==0,
              "partial index")
        path,=native.rglob("music.pnlib")
        blob=path.read_bytes()
        check(blob.startswith(b"PNMUSIC5"),"invalid index")
        return [start,end,stable_index(native,blob)]

    def recognize(directory):
        queue=directory/"Queue"
        rec.command(worker,"--recognition-init",queue)
        rec.command(worker,"--recognition-add",queue,rec.ID,wav,sha)
        start=clock()
        rec.command(worker,"--recognition-run",queue,rec.ID,1,model)
        end=clock()
        midi=queue/"jobs"/rec.ID/"attempts/00000001/transcription.mid"
        check(midi.read_bytes()==expected,"MIDI changed under load")
        verified=rec.command(worker,"--recognition-check-result",queue,rec.ID,1)
        check("status=verified" in verified and "notes=53" in verified,"unverified MIDI")
        return [start,end,rec.digest(expected)]

    def unchanged():
        check(before==plan.snapshot(staged) and sha==rec.digest(wav.read_bytes()),"source mutation")
    return index,recognize,unchanged


def overlap(a,b):
    return max(0,min(a[1],b[1])-max(a[0],b[0]))


def trial(root,folder,label,work,loaded):
    running=[loaded]
    jobs={"index":[],"pitch":[]}
    ui=[]
    paints=[]
    prefix=label+"_"
    def repeat(name,action):
        while running[0]:
            with tempfile.TemporaryDirectory(dir=folder) as tmp:
                jobs[name].append(action(Path(tmp)))

    class Measured(Original):
        start=None

        def phase(self):
            state=super().phase()
            if state=="Playing" and self.start is None:
                self.start=clock()
            if state in ("Finished","Stopped") and self.start is not None:
                ui.append([self.start,clock(),state])
                self.start=None
            return state

    def pressure(app,name,count,enter,leave):
        if name=="cancel_import":
            return
        def end():
            if name=="cancel_clear_500":
                ready,delivered,paint=(app.metric(i) for i in (410,411,412))
                check(0<ready<=delivered<=paint,"incomplete confirmation")
                paints.append([ready,delivered,paint])
            leave()
        start=clock()
        native_pressure(app,prefix+name,50,enter,end)
        ui.append([start,clock(),name])

    practice.Studio=Measured
    practice.pressure=pressure
    practice.cancel_imports=lambda *args: None
    with ThreadPoolExecutor(max_workers=2) as pool:
        tasks=[pool.submit(repeat,name,fn) for name,fn in zip(jobs,work[:2])] if loaded else []
        try:
            if loaded:
                deadline=clock()+120_000_000_000
                while not all(jobs.values()):
                    for task in tasks:
                        if task.done():
                            task.result()
                    check(clock()<deadline,"no verified background pass")
                    time.sleep(.05)
            practice.exercise(folder)
        finally:
            running[0]=False
            for task in tasks:
                task.result()
    work[2]()
    check(len(paints)==70 and sum(t=="Stopped" for _,_,t in ui)==1 and
          sum(t=="Finished" for _,_,t in ui)==8, f"missing UI path {ui}, paints={len(paints)}")
    for start,stop,kind in ui:
        duration=sum(max(0,min(x[1],y[1],stop)-max(x[0],y[0],start))
                     for x in jobs["pitch"] for y in jobs["index"] if overlap(x,y))
        if loaded and kind in ("Finished","review","cancel_clear_500"):
            check(duration>0,"no paired subprocess overlap for "+kind)
        print("OVERLAP",label,kind,duration,stop-start,flush=True)
    for name,rows in jobs.items():
        if loaded:
            check(len({r[2] for r in rows})==1,"inconsistent "+name)
            print("WORK_DIGEST",label,name,rows[0][2],flush=True)
        for n in range(0,len(rows),40):
            print("WORK_SPANS",label,name,n,json.dumps([r[:2] for r in rows[n:n+40]]),flush=True)
    print("MIX_PASS",label,json.dumps(dict(ui=ui,stages=paints[20:],
          counts={k:len(v) for k,v in jobs.items()},physical=False)),flush=True)


if __name__=="__main__":
    package,ref,metrics=map(Path,sys.argv[1:])
    Original=practice.Studio
    native_pressure=practice.pressure
    os.environ["PN_TIMING_DIR"]=str(metrics)
    with tempfile.TemporaryDirectory() as scratch:
        root=Path(scratch)
        for label in ("idle","loaded"):
            folder=root/label
            folder.mkdir()
            stage(package,folder/"Студия B",ZIP,BUILD)
            if label=="idle":
                work=setup(root,ref,folder/"Студия B/pianino-profile.exe")
            trial(root,folder,label,work,label=="loaded")
