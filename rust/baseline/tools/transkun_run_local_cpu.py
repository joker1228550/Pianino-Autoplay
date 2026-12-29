"""Explicit local CPU inference for a previously verified, installed wheel.

Not invoked by CI. No download, install, network service or hidden fallback.
Use only in a preconfigured offline environment and with allowed input.
"""
import argparse
import hashlib
import importlib.metadata
import io
import json
import os
from pathlib import Path
import platform
import re
import time
import wave

import transkun_local_pin as pin

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("wheel",type=Path)
    p.add_argument("audio",type=Path)
    p.add_argument("midi",type=Path)
    p.add_argument("--source-sha256",required=True)
    p.add_argument("--permission",required=True,choices=("cc0-recording","public-domain-recording","user-provided"))
    p.add_argument("--threads",type=int,choices=range(1,9),default=2)
    p.add_argument("--offline",action="store_true",required=True,
                   help="Caller attests network is disabled and packages are already installed")
    a=p.parse_args()
    verified=pin.verify_wheel(a.wheel)
    versions=pin.verify_installed(verified)
    # Restrict to a modern weights-only loader. Older loaders are not accepted.
    v=re.match(r"^(\d+)\.(\d+)",versions["torch"])
    pin.require(v is not None and tuple(map(int,v.groups())) >= (2,6),"Need audited Torch >=2.6")
    pin.require(a.audio.is_file() and not a.audio.is_symlink() and a.audio.stat().st_size <= 64*1024**2,
                "Invalid input")
    raw=a.audio.read_bytes()
    pin.require(pin.digest(raw)==a.source_sha256,"Source SHA mismatch")
    pin.require(not a.midi.exists() and not a.midi.is_symlink(),"Refuse output overwrite")
    with wave.open(io.BytesIO(raw),"rb") as w:
        channels,rate,frames=w.getnchannels(),w.getframerate(),w.getnframes()
        pin.require(w.getsampwidth()==2 and channels in (1,2) and rate==44100
                    and 0<frames/rate<=128 and w.getcomptype()=="NONE","Expected short 44.1kHz PCM16 WAV")
        pcm=w.readframes(frames)
        pin.require(len(pcm)==frames*channels*2,"Truncated WAV")
    os.environ.update(CUDA_VISIBLE_DEVICES="",OMP_NUM_THREADS=str(a.threads),MKL_NUM_THREADS=str(a.threads))
    import numpy as np
    import torch
    import moduleconf
    import transkun.Data
    import contextlib
    # Refuse package shadowing by current directory.
    installed=Path(importlib.metadata.distribution("transkun").locate_file("transkun")).resolve()
    import transkun
    pin.require(Path(transkun.__file__).resolve().parent==installed,"Wrong imported package")
    torch.set_num_threads(a.threads)
    torch.set_num_interop_threads(1)
    pin.require(torch.version.cuda is None and torch.get_num_threads()==a.threads,"Expected dedicated CPU Torch")
    torch.manual_seed(0)
    torch.use_deterministic_algorithms(True)
    t0=time.monotonic()
    conf=moduleconf.parseFromFile(str(installed/"pretrained/2.0.conf"))["Model"]
    model=conf.module.TransKun(conf=conf.config).to("cpu")
    pin.require(model.fs==rate,"Model sample rate differs; review resampling explicitly before comparison")
    # No pickle fallback or allowlisting arbitrary checkpoint classes.
    checkpoint=torch.load(str(installed/"pretrained/2.0.pt"),map_location="cpu",weights_only=True)
    key="best_state_dict" if "best_state_dict" in checkpoint else "state_dict"
    model.load_state_dict(checkpoint[key],strict=True)
    model.eval()
    x=torch.from_numpy(np.frombuffer(pcm,dtype="<i2").reshape(-1,channels).astype(np.float32)/32768)
    with torch.inference_mode():
        notes=model.transcribe(x,stepInSecond=None,segmentSizeInSecond=None,discardSecondHalf=False)
    data=io.BytesIO()
    transkun.Data.writeMidi(notes).write(data)
    result=data.getvalue()
    with a.midi.open("xb") as f:
        f.write(result)
    print(json.dumps({"source_sha256":a.source_sha256,"midi":a.midi.name,"midi_sha256":pin.digest(result),
        "device":"cpu","variant":verified["candidate"],"wheel_sha256":verified["wheel_sha256"],
        "weight_sha256":verified["members"][pin.WEIGHT]["sha256"],
        "config_sha256":verified["members"][pin.CONFIG]["sha256"],"weights_only":True,
        "versions":versions,"threads":torch.get_num_threads(),"sample_rate":model.fs,
        "wall_seconds":time.monotonic()-t0,"permission":a.permission,"python":platform.python_version()},
        sort_keys=True,indent=2))
if __name__=="__main__":
    main()
