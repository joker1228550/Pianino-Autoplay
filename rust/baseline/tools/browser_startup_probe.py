#!/usr/bin/env python3
"""Isolated first provider command diagnosis; never a replacement for native browser acceptance."""
import argparse
import ctypes as C
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

from browser_window import Win32, FixtureServer, MAIN_CLASS, BROWSER_CLASS, CATALOG_ACTION, CATALOG_METRIC, BROWSER_METRIC
from browser_receipt import strict_json, require

REPO=Path(__file__).resolve().parents[3]
sys.path.insert(0,str(REPO/"Release3187Package"))
import rust_contract as contract

ZIP_SHA="9f5b7b51e68b56ecfa38e79197f13dc18fc59738aa518ea2ca6fcb3795468bc3"
ZIP_COMMIT="3dca4056faff5d7d35d27a416ecb2f217d16cd78"
FAILED_COMMIT="0810c235dfe8822365be852bd00bf2ee7a83856e"
TRACE_ORDER=("open_begin","window_begin","window_end","show_begin","open_end",
             "host_begin","runtime_begin","sta_begin","sta_end","loader_read_begin",
             "loader_read_end","loader_load_begin","loader_load_end","version_begin",
             "version_end","profile_begin","profile_end","runtime_end",
             "environment_call_begin","environment_call_end","host_end")


def unique(folder,name):
    files=list(folder.rglob(name))
    require(len(files)==1 and files[0].is_file() and not files[0].is_symlink(),"Expected one "+name)
    return files[0]


def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def prior_failure(folder):
    failure=unique(folder,"browser-check.json")
    main=unique(folder,"window-check.json")
    a,b=(strict_json(p.read_bytes()) for p in (failure,main))
    require(a["schema"]=="pianino.browser.native.v2" and a["commit"]==FAILED_COMMIT
            and b["commit"]==FAILED_COMMIT and a["passed"] is False
            and a["failure"]["stage"]=="launch_normal"
            and a["failure"]["error"]=="owned window message timed out: 0x8164"
            and all(a[k]==b[k] for k in ("exe_sha256","bank_sha256","midi_sha256")),
            "Wrong exact historical refusal")
    return dict(commit=FAILED_COMMIT,receipt_sha256=digest(failure),main_sha256=digest(main),
                exe_sha256=a["exe_sha256"],bank_sha256=a["bank_sha256"],midi_sha256=a["midi_sha256"],
                failure=a["failure"])


def trace_read(path):
    rows=[]
    for line in path.read_text(encoding="utf-8",errors="replace").splitlines():
        if not line.startswith("BROWSER_STARTUP "):
            continue
        m=re.fullmatch(r"BROWSER_STARTUP ([a-z_]+) ([0-9]+)",line)
        require(m is not None and m[1] in TRACE_ORDER,"Invalid native trace marker")
        rows.append(dict(stage=m[1],us=int(m[2])))
    indexes=[TRACE_ORDER.index(x["stage"]) for x in rows]
    require(indexes==sorted(set(indexes)) and all(a["us"]<=b["us"] for a,b in zip(rows,rows[1:])),
            "Duplicate or nonmonotonic startup trace")
    require(len(rows)<=len(TRACE_ORDER),"Unbounded startup trace")
    pairs=[]
    for a,b in zip(rows,rows[1:]):
        pairs.append(dict(start=a["stage"],end=b["stage"],elapsed_us=b["us"]-a["us"]))
    return dict(markers=rows,intervals=pairs,complete=[r["stage"] for r in rows]==list(TRACE_ORDER),
                last=rows[-1]["stage"] if rows else None)


def send_once(ui,hwnd,message,wp,timeout=1500):
    result=ui.P()
    C.set_last_error(0)
    start=time.perf_counter_ns()
    success=bool(ui.send(hwnd,message,wp,0,0x2,timeout,C.byref(result)))
    code=C.get_last_error()
    return dict(message=message,wp=wp,timeout_ms=timeout,success=success,
                last_error=code if not success else None,
                result=ui.I(result.value).value if success else None,
                elapsed_ns=time.perf_counter_ns()-start)


def wait(process,fn,seconds,reason):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        require(process.poll() is None,"Owned process exited during "+reason)
        result=fn()
        if result:
            return result
        time.sleep(.04)
    raise ValueError("Timed out during "+reason)


