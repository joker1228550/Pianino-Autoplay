"""Private CPU-only YAMNet diagnostic. No routing, MIDI, audio output or upload."""
import argparse
import ctypes
import errno
import hashlib
import io
import json
import math
import os
from pathlib import Path
import resource
import socket
import sys
import time
import wave
import zipfile

MODEL_SHA="4d8b4a53282dc83ef04e3e7dbc4fbc98082e34e44ed798e16c3a0cdd4c584faf"
LABEL_SHA="8e1267a120c1932b7273c0d0e0c5529edbb9a35512b437b1c8982baa59047051"
HANNES_SHA="fd098fdf61fc692cfd13b44fcace78dec14d9d65612b6ab67a36d476f93c9c5d"
MIXED={
    "rock_standard_10001.wav": (24176172,"f3937f1ec515a5f0a203049cd1b056dc067acbe3b79dc2e4dcf1c7d3637d28ea","rock-mixed",("acoustic-piano","guitar","bass-guitar","drums")),
    "classical_duo_4401.wav": (13186604,"e50c6cf46d2143ab859c3c9d4e1aa71c8f16aaa364219d560629b78804a9befa","strings-mixed",("violin","cello")),
}
RATE=16000
FRAME=15600
HOP=7800
GRID=(.2,.4,.6,.8)
GROUPS={
 "acoustic-piano":(148,), "electric-piano":(149,),
 "other-keyboard":(150,151,152,153,154,155),
 "guitar":(135,136,138,139,140,141), "bass-guitar":(137,),
 "other-plucked":(142,143,144,145,146,194),
 "violin":(186,), "cello":(188,), "double-bass":(189,),
 "other-bowed":(184,185,187),
 "drums":tuple(range(157,170)), "other-percussion":tuple(range(170,179)),
 "brass":(180,181,182,183), "winds":(190,191,192,193,203,204,205,206,207,208),
 "voice":tuple(range(24,33)),
}
# Related/parent-child labels cannot count twice as distinct sources.
FAMILIES={
 "piano":("acoustic-piano","electric-piano"),
 "other-keyboard":("other-keyboard",),
 "plucked":("guitar","bass-guitar","other-plucked"),
 "bowed":("violin","cello","double-bass","other-bowed"),
 "percussion":("drums","other-percussion"),"brass":("brass",),
 "winds":("winds",),"voice":("voice",),
}
VERSIONS={"ai-edge-litert":"2.5.0","flatbuffers":"25.9.23",
          "tqdm":"4.67.1","typing-extensions":"4.16.0","protobuf":"7.37.1","ml_dtypes":"0.7.0",
          "numpy":"2.3.5","scipy":"1.17.0"}

def require(ok,message):
    if not ok: raise ValueError(message)

def verify(path,size,digest):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size==size,"Wrong file size: "+path.name)
    with path.open("rb") as f:
        require(hashlib.file_digest(f,"sha256").hexdigest()==digest,"Wrong file SHA: "+path.name)

def guard_network():
    """Linux seccomp filter installed before model/runtime imports or audio read."""
    require(sys.platform=="linux","Network guard unavailable")
    for p in Path("/proc/self/fd").iterdir():
        try: target=os.readlink(p)
        except FileNotFoundError: continue
        require(not target.startswith("socket:"),"Inherited socket")
    sc=ctypes.CDLL("libseccomp.so.2",use_errno=True)
    sc.seccomp_init.argtypes=[ctypes.c_uint32];sc.seccomp_init.restype=ctypes.c_void_p
    sc.seccomp_syscall_resolve_name.argtypes=[ctypes.c_char_p];sc.seccomp_syscall_resolve_name.restype=ctypes.c_int
    sc.seccomp_rule_add.argtypes=[ctypes.c_void_p,ctypes.c_uint32,ctypes.c_int,ctypes.c_uint]
    sc.seccomp_rule_add.restype=ctypes.c_int
    sc.seccomp_load.argtypes=[ctypes.c_void_p];sc.seccomp_load.restype=ctypes.c_int
    sc.seccomp_release.argtypes=[ctypes.c_void_p]
    ctx=sc.seccomp_init(0x7fff0000)
    require(ctx,"Failed seccomp init")
    try:
        for name in ("socket","socketpair","connect","bind","listen","accept","accept4","sendto",
                     "sendmsg","sendmmsg","recvfrom","recvmsg","recvmmsg","io_uring_setup",
                     "io_uring_register","io_uring_enter"):
            nr=sc.seccomp_syscall_resolve_name(name.encode())
            require(nr>=0 and sc.seccomp_rule_add(ctx,0x00050000|errno.EPERM,nr,0)==0,
                    "Failed seccomp rule: "+name)
        require(sc.seccomp_load(ctx)==0,"Failed seccomp load")
    finally: sc.seccomp_release(ctx)
    try:
        s=socket.socket()
    except OSError as exc:
        require(exc.errno==errno.EPERM,"Unexpected socket error")
    else:
        s.close()
        raise RuntimeError("Network denial failed")

