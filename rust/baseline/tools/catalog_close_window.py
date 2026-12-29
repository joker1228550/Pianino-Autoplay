#!/usr/bin/env python3
"""Observe one catalog close refusal on an existing, exactly owned CI window."""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
from pathlib import Path
import struct
import subprocess

from accessibility_window import Client
from browser_window import CATALOG_METRIC, PRACTICE_METRIC, Win32
from catalog_close_receipt import (CASES, MAIN_CLASS, ROOT, SCHEMA, SOURCES,
                                   require, source_rows, verify, warning)


def run(exe, pid, hwnd, queue, output, commit, case, source_sha256, notes):
    exe, queue = Path(exe).resolve(strict=True), Path(queue).resolve(strict=True)
    output = Path(output).absolute()
    output.mkdir(exist_ok=False)
    report = dict(schema=SCHEMA, case=case, commit=commit, exe_sha256=sha256(exe.read_bytes()).hexdigest(),
                  pid=pid, hwnd=hwnd, passed=False, physical_input=False, physical_audio=False,
                  full_acceptance=False, commands=[], observations=[], source_files=source_rows())
    ui, handle, client = None, None, None
    queue_sha256 = sha256(queue.read_bytes()).hexdigest()
    try:
        for name in SOURCES:
            require(subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
                    == (ROOT / name).read_bytes(), "Uncommitted catalog close source: " + name)
        ui = Win32()
        handle = ui.open_process(0x100000 | 0x1000, False, pid)
        require(handle and ui.process_id(handle) == pid, "Catalog close process is unavailable")
        image, size = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(ui.process_image(handle, 0, image, C.byref(size))
                and Path(image.value).resolve(strict=True) == exe,
                "Catalog close process executable differs")

        def observe(phase):
            owner, klass = W.DWORD(), C.create_unicode_buffer(128)
            wait = ui.wait_process(handle, 0)
            valid = bool(ui.is_window(hwnd))
            require(wait == 258 and valid, f"Catalog close owner exited: wait={wait}, HWND={valid}")
            require(ui.pid(hwnd, C.byref(owner)) and owner.value == pid
                    and ui.class_name(hwnd, klass, len(klass)) and klass.value == MAIN_CLASS,
                    "Catalog close HWND belongs to another process or class")
            words = [ui.message(hwnd, CATALOG_METRIC, key) for key in range(48, 56)]
            require(all(0 <= word <= 0xffffffff for word in words), "Catalog document identity unavailable")
            title = ui.text(hwnd)
            prefix = "Pianino Studio | M1 | "
            row = dict(phase=phase, pid=owner.value, hwnd=hwnd, **{"class": klass.value},
                       visible=bool(ui.visible(hwnd)), enabled=bool(ui.enabled(hwnd)), wait_result=wait,
                       state=title[len(prefix):].strip() if title.startswith(prefix) else "Unknown",
                       notes=ui.message(hwnd, PRACTICE_METRIC, 70), frame=ui.message(hwnd, PRACTICE_METRIC, 0),
                       audition=ui.message(hwnd, PRACTICE_METRIC, 43), dirty=ui.message(hwnd, PRACTICE_METRIC, 42),
                       catalog_open=ui.message(hwnd, CATALOG_METRIC, 0),
                       queue_sha256=sha256(queue.read_bytes()).hexdigest(),
                       source_sha256=struct.pack("<8I", *words).hex())
            report["observations"].append(row)
            expected = dict(visible=True, enabled=True, state="Ready", notes=notes, frame=0,
                            audition=0, dirty=0, catalog_open=int(case == "stale-write"),
                            queue_sha256=queue_sha256, source_sha256=source_sha256)
            require(all(type(row[key]) is type(value) and row[key] == value for key, value in expected.items()),
                    "Catalog close changed its ready document or queue: " + phase)

        observe("before")
        client = Client(output, report, startup_timeout=45)
        client.call("bind", "bind", pid=pid, hwnd=hwnd)
        # One sent Close only. Every later operation is read-only; the parent
        # may explicitly close again only after this entire receipt succeeds.
        report["dispatch"] = dict(api="SendMessageTimeoutW", message=0x10, wp=0, lp=0,
                                  timeout_ms=1500, requests=1, result=None)
        report["dispatch"]["result"] = ui.message(hwnd, 0x10, timeout_ms=1500)
        observe("after-close")
        reply = client.call("warning", "snapshot")
        report["warning"] = warning(reply["result"], pid, hwnd)
        client.finish()
        client = None
        observe("after-uia")
        report["passed"] = True
    except BaseException as error:
        report["error"] = f"{type(error).__name__}: {error}"
        if ui is not None and handle:
            report["failure_owner"] = dict(wait_result=ui.wait_process(handle, 0),
                                           window_exists=bool(ui.is_window(hwnd)))
        raise
    finally:
        if client is not None:
            client.cleanup()
        if ui is not None and handle:
            ui.close_handle(handle)
        (output / "check.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    try:
        result = verify(output, commit, report["exe_sha256"], case, queue_sha256, source_sha256, notes)
    except Exception as error:
        report["passed"] = False
        report["error"] = f"Retained readback failed: {error}"
        (output / "check.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        raise
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--pid", type=int, required=True)
    parser.add_argument("--hwnd", type=int, required=True)
    parser.add_argument("--queue", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--case", choices=CASES, required=True)
    parser.add_argument("--source-sha256", required=True)
    parser.add_argument("--notes", type=int, required=True)
    run(**vars(parser.parse_args()))
