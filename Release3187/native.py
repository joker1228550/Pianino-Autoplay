#!/usr/bin/env python3
"""Exact 3.18.6 predecessor, reviewed Neon Performance candidate. No signing or publication."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import sys
import wave

HERE=Path(__file__).resolve().parent
OLD=HERE.parent/"Release3186"
spec=importlib.util.spec_from_file_location("predecessor3186", OLD/"native.py")
previous=importlib.util.module_from_spec(spec)
spec.loader.exec_module(previous)
native=previous.native
from prepare_overlay3180 import inventory,require,safe_name,sha,tree_hash,write_new

VERSION="3.18.7.0"
BASE_TREE="e891561c8d86f8bfa36eacbf51dcd4cf2b9ae5b30d126ccf055ecb886f2fa9df"

ADDITIONS=("Tower Unite Instrument Autoplayer/Core/Performance3187.cs", "Tower Unite Instrument Autoplayer/Core/PerformanceTraining3187.cs", "Tower Unite Instrument Autoplayer/Core/PerformanceTimeline3187.cs", "Tower Unite Instrument Autoplayer/GUI/GraphicalUserInterface.Performance3187.cs", "Tower Unite Instrument Autoplayer/Core/AssistLocalTransport3187.cs", "Tower Unite Instrument Autoplayer/GUI/PerformancePlayForm3187.cs", "Tower Unite Instrument Autoplayer/Core/PerformanceHistory3187.cs", "Tower Unite Instrument Autoplayer/GUI/PerformanceHistoryForm3187.cs", "Tower Unite Instrument Autoplayer/Core/AdaptivePerformancePlan3187.cs", "Tests/Performance3187GuiRegressionTests.cs", "Tower Unite Instrument Autoplayer/Core/GameAssistKeyboardPlan3187.cs", "Tower Unite Instrument Autoplayer/Core/GameAssistRuntime3187.cs", "Tower Unite Instrument Autoplayer/GUI/GameAssistWindowsOutput3187.cs", "Tower Unite Instrument Autoplayer/GUI/PerformanceGameForm3187.cs", "Tests/GameAssistWindows3187GuiRegressionTests.cs", "Tower Unite Instrument Autoplayer/Core/MidiSourceAnalysis3187.cs",)

def patch_identity(path):
    digest=hashlib.sha256()
    for part in ("manifest.json",)+ADDITIONS:
        target=path.parent/part if part=="manifest.json" else path.parent/"files"/part
        data=target.read_bytes()
        digest.update(part.encode("utf-8")+b"\0"+len(data).to_bytes(8,"big")+data)
    return digest.hexdigest()

def prepare(root, *, source_only=False):
    previous.prepare(root,source_only=source_only)
    receipt_path=root/"Evidence/source-identity.json"
    old=native.read(receipt_path)
    require(old["candidate_version"]=="3.18.6.0" and old["candidate_tree_sha256"]==BASE_TREE
            and old["candidate_file_count"]==1001,"Exact 3.18.6 source differs")
    patch_path=HERE/"Overlay/manifest.json"
    patch=native.read(patch_path)
    require(patch["schema"]=="pianino-hotfix3187-anchored-v1" and patch["baseline_version"]=="3.18.6.0"
            and patch["baseline_tree_sha256"]==BASE_TREE and patch["version"]==VERSION,
            "Hotfix identity differs")
    require(patch["additions"]==list(ADDITIONS),"Reviewed additions differ")
    require(len(patch["files"])==26,"Incomplete reviewed performance, guarded game interface and catalog stability patch")
    expected=dict(old["source_files_sha256"])
    changes={}
    patch_bytes={}
    for name,pin in patch["files"].items():
        safe_name(name)
        require(name in expected and not name.startswith("SongRecognitionWorker/") and
                expected[name]==pin["before_sha256"],"Exact predecessor differs: "+name)
        source=(root/"CandidateA"/name).read_bytes()
        require(hashlib.sha256(source).hexdigest()==pin["before_sha256"],"Predecessor bytes differ: "+name)
        value=source.decode("utf-8")
        for before,after in pin["edits"]:
            require(value.count(before)==1,"Review anchor differs: "+name+": "+before[:100])
            value=value.replace(before,after)
        data=value.encode("utf-8")
        patch_bytes[name]=data
        expected[name]=hashlib.sha256(data).hexdigest()
        changes[name]={"before_sha256":pin["before_sha256"],"after_sha256":expected[name]}
    for name in ADDITIONS:
        safe_name(name)
        require(name not in expected,"Addition already exists")
        data=(patch_path.parent/"files"/name).read_bytes()
        patch_bytes[name]=data
        expected[name]=hashlib.sha256(data).hexdigest()
        changes[name]={"before_sha256":None,"after_sha256":expected[name]}
    for candidate in ("CandidateA","CandidateB"):
        directory=root/candidate
        require(inventory(directory)==old["source_files_sha256"],"Candidate input differs")
        for name,pin in changes.items():
            dest=directory/name
            if pin["before_sha256"] is None:
                require(not dest.exists(),"Addition collision")
                dest.parent.mkdir(parents=True,exist_ok=True)
            else:
                require(sha(dest)==pin["before_sha256"],"Predecessor changed")
            dest.write_bytes(patch_bytes[name])
        require(inventory(directory)==expected,"Unexpected source changes")
    saved=root/"Evidence/source-identity3186-predecessor.json"
    shutil.copyfile(receipt_path,saved)
    receipt=dict(old)
    receipt.update(candidate_version=VERSION,candidate_tree_sha256=tree_hash(expected),
                   source_files_sha256=expected,candidate_file_count=len(expected),
                   predecessor_source_tree_sha256=BASE_TREE,predecessor_source_identity_sha256=sha(saved),
                   hotfix_manifest_sha256=patch_identity(patch_path),hotfix_files=changes,
                   scope="3.18.6 source plus bounded performance dialogs, adaptive local assist, stable serialization, fixed-chart history, guarded fixed game output and HUD; unsigned development candidate.")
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
    parser.add_argument("stage",choices=("prepare","prepare-source-only","build","neon","early","focused","test","integrations","performance-ui"))
    parser.add_argument("--root",type=Path,required=True)
    args=parser.parse_args()
    root=args.root.resolve()
    if args.stage in ("prepare","prepare-source-only"):
        prepare(root,source_only=args.stage=="prepare-source-only")
        return
    receipt=native.read(root/"Evidence/source-identity.json")
    require(receipt["candidate_version"]==VERSION and receipt["predecessor_source_tree_sha256"]==BASE_TREE
            and receipt["hotfix_manifest_sha256"]==patch_identity(HERE/"Overlay/manifest.json"),"Hotfix receipt differs")
    native.CONFIG["candidate_version"]=VERSION
    from functools import partial
    native.verify_usability_coverage = partial(native.verify_usability_coverage, version=VERSION)
    if args.stage=="build":
        native.build(root)
        (root/"Delivery/Pianino_Studio_3.18.0_Native_Candidate_Runtime.zip").rename(root/"Delivery/Pianino_Studio_3.18.7_Native_Candidate_Runtime.zip")
    elif args.stage=="neon":
        require(native.neon(root)["passed"],"Hotfix native GUI acceptance failed")
        require((root/"Evidence/Gates/neon-ui3180/artifacts/scroll-drag3182-native.png").is_file(),"Missing active-drag native screenshot")
        require((root/"Evidence/Gates/neon-catalog3180/artifacts/catalog3187-targeted-cover.png").is_file(),"Missing targeted cover replacement evidence")
        for profile in ("1920-100","1366-100","1366-125","1024-125"):
            require((root/"Evidence/Gates/neon-catalog3180/artifacts"/("catalog-metrics3182-"+profile+".png")).is_file(),"Missing catalog metrics screenshot: "+profile)
    elif args.stage=="performance-ui":
        images=("performance3187-main-100.png","performance3187-main-125.png","performance3187-setup.png",
                "performance3187-game-analysis.png","performance3187-notices-100.png","performance3187-notices-125.png","performance3187-game-overlay.png","performance3187-game-adaptive.png","performance3187-practice-setup.png",
                "performance3187-setup-compact.png","performance3187-midi.png","performance3187-launch.png",
                "performance3187-practice-100.png","performance3187-practice-125.png")+tuple(
            "performance3187-"+kind+"-"+str(percent)+".png"
            for percent in (100,125) for kind in ("calibration","live","paused","result","history","records","notices-compact"))
        result=native.run_gate(root,"performance-ui3187",("--performance-ui3187",),150,gui=True,required_pngs=images)
        write_new(root/"Evidence/performance-ui-report.json",{"schema":"pianino-performance-native-ui3187-v1",
            "passed":result["passed"],"version":VERSION,"gates":[result],"actual_audio_endpoint":False,
            "actual_game":False,"controlled_hook_delivery":True,"controlled_monotonic_clock":True,"physical_ui":True})
        require(result["passed"],"Native performance GUI acceptance failed")
    elif args.stage=="focused":
        native.focused(root)
        require_new_audio(root)
    else:
        getattr(native,args.stage)(root)
if __name__=="__main__":
    main()