def geometry(n):
    require(type(n) is int and 0<n<=RATE*1800,"Invalid PCM sample count")
    if n<=FRAME:return [0]
    starts=list(range(0,n-FRAME+1,HOP))
    if starts[-1]!=n-FRAME: starts.append(n-FRAME)
    return starts

def sustained(values, threshold):
    # Two successive windows in the same stream, not two channels of one window.
    return any(a>=threshold and b>=threshold for a,b in zip(values,values[1:]))

def aggregate(streams, thresholds=GRID):
    """Input per-channel full score rows; return no windows or source PCM."""
    require(streams and all(rows for rows in streams.values()),"Missing score windows")
    result={}
    groups={}
    for group,ids in GROUPS.items():
        groups[group]={}
        for name,rows in streams.items():
            require(all(len(row)==521 and all(math.isfinite(float(v)) and 0<=v<=1 for v in row) for row in rows),
                    "Invalid model score shape/value")
            groups[group][name]=[max(float(row[i]) for i in ids) for row in rows]
    for threshold in thresholds:
        hits={g:any(sustained(v,threshold) for v in ch.values()) for g,ch in groups.items()}
        families={f:any(hits[g] for g in members) for f,members in FAMILIES.items()}
        positives=sorted(f for f,v in families.items() if v)
        if len(positives)>=2:
            finding="multiple-family-evidence"
        elif positives==["piano"]:
            finding="piano-like-unknown"
        elif positives:
            finding="other-family-evidence"
        else:
            finding="unknown"
        result[str(threshold)]={"finding":finding,"groups":sorted(g for g,v in hits.items() if v),
                                "families":positives,"piano_only_certified":False}
    maxima={g:round(max(max(v) for v in channels.values()),6) for g,channels in groups.items()}
    return {"thresholds":result,"group_max":maxima,"windows":{name:len(rows) for name,rows in streams.items()}}