def trial(exe,bank,midi,output,arm,replica):
    ui=Win32()
    trace=output/f"{arm}-{replica}.stderr.txt"
    evidence=dict(arm=arm,replica=replica,physical_input=False,full_native_acceptance=False,
                  initial_command=None,visible_browser=False,material_ready=False,clean_exit=False)
    with tempfile.TemporaryDirectory(prefix="pianino-browser-startup-",ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        with FixtureServer() as server,trace.open("xb") as err:
            env={k:v for k,v in os.environ.items() if not k.startswith(("WEBVIEW2_","PIANINO_"))}
            for name in ("Profile","Music","LocalAppData"):
                (root/name).mkdir()
            env.update(LOCALAPPDATA=str(root/"LocalAppData"),PIANINO_CATALOG_PROFILE=str(root/"Profile"),
                       PIANINO_LIBRARY_DIR=str(root/"Music"),PIANINO_CATALOG_OFFLINE="1",
                       PIANINO_OFFLINE_METADATA="1",PIANINO_BROWSER_FIXTURE_ORIGIN=server.origin,
                       PIANINO_BROWSER_STARTUP_TRACE="1")
            process=subprocess.Popen([exe,"--ci",bank,midi],cwd=exe.parent,env=env,
                                     stdout=subprocess.DEVNULL,stderr=err)
            main=None
            try:
                evidence["pid"]=process.pid
                windows=wait(process,lambda:ui.find(process,MAIN_CLASS),20,"main window")
                require(len(windows)==1,"Ambiguous main owner")
                main=windows[0]
                wait(process,lambda:ui.message(main,0x8152,695)==3
                     and ui.message(main,0x8152,697)==1
                     and ui.message(main,0x8152,690)==0
                     and ui.message(main,0x8152,691)==0,20,"document install")
                ui.message(main,CATALOG_ACTION,0)
                wait(process,lambda:ui.message(main,CATALOG_METRIC,0)==1,8,"catalog")
                # The same strict 1500 ms command as the failed acceptance.
                # Never resend on timeout: the first command may still run.
                evidence["initial_command"]=send_once(ui,main,CATALOG_ACTION,50)
                start=time.monotonic()
                windows=wait(process,lambda:ui.find(process,BROWSER_CLASS),12,"first browser appearance")
                require(len(windows)==1,"Ambiguous provider window")
                hwnd=windows[0]
                evidence["visible_browser"]=True
                evidence["visible_after_command_ms"]=round((time.monotonic()-start)*1000)
                def ready():
                    phase=send_once(ui,hwnd,BROWSER_METRIC,0)
                    if not phase["success"]:
                        return False
                    if phase["result"]==2:
                        raise ValueError("Visible installed runtime failure")
                    return (phase["result"]==1 and ui.message(hwnd,BROWSER_METRIC,1)==0
                            and ui.message(hwnd,BROWSER_METRIC,2)==0
                            and ui.message(hwnd,BROWSER_METRIC,3)==1
                            and ui.message(hwnd,BROWSER_METRIC,4)==0)
                wait(process,ready,20,"actual captured first provider material")
                evidence["material_ready"]=True
            except (ValueError,AssertionError,OSError) as error:
                evidence["error"]=str(error)
            finally:
                evidence["http"]=server.receipt()
                server.release_all()
                if process.poll() is None:
                    if main and ui.is_window(main):
                        ui.post(main,0x10,0,0)
                    try:
                        process.wait(5)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait(5)
                evidence["exit_code"]=process.returncode
                evidence["clean_exit"]=process.returncode==0
    evidence["trace"]=trace_read(trace)
    evidence["stderr_sha256"]=digest(trace)
    return evidence


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for k in ("prior","failure","exe","midi","output"):
        p.add_argument("--"+k,type=Path,required=True)
    a=p.parse_args()
    a.output.mkdir()
    failed=prior_failure(a.failure)
    archive=unique(a.prior,"Pianino_Studio_3.18.7_Rust_Portable.zip")
    value=contract.inspect_portable(contract.bounded_file(archive),ZIP_SHA,ZIP_COMMIT,contract.CURRENT_SCHEMA)
    require(hashlib.sha256(value.files["bank.bin"]).hexdigest()==failed["bank_sha256"]
            and digest(a.midi)==failed["midi_sha256"],"Fixture bytes differ from failed acceptance")
    rows=[]
    with tempfile.TemporaryDirectory(prefix="pianino-browser-binaries-") as tmp:
        root=Path(tmp)
        for arm in ("prior-package","instrumented"):
            folder=root/arm
            folder.mkdir()
            for name,raw in value.files.items():
                if name in ("bank.bin","WebView2Loader.dll") or name.startswith("fonts/"):
                    path=folder/name
                    path.parent.mkdir(exist_ok=True)
                    path.write_bytes(raw)
            exe=folder/"Pianino_Studio.exe"
            exe.write_bytes(value.files["Pianino_Studio.exe"] if arm=="prior-package" else a.exe.read_bytes())
            for replica in (1,2):
                result=trial(exe,folder/"bank.bin",a.midi.resolve(),a.output,arm,replica)
                result["exe_sha256"]=digest(exe)
                rows.append(result)
    report=dict(schema="pianino-browser-startup-probe-v1",historical_failure=failed,
                prior_package=value.binding(),instrumented_commit=os.environ["GITHUB_SHA"],
                instrumented_exe_sha256=digest(a.exe),rows=rows,command_timeout_ms=1500,
                historical_gate_changed=False,full_native_acceptance=False,release_accepted=False)
    (a.output/"startup-probe.json").write_text(json.dumps(report,indent=2,allow_nan=False)+"\n",encoding="utf-8")
    print("BROWSER_STARTUP_PROBE",json.dumps([dict(arm=r["arm"],replica=r["replica"],
          command=r["initial_command"],visible=r["visible_browser"],ready=r["material_ready"],
          last=r["trace"]["last"],clean_exit=r["clean_exit"]) for r in rows]),flush=True)
    require(len(rows)==4 and all(r["initial_command"] is not None for r in rows),"Incomplete command coverage")
    # Original 1500ms command bound, real material, clean exit and complete
    # native ordering (shell return before runtime start) are all mandatory.
    for r in rows:
        if r["arm"]=="instrumented":
            require(r["trace"]["complete"] and r["initial_command"]["success"]
                    and r["initial_command"]["result"]==1 and r["visible_browser"]
                    and r["material_ready"] and r["clean_exit"],
                    "Deferred candidate did not pass the actual startup contract")


if __name__=="__main__":
    main()
