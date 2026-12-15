"""Run exact projection experiments outside the production binary.

The generic build and optional AVX2 build use the same pinned rustc and
actual production packed.rs oracle. AVX2 is never executed without a CPU
capability check performed by the generic binary; neither is distributed.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

TOOLS = Path(__file__).resolve().parent
SOURCE = TOOLS/"dettato_projection_lab.rs"
SHAPES = ((368,736,64),(736,368,64),(368,1104,64),(192,576,64))
ROW = re.compile(r"M1_PANEL_BENCH cin=(\d+) cout=(\d+) rows=(\d+) wide_ns=(\d+) "
                 r"pair_ns=(\d+) four_ns=(\d+) pair_scratch_bytes=(\d+) "
                 r"four_scratch_bytes=(\d+) exact=true")


def require(ok,message):
    if not ok:
        raise ValueError(message)


def run(args, timeout=180):
    p=subprocess.run([str(x) for x in args],cwd=TOOLS.parents[1],
                     capture_output=True,text=True,encoding="utf-8",errors="replace",
                     timeout=timeout,check=False)
    if p.returncode:
        raise ValueError("Projection lab command failed: "+p.stdout[-4000:]+"\n"+p.stderr[-4000:])
    return p.stdout


def parse(stdout):
    require(stdout.splitlines().count("M1_PANEL_VERIFY shapes=11 exact=true")==1,
            "Missing exact projection oracle")
    rows=[]
    for line in stdout.splitlines():
        if not line.startswith("M1_PANEL_BENCH"):
            continue
        m=ROW.fullmatch(line)
        require(m is not None,"Malformed projection timing")
        a,b,c,wide,pair,four,pbytes,fbytes=map(int,m.groups())
        require(min(wide,pair,four)>0,"Nonpositive projection measurement")
        require(c*a*4<=min(pbytes,fbytes) and max(pbytes,fbytes)<=1024**2,
                "Unexpected scratch allocation")
        rows.append(dict(cin=a,cout=b,rows=c,wide_ns=wide,pair_ns=pair,four_ns=four,
                         pair_scratch_bytes=pbytes,four_scratch_bytes=fbytes,exact=True))
    require(tuple((r["cin"],r["cout"],r["rows"]) for r in rows)==SHAPES,
            "Incomplete or reordered shape matrix")
    return rows


def ratio_summary(rows):
    return dict(pair_speedups=[r["wide_ns"]/r["pair_ns"] for r in rows],
                four_speedups=[r["wide_ns"]/r["four_ns"] for r in rows])


def lab(output):
    require(not output.exists(),"Use new output")
    version=run(["rustc","-vV"])
    require(version.startswith("rustc 1.88.0 "), "Unexpected projection toolchain")
    with tempfile.TemporaryDirectory(prefix="pianino-projection-") as tmp:
        root=Path(tmp)
        suffix=".exe" if os.name=="nt" else ""
        generic=root/("generic"+suffix)
        special=root/("avx2"+suffix)
        common=["rustc","--edition=2024","--crate-name","dettato_projection_lab",
                "-C","opt-level=3","-C","overflow-checks=yes"]
        run(common+[SOURCE,"-o",generic])
        capability=run([generic,"--cpu"]).strip()
        require(capability in ("M1_PANEL_CPU avx2=true","M1_PANEL_CPU avx2=false"),
                "Missing generic CPU capability")
        avx2=capability.endswith("=true")
        if avx2:
            # No change to application build flags. Do not execute this
            # temporary specialization on any other CPU.
            run(common+["-C","target-feature=+avx2,-fma",SOURCE,"-o",special])
        results={"generic":[]}
        if avx2:
            results["avx2-no-fma"]=[]
        binaries={"generic":generic,"avx2-no-fma":special}
        expected=None
        # Reverse order on replication to limit warmup/order effects.
        for attempt in range(2):
            order=list(results)
            if attempt:
                order.reverse()
            for name in order:
                bits=root/f"{name}-{attempt}.bin"
                stdout=run([binaries[name],"--bench",bits],timeout=180)
                rows=parse(stdout)
                data=bits.read_bytes()
                require(0<len(data)<=8*1024**2 and len(data)%4==0,"Invalid exact oracle bytes")
                if expected is None:
                    expected=data
                require(data==expected,"Cross-build projection bits differ")
                result=dict(attempt=attempt+1,rows=rows,**ratio_summary(rows))
                results[name].append(result)
                print("M1_PANEL_LAB",name,json.dumps(result,separators=(",",":")),flush=True)
        proof=dict(schema="pianino-dettato-projection-lab-v1",rustc=version.strip(),
                   avx2_available=avx2,exact_bits_sha256=hashlib.sha256(expected).hexdigest(),
                   exact_bits_bytes=len(expected),builds=results,
                   production_dispatch_changed=False,whole_inference_speedup_verified=False,
                   promoted=False)
        with output.open("x",encoding="utf-8") as stream:
            json.dump(proof,stream,indent=2,allow_nan=False)
            stream.write("\n")
        print("M1_PANEL_LAB_PASS",proof["exact_bits_sha256"],flush=True)


def self_test():
    s="M1_PANEL_VERIFY shapes=11 exact=true\n"+"\n".join(
        f"M1_PANEL_BENCH cin={a} cout={b} rows={c} wide_ns=100 pair_ns=80 four_ns=90 "
        f"pair_scratch_bytes={a*c*4} four_scratch_bytes={a*c*4} exact=true" for a,b,c in SHAPES)
    assert ratio_summary(parse(s))["pair_speedups"]==[1.25]*4
    for bad in (s.replace("wide_ns=100","wide_ns=0"),s.replace("shapes=11","shapes=10"),
                s.rsplit("\n",1)[0],s+"\n"+s.splitlines()[-1],
                s.replace("exact=true","exact=false"),s.replace("pair_scratch_bytes=94208","pair_scratch_bytes=0")):
        try:
            parse(bad)
        except ValueError:
            pass
        else:
            raise AssertionError("Malformed projection lab receipt accepted")
    print("M1_PANEL_LAB_SELF_TEST_PASS")


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("action",choices=("self-test","run"))
    p.add_argument("--output",type=Path)
    a=p.parse_args()
    if a.action=="self-test":
        self_test()
    else:
        require(a.output is not None,"Specify new report file")
        lab(a.output.resolve())


if __name__=="__main__":
    main()