def decode_wav(raw):
    import numpy as np
    from scipy.signal import resample_poly
    with wave.open(io.BytesIO(raw),"rb") as w:
        channels,sw,rate,n=w.getnchannels(),w.getsampwidth(),w.getframerate(),w.getnframes()
        require(channels in (1,2) and sw in (2,3) and 8000<=rate<=192000
                and 0<n<=rate*1800 and w.getcomptype()=="NONE","Unsupported diagnostic PCM")
        pcm=w.readframes(n)
        require(len(pcm)==n*channels*sw,"Truncated audio")
    if sw==2:
        samples=np.frombuffer(pcm,dtype="<i2").astype(np.float32)/32768
    else:
        a=np.frombuffer(pcm,dtype=np.uint8).reshape(-1,3).astype(np.int32)
        u=a[:,0] | a[:,1]<<8 | a[:,2]<<16
        samples=((u^0x800000)-0x800000).astype(np.float32)/8388608
    samples=samples.reshape(-1,channels)
    streams={"mono":samples[:,0]} if channels==1 else {
        "mix":(samples[:,0]+samples[:,1])*.5,"left":samples[:,0],"right":samples[:,1]}
    d=math.gcd(rate,RATE)
    result={}
    for name,values in streams.items():
        x=np.asarray(resample_poly(values,RATE//d,rate//d),dtype=np.float32)
        require(np.all(np.isfinite(x)),"Nonfinite resample")
        # Interpolation overshoot only: explicit clip to model contract; no gain normalization.
        result[name]=np.clip(x,-1,1)
    return result,{"source_seconds":n/rate,"source_rate":rate,"channels":channels,
                   "sample_width":sw,"resampled_samples":len(next(iter(result.values())))}

def read_hannes(file):
    verify(file,53470309,HANNES_SHA)
    with zipfile.ZipFile(file) as z:
        require(z.testzip() is None,"ZIP CRC failure")
        names=[n for n in z.namelist() if n.endswith(".wav")]
        require(len(names)==20,"Wrong Hannes members")
        for name in sorted(names):
            parts=Path(name).parts
            require(len(parts)==4 and parts[1] in ("piano","bass") and parts[2]=="wav",
                    "Unexpected member")
            stem=Path(name).stem
            idx=int(stem.split("_")[0])
            if parts[1]=="bass":label="bass-only"; truth=("bass-guitar",)
            elif idx in (1,4,7,8,9):label="electric-piano-only";truth=("electric-piano",)
            else:label="acoustic-piano-only";truth=("acoustic-piano",)
            yield stem, label,truth,z.read(name)

def inference(directory,archive,mixed):
    # Block network before importing native runtime or reading any audio.
    guard_network()
    import importlib.metadata as md
    import numpy as np
    from ai_edge_litert.interpreter import Interpreter
    runtime=(directory/"runtime").resolve()
    for name,expected in VERSIONS.items():
        dist=md.distribution(name)
        require(dist.version==expected and Path(dist.locate_file("")).resolve()==runtime,
                "Wrong private runtime distribution: "+name)
    verify(directory/"yamnet.tflite",4126810,MODEL_SHA)
    verify(directory/"yamnet_label_list.txt",6230,LABEL_SHA)
    labels=(directory/"yamnet_label_list.txt").read_text().splitlines()
    require(len(labels)==521 and labels[148:150]==["Piano","Electric piano"]
            and labels[137]=="Bass guitar" and labels[186]=="Violin, fiddle","Unexpected labels")
    it=Interpreter(model_path=str(directory/"yamnet.tflite"),num_threads=2)
    it.allocate_tensors()
    ins=it.get_input_details();outs=it.get_output_details()
    require(len(ins)==len(outs)==1 and list(ins[0]["shape"])==[FRAME]
            and list(outs[0]["shape"])==[1,521]
            and ins[0]["dtype"]==outs[0]["dtype"]==np.float32,"Model tensor mismatch")
    # Real core silence negative: model receives original zero PCM; no music synthesized.
    negatives=[]
    for _ in range(2):
        it.set_tensor(ins[0]["index"],np.zeros(FRAME,np.float32));it.invoke()
        negatives.append(it.get_tensor(outs[0]["index"])[0].tolist())
    silence=aggregate({"mono":negatives})
    rows=[]
    def one(case,label,truth,raw):
        t=time.monotonic()
        pcm,meta=decode_wav(raw)
        streams={}
        for name,x in pcm.items():
            windows=[]
            for start in geometry(len(x)):
                v=np.zeros(FRAME,np.float32)
                chunk=x[start:start+FRAME]
                v[:len(chunk)]=chunk
                it.set_tensor(ins[0]["index"],v)
                it.invoke()
                score=it.get_tensor(outs[0]["index"])
                require(score.shape==(1,521),"Runtime score shape changed")
                windows.append(score[0].tolist())
            streams[name]=windows
        r=aggregate(streams)
        result={"case":case,"label":label,"expected_groups":list(truth),"source_sha256":hashlib.sha256(raw).hexdigest(),
                "pcm":meta,"scores":r,"wall_seconds":round(time.monotonic()-t,3)}
        rows.append(result)
    for case,label,truth,raw in read_hannes(archive):one(case,label,truth,raw)
    for p in mixed:
        require(p.name in MIXED,"Unexpected mixed source")
        size,sha,label,truth=MIXED[p.name]
        verify(p,size,sha)
        one(p.stem,label,truth,p.read_bytes())
    summary={}
    for threshold in GRID:
        key=str(threshold)
        strata={}
        for label in sorted({r["label"] for r in rows}):
            cohort=[r for r in rows if r["label"]==label]
            stats={"cases":len(cohort),"piano_positive":0,"bass_positive":0,"multiple_family":0,
                   "expected_group_alerts":0,"expected_groups":0,"unknown_or_piano_like_unknown":0}
            for r in cohort:
                item=r["scores"]["thresholds"][key];g=set(item["groups"])
                stats["piano_positive"]+=bool(g&{"acoustic-piano","electric-piano"})
                stats["bass_positive"]+="bass-guitar" in g
                stats["multiple_family"]+=item["finding"]=="multiple-family-evidence"
                stats["unknown_or_piano_like_unknown"]+=item["finding"] in ("unknown","piano-like-unknown")
                stats["expected_group_alerts"]+=sum(k in g for k in r["expected_groups"])
                stats["expected_groups"]+=len(r["expected_groups"])
            strata[label]=stats
        summary[key]=strata
    return {"schema":"pianino-yamnet-diagnostic-v1","no_auto_admission":True,"model_sha256":MODEL_SHA,
            "network_guard":"seccomp EPERM socket probe","runtime":VERSIONS,"window":FRAME,"hop":HOP,
            "rate":RATE,"model_input":list(map(int,ins[0]["shape"])),"model_output":list(map(int,outs[0]["shape"])),
            "thresholds":list(GRID),"silence":silence,"cases":rows,"summary":summary,
            "peak_rss_kib":resource.getrusage(resource.RUSAGE_SELF).ru_maxrss}

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("runtime_directory",type=Path)
    p.add_argument("hannes_archive",type=Path)
    p.add_argument("mixed",type=Path,nargs="*")
    args=p.parse_args()
    result=inference(args.runtime_directory,args.hannes_archive,args.mixed)
    print(json.dumps(result,indent=2,allow_nan=False))
if __name__=="__main__":
    main()
