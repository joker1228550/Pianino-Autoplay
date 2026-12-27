#!/usr/bin/env python3
"""Build a narrow 3.18.1 hotfix on the byte-exact released 3.18.0 source.

Keep every original native gate. No signing or stable channel publication.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import sys

HERE=Path(__file__).resolve().parent
OLD=HERE.parent/"Release3180"
sys.path.insert(0,str(OLD))
import native_validation3180 as native
from prepare_overlay3180 import inventory,require,safe_name,sha,tree_hash,write_new

VERSION="3.18.1.0"
BASE_TREE="19c3a0bd8e3bd1aacd21194df8a22070e5271f67a76c4f5c3eb6bff428e80f58"
def gitblob(data):
    return hashlib.sha1(("blob "+str(len(data))+"\0").encode("ascii")+data).hexdigest()
def prepare(root, *, source_only=False):
    native.prepare(root,OLD/"Overlay",source_only=source_only)
    receipt_path=root/"Evidence/source-identity.json"
    old=native.read(receipt_path)
    require(old["candidate_version"]=="3.18.0.0" and old["candidate_tree_sha256"]==BASE_TREE
            and old["candidate_file_count"]==1001,"Released 3.18.0 source differs")
    patch_path=HERE/"Overlay/manifest.json"
    patch=native.read(patch_path)
    require(patch["schema"]=="pianino-hotfix3181-v1" and patch["baseline_version"]=="3.18.0.0"
            and patch["baseline_tree_sha256"]==BASE_TREE and patch["version"]==VERSION,
            "Hotfix identity differs")
    patchdir=HERE/"Overlay/files"
    require(set(inventory(patchdir))==set(patch["files"]) and len(patch["files"])==20,"Patch closure differs")
    expected=dict(old["source_files_sha256"])
    new_changes={}
    for name,pin in patch["files"].items():
        safe_name(name)
        require(name in expected and not name.startswith("SongRecognitionWorker/") and
                expected[name]==pin["before_sha256"],"Original source identity differs: "+name)
        source=patchdir/name
        data=source.read_bytes()
        require(gitblob(data)==pin["after_git_blob_sha1"],"Reviewed patch bytes differ: "+name)
        expected[name]=hashlib.sha256(data).hexdigest()
        new_changes[name]={"before_sha256":pin["before_sha256"],"after_sha256":expected[name]}
    for candidate in ("CandidateA","CandidateB"):
        directory=root/candidate
        require(inventory(directory)==old["source_files_sha256"],"Candidate input differs")
        for name,pin in new_changes.items():
            dest=directory/name
            require(sha(dest)==pin["before_sha256"],"Hotfix predecessor changed")
            shutil.copyfile(patchdir/name,dest)
        require(inventory(directory)==expected,"Hotfix changed unexpected source bytes")
    saved=root/"Evidence/source-identity3180-predecessor.json"
    shutil.copyfile(receipt_path,saved)
    receipt=dict(old)
    receipt.update(candidate_version=VERSION,candidate_tree_sha256=tree_hash(expected),
                   source_files_sha256=expected,candidate_file_count=len(expected),
                   predecessor_source_tree_sha256=BASE_TREE,predecessor_source_identity_sha256=sha(saved),
                   hotfix_manifest_sha256=sha(patch_path),hotfix_files=new_changes,
                   scope="Exact released 3.18.0 source plus reviewed 3.18.1 fixes; unsigned native candidate.")
    combined=dict(old["changes"])
    for name,pin in new_changes.items():
        combined[name]={"before_sha256":combined[name]["before_sha256"],"after_sha256":pin["after_sha256"]}
    receipt["changes"]=combined
    temporary=receipt_path.with_suffix(".new")
    write_new(temporary,receipt)
    temporary.replace(receipt_path)
    print(json.dumps({"prepared":True,"version":VERSION,"patch_files":len(new_changes),"source_tree_sha256":receipt["candidate_tree_sha256"]}))

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage",choices=("prepare","build","neon","early","focused","test","integrations"))
    parser.add_argument("--root",type=Path,required=True)
    args=parser.parse_args()
    root=args.root.resolve()
    if args.stage=="prepare":
        prepare(root)
        return
    receipt=native.read(root/"Evidence/source-identity.json")
    require(receipt["candidate_version"]==VERSION and receipt["predecessor_source_tree_sha256"]==BASE_TREE
            and receipt["hotfix_manifest_sha256"]==sha(HERE/"Overlay/manifest.json"),"Hotfix receipt differs")
    native.CONFIG["candidate_version"]=VERSION
    # Keep every coverage/hash/identity assertion, but expect the version built by this hotfix.
    from functools import partial
    native.verify_usability_coverage = partial(native.verify_usability_coverage, version=VERSION)
    if args.stage=="build":
        native.build(root)
        (root/"Delivery/Pianino_Studio_3.18.0_Native_Candidate_Runtime.zip").rename(root/"Delivery/Pianino_Studio_3.18.1_Native_Candidate_Runtime.zip")
    elif args.stage=="neon":
        require(native.neon(root)["passed"],"Hotfix native GUI acceptance failed")
    else:
        getattr(native,args.stage)(root)
if __name__=="__main__":
    main()
