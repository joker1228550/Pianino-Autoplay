#!/usr/bin/env python3
"""Isolate UIA client creation/quit from stable-tree bind/read on exact c835.

Every arm starts with the same actual settings navigation and seed-client
exit. No modal cycles, user input, real game, or changes to provider logic.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import time

from accessibility_window import Client
from browser_window import Win32
from diagnostic_export_window import CLASS
from diagnostic_handle_types import OwnedHandleTypes, calibrate_known_types
from portable_mixed_soak import Resources
from recognition_window import HostedWindow
from diagnostic_client_lifecycle_receipt import (
    ARMS, COMMIT, EXE, COUNT, SCHEMA, identities, require, sha, read_arm)


def run(exe, bank, output, arm, round_number):
    output.mkdir()
    require(sha(exe.read_bytes()) == EXE, "Wrong exact executable")
    e = dict(schema=SCHEMA, commit=COMMIT, exe_sha256=EXE, arm=arm, round=round_number,
             diagnostic_only=True, full_T34_accepted=False, root_cause_proven=False,
             measurement_complete=False, sessions={}, samples=[])
    host = client = handle = None
    ui = Win32()
    started = time.monotonic()
    try:
        host = HostedWindow(exe, bank, output / "profile", open_queue=False)
        pid, hwnd = host.process.pid, int(host.main)
        e.update(pid=pid, hwnd=hwnd)
        handle = ui.open_process(0x00101410, False, pid)
        require(handle and ui.process_id(handle) == pid, "Missing exact process handle")
        image, length = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(ui.process_image(handle, 0, image, C.byref(length))
                and Path(image.value).resolve(strict=True) == exe, "Wrong native process image")
        resources, types = Resources(handle), OwnedHandleTypes(handle)
        e["type_calibration"] = calibrate_known_types()
        require(e["type_calibration"]["status"] == "observed", "No actual type calibration")

        def sample(cycle, phase):
            require(host.process.poll() is None and ui.is_window(hwnd)
                    and ui.process_id(handle) == pid, "Original Studio owner lost")
            row = dict(cycle=cycle, phase=phase, pid=pid, hwnd=hwnd,
                       elapsed_ms=round((time.monotonic()-started)*1000),
                       owner_enabled=bool(ui.enabled(hwnd)), settings=host.metric(120),
                       modal_count=len(ui.find(host.process, CLASS)),
                       **resources.sample(), handle_types=types.sample(),
                       providers={key:host.metric(984+i) for i,key in enumerate(
                           ("created","dropped","disconnected","disconnect_failed","registry","retired","last_error"))})
            require(row["owner_enabled"] and row["settings"] == 1 and row["modal_count"] == 0,
                    "Unexpected stable-tree mutation")
            e["samples"].append(row)
            with (output/"lifecycle-progress.jsonl").open("a", encoding="utf-8") as stream:
                stream.write(json.dumps(row, allow_nan=False)+"\n")

        def start(name):
            folder = output/name
            folder.mkdir()
            e["sessions"][name] = dict(commands=[])
            return Client(folder, e["sessions"][name], startup_timeout=45)

        client = start("seed")
        client.call("home-bind", "bind", pid=pid, hwnd=hwnd)
        client.call("settings", "invoke", id="home.controls")
        host.wait(lambda: host.metric(120) == 1, "Actual ordinary settings")
        initial = identities(client.call("stable-tree", "snapshot")["result"], pid)
        require("controls.find" in initial, "Actual settings tree unavailable")
        client.finish()
        client = None
        time.sleep(.3)
        sample(0, "seed-exit")

        for i in range(1, COUNT+1):
            sample(i, "before")
            if arm == "reuse-bound" and i == 1:
                client = start("reuse")
            elif arm in ("unbound","recreate-bound"):
                client = start(f"client-{i}")
            sample(i, "ready")
            if arm in ("reuse-bound","recreate-bound"):
                client.call(f"bind-{i}", "bind", pid=pid, hwnd=hwnd)
                require(identities(client.call(f"read-{i}", "snapshot")["result"], pid) == initial,
                        "Stable UIA identity changed")
            sample(i, "after-bind")
            if arm in ("unbound","recreate-bound"):
                client.finish()
                client = None
            sample(i, "after-exit")
            time.sleep(.3)
            sample(i, "settled")
        if client:
            client.finish()
            client = None
        time.sleep(.3)
        sample(COUNT, "final")
        host.close()
        e["process_exit"] = host.process.returncode
        e["measurement_complete"] = True
    except BaseException as error:
        e["error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        if client:
            client.cleanup()
        if host:
            host.abort()
        if handle:
            ui.close_handle(handle)
        (output/"lifecycle.json").write_text(json.dumps(e, ensure_ascii=False, indent=2,
            allow_nan=False)+"\n",encoding="utf-8")
    print(json.dumps(read_arm(output, arm, round_number), sort_keys=True), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("exe","bank","output"):
        p.add_argument(key, type=Path)
    p.add_argument("--arm", choices=ARMS, required=True)
    p.add_argument("--round", type=int, choices=(1,2), required=True)
    a = p.parse_args()
    run(a.exe.resolve(strict=True), a.bank.resolve(strict=True), a.output.resolve(), a.arm, a.round)
