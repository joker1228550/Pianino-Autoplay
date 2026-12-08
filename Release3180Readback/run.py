"""Read the published stable channel using the unchanged 3.17.10 Windows client."""
import argparse, os, re, shutil, subprocess, sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
UPGRADE=ROOT/"Release3180Upgrade"
sys.path.insert(0,str(UPGRADE))
from upgrade_contract3180 import (APP,RUNNER,VERSION,BASELINE_VERSION,BASELINE,BASELINE_APP_SHA,BASELINE_UPDATER_SHA,
    PRODUCTION_FILES,baseline_files,inspect_update,inventory,read,require,sha,validate_inputs,verify_feed_shape,write_new)
from download_public3180 import download
FEED_URL="https://drive.google.com/uc?export=download&id=10koSxg68qmzfcyArJFM3Q4iw6K9b8unb"
CHECKS=("exact_original_native_client","unchanged_original_official_channel_and_key","exact_anonymous_permanent_feed_bytes",
        "original_transport_accepts_published_signature","original_client_detects_new_version","original_transport_downloads_exact_published_zip",
        "published_zip_binds_all_candidate_files","original_client_and_public_feed_unchanged")
FLAGS=("native_windows","anonymous","signature_verified","update_available","package_download_verified","all_package_members_verified","original_client_unchanged")
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--root",type=Path,required=True)
    parser.add_argument("--output",type=Path,required=True)
    args=parser.parse_args()
    root=args.root.resolve()
    root.mkdir(parents=True,exist_ok=False)
    output=args.output.resolve()
    require(not output.exists() and not output.is_relative_to(root),"Separate public receipt required")
    record={"schema":"pianino-permanent-readback3180-v1","passed":False,"version":VERSION,
            "original_client_version":BASELINE_VERSION,"failure_stage":"INPUTS","checks":{name:False for name in CHECKS},
            "installation_executed":False,"rollback_executed":False,"stable_feed_written_by_probe":False,
            "private_logs_exported":False,"private_profiles_exported":False}
    record.update({name:False for name in FLAGS})
    try:
        require(sys.platform=="win32" and sys.version_info>=(3,11),"Native Windows required")
        inputs=UPGRADE/"upgrade-inputs3180.json"
        pins=validate_inputs(inputs,UPGRADE)
        live=dict(pins)
        live["feed"]={**pins["feed"],"url":FEED_URL}
        record.update({"feed":live["feed"],"package":pins["package"],"application_sha256":pins["application_sha256"]})
        before_inputs=sha(inputs)
        record["failure_stage"]="DOWNLOAD_PUBLIC_INPUTS"
        paths={}
        for role,pin in (("baseline",BASELINE),("feed",live["feed"])):
            target=root/(role+(".json" if role=="feed" else ".zip"))
            download(pin["url"],pin["sha256"],pin["bytes"],target,root/(role+"-receipt.json"),"json" if role=="feed" else "zip",200000 if role=="feed" else 64*1024*1024)
            paths[role]=target
        verify_feed_shape(paths["feed"],live)
        files=baseline_files(paths["baseline"])
        runtime=root/"Runtime"
        runtime.mkdir()
        for name in PRODUCTION_FILES:
            dest=runtime/name
            dest.parent.mkdir(parents=True,exist_ok=True)
            dest.write_bytes(files[name])
        require(sha(runtime/APP)==BASELINE_APP_SHA and sha(runtime/"Pianino.Updater.exe")==BASELINE_UPDATER_SHA,"Original runtime differs")
        shutil.copyfile(runtime/(APP+".config"),runtime/(RUNNER+".config"))
        compiler=Path(os.environ["WINDIR"])/"Microsoft.NET/Framework64/v4.0.30319/csc.exe"
        compiler_sha=sha(compiler)
        driver=runtime/RUNNER
        record["failure_stage"]="COMPILE"
        command=[compiler,"/nologo","/langversion:5","/platform:anycpu","/target:exe","/r:System.Core.dll",
                 "/r:System.Web.Extensions.dll","/r:System.Net.Http.dll","/r:System.IO.Compression.dll",
                 "/r:"+str(runtime/APP),"/out:"+str(driver),Path(__file__).with_name("VerifyPermanentReadback3180.cs")]
        compiled=subprocess.run([str(x) for x in command],cwd=runtime,capture_output=True,timeout=60)
        if compiled.returncode:
            record["compiler_codes"]=[x.decode() for x in sorted(set(re.findall(rb"CS[0-9]{4}",compiled.stdout+compiled.stderr)))]
        require(compiled.returncode==0,"Compile failed")
        before=inventory(runtime)
        report=root/"native-report.json"
        downloads=root/"Downloads"
        record["failure_stage"]="ORIGINAL_CLIENT_TRANSPORT"
        completed=subprocess.run([str(x) for x in (driver,paths["feed"],live["feed"]["sha256"],pins["package"]["sha256"],
                         pins["application_sha256"],downloads,report)],cwd=runtime,capture_output=True,timeout=420)
        detail=read(report,65536)
        rows=detail.get("checks")
        require(type(rows) is list and len(rows)<=len(CHECKS) and [r.get("name") for r in rows]==list(CHECKS[:len(rows)])
                and all(set(r)=={"name","passed"} and type(r["passed"]) is bool for r in rows),"Invalid native checks")
        record["checks"].update({r["name"]:r["passed"] for r in rows})
        record.update({name:detail.get(name) is True for name in FLAGS})
        require(completed.returncode==0 and detail.get("passed") is True
                and detail.get("schema")=="pianino-native-permanent-readback3180-v1"
                and detail.get("driver_sha256")==sha(driver)
                and detail.get("original_client_version")==BASELINE_VERSION and detail.get("original_client_sha256")==BASELINE_APP_SHA
                and len(rows)==len(CHECKS) and all(record["checks"].values()) and all(record[name] for name in FLAGS)
                and all(detail.get(name) is False for name in ("installation_executed","rollback_executed","application_entrypoint_executed","updater_entrypoint_executed")),
                "Original client readback failed")
        record["failure_stage"]="PACKAGE_CLOSURE"
        packages=list(downloads.glob("*.zip"))
        require(len(packages)==1 and sha(packages[0])==pins["package"]["sha256"] and packages[0].stat().st_size==pins["package"]["bytes"],"Package bytes differ")
        inspect_update(packages[0],VERSION,pins["application_sha256"])
        require(inventory(runtime)==before and sha(compiler)==compiler_sha and sha(inputs)==before_inputs
                and validate_inputs(inputs,UPGRADE)==pins and sha(paths["feed"])==live["feed"]["sha256"] and sha(paths["baseline"])==BASELINE["sha256"],
                "Inputs changed")
        record.update({"passed":True,"failure_stage":"NONE","inputs_unchanged":True})
    except Exception as error:
        # Only the phase, fixed check flags, and bounded compiler codes are public.
        pass
    finally:
        write_new(output,record)
    print("PERMANENT_READBACK_PASSED" if record["passed"] else "PERMANENT_READBACK_FAILED_"+record["failure_stage"])
    return 0 if record["passed"] else 1
if __name__=="__main__":
    raise SystemExit(main())
