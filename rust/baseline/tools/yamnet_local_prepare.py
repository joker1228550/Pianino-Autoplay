"""Pinned, bounded private CPU diagnostic dependencies. No audio access."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import sys
from urllib.request import urlopen

FILES = (
("yamnet.tflite",4126810,"4d8b4a53282dc83ef04e3e7dbc4fbc98082e34e44ed798e16c3a0cdd4c584faf","https://storage.googleapis.com/mediapipe-models/audio_classifier/yamnet/float32/1/yamnet.tflite"),
("yamnet_label_list.txt",6230,"8e1267a120c1932b7273c0d0e0c5529edbb9a35512b437b1c8982baa59047051","https://huggingface.co/litert-community/MediaPipe-AudioClassifier-YAMNet/resolve/fcd63e19bd0a7a0d3d8c9c070af1898f7dd29675/yamnet_label_list.txt"),
("ai_edge_litert-2.5.0-cp312-cp312-manylinux_2_27_x86_64.whl",20433151,"6d3ece7af6b2bb80442740f0c7f65da4947501528ff34bce819abe1ac0f8300c","https://files.pythonhosted.org/packages/68/ea/3a8ed4e44849d5f5b8364073ed32ded4322b35c22bd1242c846860c53ad1/ai_edge_litert-2.5.0-cp312-cp312-manylinux_2_27_x86_64.whl"),
("flatbuffers-25.9.23-py2.py3-none-any.whl",30869,"255538574d6cb6d0a79a17ec8bc0d30985913b87513a01cce8bcdb6b4c44d0e2","https://files.pythonhosted.org/packages/ee/1b/00a78aa2e8fbd63f9af08c9c19e6deb3d5d66b4dda677a0f61654680ee89/flatbuffers-25.9.23-py2.py3-none-any.whl"),
("backports_strenum-1.3.1-py3-none-any.whl",8304,"cdcfe36dc897e2615dc793b7d3097f54d359918fc448754a517e6f23044ccf83","https://files.pythonhosted.org/packages/d6/50/56cf20e2ee5127b603b81d5a69580a1a325083e2b921aa8f067da83927c0/backports_strenum-1.3.1-py3-none-any.whl"),
("tqdm-4.67.1-py3-none-any.whl",78540,"26445eca388f82e72884e0d580d5464cd801a3ea01e63e5601bdff9ba6a48de2","https://files.pythonhosted.org/packages/d0/30/dc54f88dd4a2b5dc8a0279bdd7270e735851848b762aeb1c1184ed1f6b14/tqdm-4.67.1-py3-none-any.whl"),
("typing_extensions-4.16.0-py3-none-any.whl",45571,"481caa481374e813c1b176ada14e97f1f67a4539ce9cfeb3f350d78d6370c2e8","https://files.pythonhosted.org/packages/49/d3/b8441a820a491ddfc024b0b0cf0393375b75ea13866d9c66727e54c2fc80/typing_extensions-4.16.0-py3-none-any.whl"),
("protobuf-7.37.1-cp310-abi3-manylinux2014_x86_64.whl",360691,"bd78ca54d30a0569dafd4230d20891906145c06a98343e83bf71b186fca81417","https://files.pythonhosted.org/packages/75/4d/b7a3fe939b2401acba4492e7b19881c001cc3de7a2e500147cb7832b880c/protobuf-7.37.1-cp310-abi3-manylinux2014_x86_64.whl"),
("ml_dtypes-0.7.0-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",463670,"3c4e47f553a04d33886160a9600e2313e5bee8c1c3da997baa23c8fecbfab189","https://files.pythonhosted.org/packages/98/cc/d6949ae90ff708e8b9f1889f4e6bdb74c31b2603fa29936a97b52dd784fa/ml_dtypes-0.7.0-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl"),
("numpy-2.3.5-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",16606086,"0d8163f43acde9a73c2a33605353a4f1bc4798745a8b1d73183b28e5b435ae28","https://files.pythonhosted.org/packages/b6/23/2a1b231b8ff672b4c450dac27164a8b2ca7d9b7144f9c02d2396518352eb/numpy-2.3.5-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl"),
("scipy-1.17.0-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",35009148,"9eeb9b5f5997f75507814ed9d298ab23f62cf79f5a3ef90031b1ee2506abdb5b","https://files.pythonhosted.org/packages/d1/fe/66d73b76d378ba8cc2fe605920c0c75092e3a65ae746e1e767d9d020a75a/scipy-1.17.0-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl"),
)
assert sum(n for _,n,_,_ in FILES)<100_000_000

def check(path,n,h):
    if path.is_symlink() or not path.is_file() or path.stat().st_size!=n:
        raise ValueError("Wrong pinned file size: "+path.name)
    with path.open("rb") as f:
        if hashlib.file_digest(f,"sha256").hexdigest()!=h:
            raise ValueError("Wrong pinned file hash: "+path.name)

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("destination",type=Path)
    p.add_argument("--reuse-verified",action="store_true")
    a=p.parse_args()
    if sys.version_info[:2]!=(3,12) or sys.platform!="linux":
        raise ValueError("Expected Linux CP312 x86_64")
    if not a.reuse_verified:
        a.destination.mkdir(parents=True,exist_ok=False)
    for name,n,h,url in FILES:
        if not a.reuse_verified:
            with urlopen(url,timeout=60) as response:
                raw=response.read(n+1)
            if len(raw)!=n or hashlib.sha256(raw).hexdigest()!=h:
                raise ValueError("Upstream byte mismatch: "+name)
            (a.destination/name).write_bytes(raw)
        check(a.destination/name,n,h)
        print("verified",name,n,flush=True)
    # LiteRT 2.5.0 metadata unconditionally lists backports.strenum, whose wheel
    # requires Python <3.11. Audited exact wheel uses stdlib enum.StrEnum on
    # >=3.11 in all six AOT vendor modules; CPU Interpreter does not use
    # those optional modules. Do not install an incompatible backport or
    # override Requires-Python; this scoped diagnostic is not a product runtime.
    wheels=[str(a.destination/name) for name,*_ in FILES if name.endswith(".whl")
            and not name.startswith("backports_strenum-")]
    subprocess.run([sys.executable,"-m","pip","install","--no-index","--no-deps","--no-compile",
                    "--disable-pip-version-check","--target",str(a.destination/"runtime"),*wheels],
                   check=True)
if __name__=="__main__":
    main()
