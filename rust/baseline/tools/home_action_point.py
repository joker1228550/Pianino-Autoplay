#!/usr/bin/env python3
"""Read an owned Home action's current UIA bounds for the native pointer proof.

This helper performs no input. The caller sends exactly one ordinary pointer
click and independently checks its resulting destination and saved data.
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

ACTIONS = ("open", "new", "music", "versions", "controls", "recognition", "import")


def point(nodes, action):
    root, item = nodes["pianino.studio"], nodes.get("home." + action, {})
    require(item.get("enabled") is True and item.get("offscreen") is False
            and item.get("control_type") == 50000 and 10000 in item.get("patterns", []),
            "Home action is not a current visible button")
    left, top, width, height = root["bounds"]
    x, y, w, h = item["bounds"]
    require(width > 0 and height > 0 and w > 0 and h > 0
            and left <= x < x + w <= left + width and top <= y < y + h <= top + height,
            "Home action escaped its owned client")
    result = [round(x + w / 2 - left), round(y + h / 2 - top)]
    require(all(0 <= value < 32768 for value in result), "Home pointer coordinate bound")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hwnd", type=int, required=True)
    parser.add_argument("--pid", type=int, required=True)
    parser.add_argument("--action", choices=ACTIONS, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    ui, pid, klass = Win32(), W.DWORD(), C.create_unicode_buffer(128)
    require(ui.is_window(args.hwnd) and ui.visible(args.hwnd) and ui.enabled(args.hwnd)
            and ui.pid(args.hwnd, C.byref(pid)) and pid.value == args.pid
            and ui.class_name(args.hwnd, klass, len(klass)) and klass.value == MAIN_CLASS,
            "Home bounds request does not name the owned visible Studio")
    evidence = dict(schema="pianino.home-pointer.preparation.v1", hwnd=args.hwnd,
                    pid=args.pid, action=args.action, input_sent=False, commands=[])
    client = Client(args.output, evidence, startup_timeout=45)
    try:
        client.call("bind", "bind", hwnd=args.hwnd, pid=args.pid)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            response = client.call(f"home_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                nodes = tree(response["result"], args.pid)
                if "home." + args.action in nodes:
                    break
            time.sleep(.025)
        else:
            raise ValueError("Home action was not published in a bounded read")
        evidence.update(point=point(nodes, args.action), snapshot=response["result"])
        client.finish()
    finally:
        client.cleanup()
        (args.output / "home-action.json").write_text(
            json.dumps(evidence, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({key: evidence[key] for key in ("hwnd", "pid", "action", "point")},
                     ensure_ascii=False))


if __name__ == "__main__":
    main()
