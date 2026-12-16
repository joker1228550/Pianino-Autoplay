"""Isolated replay of one original input. No learned parameters or exported audio."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
NAME = "musicnet-2628-10718-1249246"
HOST = "windows" if os.name=="nt" else "linux"


def key(x):
    return hashlib.sha256(json.dumps(x,sort_keys=True,separators=(",",":")).encode()).hexdigest()


def read(path):
    return json.loads(path.read_bytes())


def require(ok,reason):
    if not ok:
        raise ValueError(reason)


def replay(tmp):
    archive = read(ROOT/"rust/progress/Studio-3187-20261216-duration.json")
    raw = read(tmp/"prior-power/demix.json")
    require(raw["commit"]==archive["commit"] and raw["host"]==HOST,"wrong previous run")
    flow = raw["observations"][NAME]["flow"][0]
    omit = {f"column_{i:02}" for i in range(13)} | {"alt_scalars","alt_features"}
    prior = {k:v for k,v in flow.items() if k not in omit}
    require(key(prior)==archive["cross_os"][NAME][0][HOST],"different flow")
    sha = archive[HOST][NAME]["result"]["source"]
    wav, = [p for p in (tmp/"musicnet-eval/corpus").rglob("*.wav")
            if hashlib.sha256(p.read_bytes()).hexdigest()==sha]
    work = tmp/"window-copy"
    shutil.copytree(ROOT/"rust",work)
    module = work/"crates/recognition/src/dettato"
    def patch(name,old,new):
        path = module/name
        text = path.read_text("utf-8")
        require(text.count(old)==1 and not path.samefile(ROOT/"rust"/path.relative_to(work)),
                "unexpected source")
        path.write_bytes(text.replace(old,new).encode())
    # Same estimator arithmetic as the archived paired run.
    patch("tuning_math.rs","0.85f32.powi(exponent)",
          "f32::from_bits([0x3f800000,0x3f59999a,0x3f38f5c3,0x3f1d374c,0x3f05a234,0x3ee32d59][exponent as usize])")
    patch("grouper.rs","    fn slice(&self, origin:", "    pub(super) fn slice(&self, origin:")
    head = (HERE/"grouper_power_test.rs").read_text("utf-8").split("    #[test]")[0]
    with (module/"frontend.rs").open("ab") as out:
        out.write(head.encode()+(HERE/"original_power.rs").read_bytes())
    command=["cargo","test","--frozen","--release","-p","pianino-recognition","--lib",
             "original_grouper_window_2628","--","--nocapture"]
    proc=subprocess.run(command,cwd=work,env=dict(os.environ,ORIGINAL_WAV=str(wav)),stdout=subprocess.PIPE,
                        check=True,timeout=540)
    values={}
    steps=None
    def add(tag,value):
        require(tag not in values and len(bytes.fromhex(value[1]))==32,"bad fingerprint")
        values[tag]=value
    for line in proc.stdout.decode().splitlines():
        if line.startswith("EMPTY_FILTERS "):
            print(line,flush=True)
        if line.startswith("BAND_STEPS "):
            _,size,pairs=line.split(" ",2)
            require(steps is None and int(size)==2550*425, "band count")
            steps=json.loads(pairs.replace("(","[").replace(")","]"))
        if line.startswith("READBACK "):
            _,tag,n,h=line.split()
            add(tag,[int(n),h])
        if line.startswith("TABLE "):
            _,tag,roots,weights=line.split()
            add(tag+"_roots",[0,roots])
            add(tag+"_filters",[0,weights])
    require(len(values)==73,"missing stages")
    for k,v in [("pcm","pcm"),("power","stock_2048_bands"),("pcen","stock_portable")]:
        print("ORIGINAL_MATCH",k,values[v],key([values[v]]),flow[k],flush=True)
        require(flow[k]==[1,key([values[v]])], "mismatch "+k)
    require(steps and all(0<=i<2550*425 and d and abs(d)<2**31 for i,d in steps)
            and [i for i,d in steps]==sorted({i for i,d in steps}), "invalid distances")
    print("ORIGINAL_STEPS",HOST,json.dumps(steps,separators=(",",":")),flush=True)
    print("ORIGINAL_POWER",HOST,json.dumps(values,separators=(",",":")),flush=True)


if __name__=="__main__":
    replay(Path(os.environ["RUNNER_TEMP"]))
