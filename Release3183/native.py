#!/usr/bin/env python3
"""Build a narrow 3.18.3 hotfix over the exact tested 3.18.2 source.

The earlier 3.18.0 and 3.18.2 overlays are immutable inputs. Retain the entire
Windows regression suite, and require the new native scroll and PCM artifacts.
No signing or stable channel publication.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import sys
import wave

HERE=Path(__file__).resolve().parent
OLD=HERE.parent/"Release3182"
spec=importlib.util.spec_from_file_location("predecessor3182", OLD/"native.py")
previous=importlib.util.module_from_spec(spec)
spec.loader.exec_module(previous)
native=previous.native
from prepare_overlay3180 import inventory,require,safe_name,sha,tree_hash,write_new

VERSION="3.18.3.0"
BASE_TREE="b1dc14ff83489a4636581bcf369d2bc0576650f91e4fe4ef1c27ce37f5c7aed6"
def gitblob(data):
    return hashlib.sha1(("blob "+str(len(data))+"\0").encode("ascii")+data).hexdigest()

def prepare(root, *, source_only=False):
    previous.prepare(root,source_only=source_only)
    receipt_path=root/"Evidence/source-identity.json"
    old=native.read(receipt_path)
    require(old["candidate_version"]=="3.18.2.0" and old["candidate_tree_sha256"]==BASE_TREE
            and old["candidate_file_count"]==1001,"Released 3.18.2 source differs")
    patch_path=HERE/"Overlay/manifest.json"
    patch=native.read(patch_path)
    require(patch["schema"]=="pianino-hotfix3183-v1" and patch["baseline_version"]=="3.18.2.0"
            and patch["baseline_tree_sha256"]==BASE_TREE and patch["version"]==VERSION,
            "Hotfix identity differs")
    patchdir=HERE/"Overlay/files"
    require(set(inventory(patchdir))=={name for name,pin in patch["files"].items() if "edits" not in pin}
            and len(patch["files"])==11,"Patch closure differs")
    expected=dict(old["source_files_sha256"])
    changes={}
    patch_bytes={}
    for name,pin in patch["files"].items():
        safe_name(name)
        require(name in expected and not name.startswith("SongRecognitionWorker/") and
                expected[name]==pin["before_sha256"],"Exact 3.18.2 predecessor differs: "+name)
        if "edits" in pin:
            # Apply reviewed unique-anchor changes only to the exact predecessor.
            data=(root/"CandidateA"/name).read_bytes()
            require(hashlib.sha256(data).hexdigest()==pin["before_sha256"],"Metadata predecessor differs: "+name)
            value=data.decode("utf-8")
            for before,after in pin["edits"]:
                require(value.count(before)==1,"Metadata anchor differs: "+name)
                value=value.replace(before,after)
            data=value.encode("utf-8")
        else:
            data=(patchdir/name).read_bytes()
        patch_bytes[name]=data
        require(gitblob(data)==pin["after_git_blob_sha1"],"Reviewed patch bytes differ: "+name)
        expected[name]=hashlib.sha256(data).hexdigest()
        changes[name]={"before_sha256":pin["before_sha256"],"after_sha256":expected[name]}
    for candidate in ("CandidateA","CandidateB"):
        directory=root/candidate
        require(inventory(directory)==old["source_files_sha256"],"Candidate input differs")
        for name,pin in changes.items():
            dest=directory/name
            require(sha(dest)==pin["before_sha256"],"Predecessor changed")
            dest.write_bytes(patch_bytes[name])
        require(inventory(directory)==expected,"Unexpected source changes")
    saved=root/"Evidence/source-identity3182-predecessor.json"
    shutil.copyfile(receipt_path,saved)
    receipt=dict(old)
    receipt.update(candidate_version=VERSION,candidate_tree_sha256=tree_hash(expected),
                   source_files_sha256=expected,candidate_file_count=len(expected),
                   predecessor_source_tree_sha256=BASE_TREE,predecessor_source_identity_sha256=sha(saved),
                   hotfix_manifest_sha256=sha(patch_path),hotfix_files=changes,
                   scope="Exact released 3.18.2 source plus reviewed 3.18.3 focus-pause fixes; unsigned native candidate.")
    combined=dict(old["changes"])
    for name,pin in changes.items():
        combined[name]={"before_sha256":combined.get(name,{}).get("before_sha256",pin["before_sha256"]),
                        "after_sha256":pin["after_sha256"]}
    receipt["changes"]=combined
    temporary=receipt_path.with_suffix(".new")
    write_new(temporary,receipt)
    temporary.replace(receipt_path)
    print(json.dumps({"prepared":True,"version":VERSION,"patch_files":len(changes),"source_tree_sha256":receipt["candidate_tree_sha256"]}))

def require_new_audio(root):
    path=root/"Evidence/Gates/focused-manual31710/artifacts/manual-audio3182.wav"
    require(path.is_file(),"Required dense recorded-piano WAV not generated")
    with wave.open(str(path),"rb") as audio:
        require(audio.getnchannels()==1 and audio.getsampwidth()==2 and audio.getframerate()==44100 and
                audio.getnframes()==125*882,"Wrong PCM evidence")
    record={"schema":"pianino3182-physical-scroll-and-pcm-v1","native_scroll_drag_sha256":sha(root/"Evidence/Gates/neon-ui3180/artifacts/scroll-drag3182-native.png"),
            "pcm_wav_sha256":sha(path),"pcm_frames":125*882,"actual_hardware_sound_claimed":False}
    write_new(root/"Evidence/hotfix3182-artifacts.json",record)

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
    from functools import partial
    native.verify_usability_coverage = partial(native.verify_usability_coverage, version=VERSION)
    if args.stage=="build":
        native.build(root)
        (root/"Delivery/Pianino_Studio_3.18.0_Native_Candidate_Runtime.zip").rename(root/"Delivery/Pianino_Studio_3.18.3_Native_Candidate_Runtime.zip")
    elif args.stage=="neon":
        require(native.neon(root)["passed"],"Hotfix native GUI acceptance failed")
        require((root/"Evidence/Gates/neon-ui3180/artifacts/scroll-drag3182-native.png").is_file(),"Missing active-drag native screenshot")
        for profile in ("1920-100","1366-100","1366-125","1024-125"):
            require((root/"Evidence/Gates/neon-catalog3180/artifacts"/("catalog-metrics3182-"+profile+".png")).is_file(),"Missing catalog metrics screenshot: "+profile)
    elif args.stage=="focused":
        native.focused(root)
        require_new_audio(root)
    else:
        getattr(native,args.stage)(root)
if __name__=="__main__":
    main()
