#!/usr/bin/env python3
"""Read back the exact two successful native packages, not a new acceptance."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

PINS={
    "parent": dict(commit="ab2796c014a9de41999356e2a7f533a2b0ae58e3",
                   sha="f81c2ad65b3d3ed5c32dd659fd1a3b46d265c1a66ff0cf8ed26a7b630a40a985",
                   bytes=29651716,inventory="842ff3754d2d1b53381c74d4474c3a220eab2c5331c20f17f31bec4079e0a8a8",
                   exe="444af857d9da5c5927de4f072358ff767fbca38e11be1104690327b4be0cd49f",
                   run=50881149175,artifact=17475096475),
    "deferred": dict(commit="a83ee8118aa84c301906cd560d21c716135eb90f",
                     sha="fb95c340844d9676e9b79447ccd895a19eee053c785341b7e984d7a6451bac9f",
                     bytes=29655637,inventory="40d390336eea2d4b8631835e7b1313b718d4f58437af5586c6d6c47da42a65db",
                     exe="6ec0bd8213af9dc737bf0d74c1f829e59d0a0ac14abe32615a9b58075db447ba",
                     run=50883248946,artifact=17474198576),
}
BANK="32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6"


def require(value,message):
    if not value:
        raise ValueError(message)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def unique(root,name):
    found=list(root.rglob(name))
    require(len(found)==1 and found[0].is_file() and not found[0].is_symlink(),
            "Expected one retained "+name)
    return found[0]


def binding(main,browser,value,pin,midi_sha):
    require(main["schema"]=="pianino.m1.window.v1" and main["passed"] is True
            and main["closed_cleanly"] is True and main["commit"]==pin["commit"]
            and browser["schema"]=="pianino.browser.native.v2" and browser["passed"] is True
            and browser["commit"]==main["commit"],"Wrong original native receipt")
    require(value.source_commit==pin["commit"] and value.sha256==pin["sha"]
            and len(value.raw)==pin["bytes"] and value.inventory_sha256==pin["inventory"]
            and len(value.files)==15,"Exact archive pin differs")
    require(main["exe_sha256"]==browser["exe_sha256"]==pin["exe"]==sha(value.files["Pianino_Studio.exe"])
            and main["bank_sha256"]==browser["bank_sha256"]==BANK==sha(value.files["bank.bin"])
            and main["midi_sha256"]==browser["midi_sha256"]==midi_sha
            and browser["loader_sha256"]==sha(value.files["WebView2Loader.dll"]),
            "Native browser, main window and packaged payload are not the same build")
    for key in ("physical_input","physical_sound"):
        require(main[key] is browser[key] is False,"Unexpected physical acceptance")


def stock_check(stock,pin):
    require(stock["schema"]=="pianino.stock-import.v1" and stock["commit"]==pin["commit"]
            and stock["portable_sha256"]==pin["sha"] and stock["formats"]=={"3.2":98,"3.0":22,"2.2c":8}
            and all(stock[k]==128 for k in ("checked_zip","checked_folder","checked_rust_folder"))
            and stock["overwrite_refused"] is True and stock["tamper_refused"] is True
            and all(stock[k] is False for k in ("music_redistributed","physical_playback_verified","release_accepted")),
            "Original stock receipt differs")


def audit(root,source,arm):
    pin=PINS[arm]
    require(subprocess.check_output(["git","-C",str(source),"rev-parse","HEAD"],text=True).strip()
            ==pin["commit"],"Reader source must match the original full native run")
    sys.path.insert(0,str(source/"rust/baseline/tools"))
    import portable_zip_receipt as portable
    import browser_receipt as web
    archive=unique(root,"Pianino_Studio_3.18.7_Rust_Portable.zip")
    value=portable.portable_input(archive,pin["commit"])
    main_path=unique(root,"window-check.json")
    browser_path=unique(root,"browser-check.json")
    require(main_path.parent==browser_path.parent,"Wrong retained browser owner")
    main=web.strict_json(main_path.read_bytes())
    browser=web.strict_json(browser_path.read_bytes())
    binding(main,browser,value,pin,sha((source/"rust/fixtures/neon-etude.mid").read_bytes()))
    b=web.verify_native_receipt(main,main_path.parent)
    paths=[p for p in root.rglob("check.json") if p.parent.name=="portable-zip"]
    require(len(paths)==1,"Expected one extracted Portable receipt")
    z=portable.verify(paths[0],archive,pin["commit"])
    stock_path=unique(root,"portable-stock.json")
    stock=web.strict_json(stock_path.read_bytes())
    stock_check(stock,pin)
    return dict(schema="pianino-native-package-pair-readback-v1",arm=arm,pin=pin,
                archive=value.binding(),browser=b,extracted=z,stock=stock,
                retained_hashes=dict(main=sha(main_path.read_bytes()),browser=sha(browser_path.read_bytes()),
                                     stock=sha(stock_path.read_bytes())),
                exact_original_checkout=True,new_native_execution=False,
                stock_receipt_only=True,manual_visual_review=False,release_accepted=False)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("arm",choices=PINS)
    for k in ("evidence","source","report"):
        p.add_argument(k,type=Path)
    a=p.parse_args()
    result=audit(a.evidence,a.source.resolve(),a.arm)
    with a.report.open("x",encoding="utf-8") as f:
        json.dump(result,f,indent=2,allow_nan=False)
        f.write("\n")
    print("NATIVE_PACKAGE_PAIR_READBACK",json.dumps(dict(
        arm=a.arm,source=result["archive"]["source_commit"],zip=result["archive"]["portable_sha256"],
        native_browser_snapshots=result["browser"]["native_snapshots"],
        browser_clean_exits=result["browser"]["clean_exits"],stock_receipt_count=result["stock"]["checked_zip"],
        release_accepted=False),allow_nan=False),flush=True)
