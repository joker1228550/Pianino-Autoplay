"""Run supplemental checks on the already signed 3.18.0 candidate."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import zipfile

sys.path.insert(0,str(Path(__file__).resolve().parents[1] / "Release3180Upgrade"))
from upgrade_contract3180 import BASELINE, APP, RUNNER, VERSION, baseline_files, inspect_update, sha, validate_inputs, verify_feed_shape
from download_public3180 import download

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--root",type=Path,required=True)
    parser.add_argument("--output",type=Path,required=True)
    args=parser.parse_args()
    root=args.root.resolve()
    root.mkdir(parents=True,exist_ok=False)
    output=args.output.resolve()
    output.mkdir(parents=True,exist_ok=False)
    helper=Path(__file__).resolve().parents[1] / "Release3180Upgrade"
    pins=validate_inputs(helper / "upgrade-inputs3180.json",helper)
    expected_app="b7b3616075a9a22ec8895550189c16eee05436acf550201eadeb596a8073e6ca"
    if pins["application_sha256"]!=expected_app:
        raise ValueError("Unexpected candidate")
    paths={}
    for role,pin in {"baseline":BASELINE,"feed":pins["feed"],"package":pins["package"]}.items():
        target=root / (role+(".json" if role=="feed" else ".zip"))
        download(pin["url"],pin["sha256"],pin["bytes"],target,root/(role+"-receipt.json"),"json" if role=="feed" else "zip",200000 if role=="feed" else 64*1024*1024)
        paths[role]=target
    verify_feed_shape(paths["feed"],pins)
    manifest=inspect_update(paths["package"],VERSION,expected_app)
    original=baseline_files(paths["baseline"])
    corpus=root/"corpus"
    corpus.mkdir()
    for name,data in original.items():
        if name.startswith("playlist/"):
            p=corpus/name[len("playlist/"):]
            p.parent.mkdir(parents=True,exist_ok=True)
            p.write_bytes(data)
    if len(list(corpus.glob("*.txt")))!=128:
        raise ValueError("Unexpected corpus")
    source=Path(__file__).with_name("Supplemental3180.cs")
    runtime=root/"Runtime"
    runtime.mkdir()
    with zipfile.ZipFile(paths["package"]) as archive:
        for name,digest in manifest.items():
            dest=runtime/name
            dest.parent.mkdir(parents=True,exist_ok=True)
            dest.write_bytes(archive.read("App/"+name))
            if sha(dest)!=digest:raise ValueError("Runtime differs")
    shutil.copyfile(runtime/(APP+".config"),runtime/(RUNNER+".config"))
    compiler=Path(os.environ["WINDIR"])/"Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    command=[compiler,"/nologo","/langversion:5","/platform:anycpu","/target:exe","/r:System.Core.dll","/r:System.Web.Extensions.dll","/r:System.Drawing.dll","/r:System.Windows.Forms.dll","/r:System.Configuration.dll","/r:"+str(runtime/APP),"/r:"+str(runtime/"WindowsInput.dll"),"/r:"+str(runtime/"DarkUI.dll"),"/out:"+str(runtime/RUNNER),source]
    result=subprocess.run([str(x) for x in command],capture_output=True,timeout=60)
    if result.returncode:
        # Compiler output concerns only public test source; do not export runner paths.
        print("SUPPLEMENTAL_COMPILER_FAILED")
        import re
        print(" ".join(x.decode() for x in sorted(set(re.findall(rb"CS[0-9]{4}",result.stdout+result.stderr)))))
        return 1
    env=dict(os.environ)
    env["PIANINO_OFFLINE_METADATA"]="1"
    for key in ["PIANINO_PROFILE_ROOT","PIANINO_SETTINGS_PROFILE","PIANINO_PLAYLIST_PROFILE","PIANINO_BROWSER_PROFILE","PIANINO_LOGS_PROFILE"]:
        env.pop(key,None)
    failures=[]
    for mode,timeout in [("corpus",180),("idle",690)]:
        path=output/(mode+".json")
        completed=subprocess.run([str(runtime/RUNNER),mode,str(corpus),str(path)],cwd=runtime,env=env,timeout=timeout)
        if completed.returncode or not path.is_file():
            failures.append(mode)
        else:
            report=json.loads(path.read_text(encoding="utf-8-sig"))
            if report.get("passed") is not True or report.get("application_sha256")!=expected_app:failures.append(mode)
    if any(sha(runtime/n)!=v for n,v in manifest.items()):
        raise ValueError("Candidate bytes changed")
    if any(sha(corpus/n[len("playlist/"):])!=hashlib.sha256(v).hexdigest() for n,v in original.items() if n.startswith("playlist/")):
        raise ValueError("Corpus bytes changed")
    print("SUPPLEMENTAL_PASS" if not failures else "SUPPLEMENTAL_FAILED_"+",".join(failures))
    return int(bool(failures))
if __name__=="__main__":
    raise SystemExit(main())
