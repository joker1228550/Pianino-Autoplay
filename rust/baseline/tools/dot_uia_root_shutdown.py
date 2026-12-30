"""Focused real UIA subscription + stale provider + clean owner shutdown proof.
No resource-screen or retained C36 binary acceptance claim; test changed PE.
"""
import hashlib
import json
from pathlib import Path
import sys
import time
from accessibility_receipt import require
from accessibility_window import Client
from diagnostic_search import find_diagnostics
from recognition_window import HostedWindow
from browser_window import Win32

def main():
    exe,bank,folder=[Path(x).resolve(strict=True) for x in sys.argv[1:4]]
    host=HostedWindow(exe,bank,folder/"owned-profile",open_queue=False)
    ui=Win32()
    trace={"commands":[]}
    client=None
    try:
        client=Client(folder,trace,startup_timeout=45)
        def call(label,op,**fields):
            require(host.process.poll() is None,"owned Studio exited before close")
            return client.call(label,op,**fields)
        call("bind","bind",hwnd=int(host.main),pid=host.process.pid)
        call("retain_root","keep",id="pianino.studio",key="old-root")
        call("watch","watch")
        call("controls","invoke",id="home.controls")
        host.wait(lambda:host.metric(120)==1,"settings opened")
        call("old_find_button","keep",id="controls.find",key="old-button")
        find_diagnostics(call,host.wait,host.metric)
        call("retain_current_edit","keep",id="controls.find",key="old-edit")
        call("retain_current_result","keep",id="controls.open-diagnostics",key="old-result")
        def refused(key):
            resp=client.call("stale_"+key,"retained",allow_error=True,key=key)
            require(resp.get("ok") is False and "ElementNotAvailableException" in str(resp),"stale provider was available: "+key)
        refused("old-button")
        event_count=0
        property_count=0
        structure_count=0
        end=time.monotonic()+8
        while time.monotonic()<end:
            e=call("events","events")["result"]
            require(e.get("overflow") is False,"UIA event overflow")
            rows=e.get("records",[])
            event_count=len(rows)
            property_count=sum(r.get("kind")=="property" for r in rows)
            structure_count=sum(r.get("kind")=="structure" for r in rows)
            if event_count and (property_count or structure_count):break
            time.sleep(.05)
        require(event_count>0 and (property_count or structure_count),"actual UIA subscription events absent")
        # Keep subscriber and retained interfaces alive while the exact real
        # top-level window receives WM_CLOSE -> WM_DESTROY and process exits.
        owner=host.main
        host.close()
        require(host.process.returncode==0 and not ui.is_window(owner),"clean owner destruction")
        for key in ("old-root","old-edit","old-result"):
            refused(key)
        client.finish();client=None
        print(json.dumps(dict(scope="changed-development-pe",exe_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
            native_subscription=True,event_count=event_count,property_events=property_count,
            structure_events=structure_count,old_button_stale=True,root_edit_result_stale_after_exit=3,
            owner_destroyed=True,clean_exit=0,client_exit=0,production_acceptance=False)),flush=True)
    finally:
        if client:client.cleanup()
        host.abort()
if __name__=="__main__":
    main()
