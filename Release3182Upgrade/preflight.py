"""Public package preflight; unsigned state is never release acceptance."""
import argparse, sys
from pathlib import Path
import zipfile
from upgrade_contract3182 import (baseline_files, inspect_update, validate_inputs, verify_feed_shape, APP, VERSION, BASELINE_VERSION, BASELINE, BASELINE_APP_SHA, BASELINE_UPDATER_SHA, PRODUCTION_FILES, read, require, sha, write_new)
from download_public3182 import download
from release_pins3182 import (HERE,APP_SHA,PACKAGE,PREVIOUS_FEED,PREVIOUS_PACKAGE,PINS,verify_signature,digest)

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--root",type=Path,required=True)
    parser.add_argument("--output",type=Path,required=True)
    args=parser.parse_args()
    args.root.mkdir(parents=True,exist_ok=False)
    record={"schema":"pianino3182-public-preflight-v1","version":VERSION,"passed":False,"signed_feed_verified":False,
            "upgrade_rollback_verified":False,"stable_feed_written":False,"application_sha256":APP_SHA,"status":"FAIL","failure_stage":"PUBLIC_BASELINE"}
    try:
        paths={}
        for role,pin in (("baseline",BASELINE),("candidate",PACKAGE),("old-feed",PREVIOUS_FEED),("old-package",PREVIOUS_PACKAGE)):
            p=args.root/(role+(".json" if role.endswith("feed") else ".zip"))
            download(pin["url"],pin["sha256"],pin["bytes"],p,args.root/(role+"-receipt.json"),"json" if role.endswith("feed") else "zip",200000 if role.endswith("feed") else 64*1024*1024)
            paths[role]=p
        baseline=baseline_files(paths["baseline"])
        old_hashes=inspect_update(paths["old-package"],BASELINE_VERSION,BASELINE_APP_SHA)
        verify_signature(baseline["update-channel.json"],paths["old-feed"],BASELINE_VERSION,PREVIOUS_PACKAGE)
        require(all(digest(baseline[n])==h for n,h in old_hashes.items()),"Baseline differs from signed 3.18.1")
        candidate=inspect_update(paths["candidate"],VERSION,APP_SHA)
        require(candidate["Pianino.Updater.exe"]=="1d7715ad031d4a69c06b77721ccb7957c092fb7c5a2b381e3a209177a7eb8af4","Candidate updater differs")
        record.update({"exact_old_signed_runtime":True,"baseline_playlist_count":128,"package_sha256":sha(paths["candidate"]),
            "candidate_files":len(candidate),"status":"READY_AWAITING_SIGNED_FEED"})
        inputs=HERE/"upgrade-inputs3182.json"
        if inputs.is_file():
            record['failure_stage']='HARNESS_IDENTITY'
            raw=read(inputs,65536)
            record['helper_hash_mismatches']=[name for name,expected in raw.get('harness_files_sha256',{}).items() if name in __import__('upgrade_contract3182').HARNESS_FILES and sha(HERE/name)!=expected]
            pins=validate_inputs(inputs,HERE)
            record['failure_stage']='RELEASE_PINS'
            require(all(pins[k]==v for k,v in PINS.items()),"Release pins changed")
            p=args.root/"signed-feed.json"
            row=pins["feed"]
            record["failure_stage"]="SIGNED_FEED_DOWNLOAD"
            download(row["url"],row["sha256"],row["bytes"],p,args.root/"signed-feed-receipt.json","json",200000)
            record['failure_stage']='SIGNED_FEED_SHAPE'
            verify_feed_shape(p,pins)
            record['failure_stage']='SIGNED_FEED_SIGNATURE'
            verify_signature(baseline["update-channel.json"],p,VERSION,PACKAGE)
            record.update({"signed_feed_verified":True,"signed_feed_sha256":sha(p),"status":"SIGNED_FEED_VERIFIED_NATIVE_UPGRADE_REQUIRED"})
        record["passed"]=True
        record["failure_stage"]="NONE"
    except Exception as error:
        record["error_type"]=type(error).__name__
    finally:
        write_new(args.output,record)
    print(record["status"])
    return 0 if record["passed"] else 1
if __name__=="__main__":
    raise SystemExit(main())
