"""Exercise the actual portable Windows CPU preflight, without inference.

The inventory is a test fixture pinned by its exact SHA-256. It is not a
signature, installable package, optimized-worker approval or launch grant.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import wave

from dettato_eval import LOCK, digest, require
from dettato_queue_acceptance import env, immutable_files, values

ID = "00000000000000000000000000000088"
VERSION = "3.18.7"
MAX_EXE = 64*1024**2


def pe64(data):
    if len(data)<64 or data[:2]!=b"MZ":
        return False
    offset,=struct.unpack_from("<I",data,60)
    return (64<=offset<=len(data)-26 and data[offset:offset+4]==b"PE\0\0"
            and struct.unpack_from("<H",data,offset+4)[0]==0x8664
            and struct.unpack_from("<H",data,offset+24)[0]==0x20b)


def inventory(portable):
    require(portable.is_file() and not portable.is_symlink()
            and 0<portable.stat().st_size<=MAX_EXE,"Invalid portable worker")
    data=portable.read_bytes()
    require(len(data)<=MAX_EXE and pe64(data),"Expected Windows x64 PE worker")
    sha=hashlib.sha256(data).hexdigest()
    return (f"PIANINO-DETTATO-CPU-PACKAGE-1\nversion={VERSION}\n"
            f"models.lock.sha256={LOCK}\nportable.sha256={sha};bytes={len(data)}\n"
            "avx2-no-fma.sha256=none\n").encode("ascii")


def probe(worker,output):
    require(not output.exists(),"Use new evidence file")
    with tempfile.TemporaryDirectory(prefix="pn-cpu-plan-") as name:
        root=Path(name).resolve()
        package=root/"package"
        package.mkdir()
        portable=package/"pianino-profile.exe"
        shutil.copyfile(worker,portable)
        data=inventory(portable)
        pin=hashlib.sha256(data).hexdigest()
        require(digest(worker)==digest(portable),"Portable worker changed during fixture copy")
        manifest=package/"dettato-cpu-package.manifest"
        with manifest.open("xb") as stream:
            stream.write(data)
        wav=root/"fixture.wav"
        with wave.open(str(wav),"wb") as w:
            w.setparams((1,2,16000,0,"NONE","not compressed"))
            w.writeframes(b"\0\0"*1600)
        queue=root/"queue"
        def call(*args,success=True):
            p=subprocess.run([str(worker),*map(str,args)],env=env(),capture_output=True,
                             text=True,encoding="utf-8",errors="replace",timeout=60)
            require((p.returncode==0)==success,
                    "Unexpected preflight command status: "+p.stderr[-500:])
            return p.stdout
        call("--recognition-dettato-init",queue)
        call("--recognition-add",queue,ID,wav,digest(wav))
        before=immutable_files(queue)
        def plan(mode="fresh",attempt=1,expected=pin,success=True):
            return call("--recognition-dettato-cpu-plan",queue,ID,attempt,mode,
                        package,expected,success=success)
        result=values(plan())
        require(result["status"]=="verified-plan" and result["cpu.target"]=="portable"
                and result["worker.file"]==portable.name and result["worker.sha256"]==digest(portable)
                and result["package.sha256"]==pin and result["segments.available"]=="0"
                and result["writes"]=="none" and result["activation"]=="none"
                and result["trust"]=="caller-pinned-sha256","Wrong portable route receipt")
        require(values(plan("checkpoint"))==result,"Fresh checkpoint plan differs")
        plan("resume",success=False)
        plan(attempt=2,success=False)
        plan(expected="0"*64,success=False)
        with portable.open("r+b") as stream:
            stream.seek(-1,2)
            old=stream.read(1)
            stream.seek(-1,2)
            stream.write(bytes([old[0]^1]))
        plan(success=False)
        require(before==immutable_files(queue),"Preflight modified queue")
        report=dict(schema="pianino-dettato-cpu-plan-probe-v1",passed=True,
                    worker_sha256=digest(worker),package_fixture_sha256=pin,
                    portable_selected=True,missing_resume_refused=True,
                    stale_attempt_refused=True,bad_manifest_pin_refused=True,
                    tampered_worker_refused=True,queue_bytes_unchanged=True,
                    cpu_avx2=result["cpu.avx2"]=="true",optimized_worker_tested=False,
                    activation=False,production_dispatch_changed=False,release_accepted=False)
    with output.open("x",encoding="utf-8") as f:
        json.dump(report,f,indent=2,allow_nan=False)
        f.write("\n")
    print("M1_CPU_PLAN_PORTABLE_PASS",flush=True)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--worker",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    probe(a.worker.resolve(strict=True),a.output.resolve())


if __name__=="__main__":
    main()
