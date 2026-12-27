#!/usr/bin/env python3
"""Reach a real owned Studio action by Tab, without invoking that action.

Every key pair is sent once. A fresh UIA read must observe changed semantic
focus before the next Tab; only retired-provider snapshot reads are retried.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import time

from accessibility_receipt import require, tree
from accessibility_window import Client
from browser_window import MAIN_CLASS, Win32
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply

MAX_TABS = 32
TARGET = "studio.play"


def focus_of(nodes):
    target = nodes.get(TARGET, {})
    require(target.get("enabled") is True and target.get("offscreen") is False
            and target.get("focusable") is True and target.get("control_type") == 50000
            and 10000 in target.get("patterns", []), "Play is not an enabled visible keyboard action")
    focused = [key for key, node in nodes.items()
               if key != "pianino.studio" and node.get("focused") is True]
    require(len(focused) <= 1, "Studio exposes ambiguous semantic focus")
    return focused[0] if focused else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hwnd", type=int, required=True)
    parser.add_argument("--pid", type=int, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    ui, client = Win32(), None
    evidence = dict(schema="pianino.studio-tab-focus.native.v1", hwnd=args.hwnd,
                    pid=args.pid, target=TARGET, commands=[], tabs=[], observations=[], passed=False)

    def owned():
        pid, klass = W.DWORD(), C.create_unicode_buffer(128)
        require(ui.is_window(args.hwnd) and ui.visible(args.hwnd) and ui.enabled(args.hwnd)
                and ui.pid(args.hwnd, C.byref(pid)) and pid.value == args.pid
                and ui.class_name(args.hwnd, klass, len(klass)) and klass.value == MAIN_CLASS,
                "Tab target is not the owned visible Studio")

    def transport():
        owned()
        return dict(caption=ui.text(args.hwnd), frame=ui.message(args.hwnd, 0x8152, 0),
                    notes=ui.message(args.hwnd, 0x8152, 70))

    def observe(label, previous=None, changed=False):
        for attempt in range(SNAPSHOT_ATTEMPTS):
            owned()
            response = client.call(f"{label}_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                focused = focus_of(tree(response["result"], args.pid))
                if not changed or focused is not None and focused != previous:
                    evidence["observations"].append(dict(label=label, focused=focused,
                        command=len(evidence["commands"])))
                    return focused
            time.sleep(.025)
        raise ValueError("Tab did not publish changed semantic focus: " + label)

    try:
        before = evidence["transport_before"] = transport()
        client = Client(args.output, evidence, startup_timeout=45, command_limit=MAX_TABS * SNAPSHOT_ATTEMPTS + 24)
        client.call("bind", "bind", hwnd=args.hwnd, pid=args.pid)
        previous = observe("initial")
        map_key = ui.user.MapVirtualKeyW
        map_key.argtypes, map_key.restype = (W.UINT, W.UINT), W.UINT
        down = 1 | map_key(9, 0) << 16
        seen = set()
        for ordinal in range(1, MAX_TABS + 1):
            owned()
            require(ui.post(args.hwnd, 0x100, 9, down), "owned Tab keydown was not posted")
            require(ui.post(args.hwnd, 0x101, 9, down | 1 << 30 | 1 << 31),
                    "owned Tab keyup was not posted")
            evidence["tabs"].append(dict(ordinal=ordinal, key=9, route="PostMessageW WM_KEYDOWN/WM_KEYUP"))
            focused = observe(f"tab_{ordinal}", previous, changed=True)
            require(transport() == before, "Tab navigation changed the transport or source")
            if focused == TARGET:
                break
            require(focused not in seen, "Tab focus cycled without reaching Play")
            seen.add(focused)
            previous = focused
        else:
            raise ValueError("Play was not reached within the bounded Tab cycle")
        evidence.update(focused=focused, transport_after=transport())
        client.finish()
        evidence["passed"] = True
    finally:
        if client is not None:
            client.cleanup()
        (args.output / "tab-focus.json").write_text(
            json.dumps(evidence, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(dict(hwnd=args.hwnd, pid=args.pid, target=TARGET,
                         focused=evidence["focused"], tabs=len(evidence["tabs"]))))


if __name__ == "__main__":
    main()
