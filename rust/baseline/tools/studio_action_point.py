#!/usr/bin/env python3
"""Read the current owned Studio button bounds; the caller sends the mouse input.

No Invoke, focus, keyboard or pointer operation is performed by this helper.
The retained MTA transcript binds the button identity and physical client point.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
from pathlib import Path
import re
import time

from accessibility_receipt import parse_json, require, tree
from accessibility_window import Client
from browser_window import MAIN_CLASS, Win32
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply

TARGETS = tuple("studio." + action for action in
                ("performance", "game", "assist", "music", "new", "source", "versions"))
TARGETS += ("home.music", "home.recognition")
TARGETS += ("studio.controls", "studio.play", "studio.pause", "studio.stop")
SCHEMA = "pianino.studio-pointer.preparation.v1"


def point(nodes, target, client_bounds):
    require(target in TARGETS, "unsupported Studio pointer target")
    root, item = nodes["pianino.studio"], nodes.get(target, {})
    require(root.get("enabled") is True and root.get("offscreen") is False
            and root["bounds"] == client_bounds, "UIA root differs from its owned physical client")
    require(item.get("enabled") is True and item.get("offscreen") is False
            and item.get("focusable") is True and item.get("control_type") == 50000
            and item.get("parent") == "pianino.studio" and 10000 in item.get("patterns", []),
            "Studio action is not a current visible enabled button")
    left, top, width, height = client_bounds
    x, y, w, h = item["bounds"]
    require(width > 0 and height > 0 and w > 0 and h > 0
            and left <= x < x + w <= left + width and top <= y < y + h <= top + height,
            "Studio action escaped its owned client")
    result = [round(x + w / 2 - left), round(y + h / 2 - top)]
    require(all(0 <= value < 32768 for value in result)
            and x <= left + result[0] < x + w and y <= top + result[1] < y + h,
            "Studio pointer coordinate escaped its button")
    return result


def verify_preparation(evidence, output):
    require(evidence.get("schema") == SCHEMA and evidence.get("input_sent") is False,
            "Studio bounds preparation sent input or changed scope")
    pid, hwnd, target = (evidence.get(key) for key in ("pid", "hwnd", "target"))
    require(type(pid) is int and pid > 0 and type(hwnd) is int and hwnd > 0
            and target in TARGETS and type(evidence.get("client_exit")) is int
            and evidence["client_exit"] == 0,
            "Studio pointer preparation ownership or client exit differs")
    transcript = evidence["transcript"]
    require(transcript["file"] == "accessibility-client-transcript.jsonl",
            "Studio pointer transcript path differs")
    data = (output / transcript["file"]).read_bytes()
    require(len(data) == transcript["bytes"] and sha256(data).hexdigest() == transcript["sha256"],
            "Studio pointer transcript bytes differ")
    lines = data.splitlines(keepends=True)
    commands = evidence["commands"]
    require(len(lines) == len(commands) + 1 and 3 <= len(commands) <= SNAPSHOT_ATTEMPTS + 2
            and parse_json(lines[0]) == Client.ready_message,
            "Studio pointer transcript or bounded snapshot count differs")
    snapshots = []
    for ordinal, (command, raw) in enumerate(zip(commands, lines[1:]), 1):
        require(command["ordinal"] == ordinal and command["response_bytes"] == len(raw)
                and command["response_sha256"] == sha256(raw).hexdigest(),
                "Studio pointer response digest differs")
        request, response = command["request"], parse_json(raw)
        if ordinal == 1:
            require(request == dict(op="bind", hwnd=hwnd, pid=pid) and response.get("ok") is True,
                    "Studio pointer bind differs from its owned window")
        elif ordinal == len(commands):
            require(request == dict(op="quit") and response.get("ok") is True,
                    "Studio pointer client did not finish cleanly")
        else:
            require(request == dict(op="snapshot"), "Studio pointer preparation performed input")
            if snapshot_reply(response):
                snapshots.append(response["result"])
    require(snapshots and parse_json(lines[-2]).get("ok") is True
            and evidence["snapshot"] == snapshots[-1],
            "Studio pointer snapshot is not the last retained native read")
    expected = point(tree(snapshots[-1], pid), target, evidence["client_bounds"])
    require(evidence["point"] == expected, "Studio pointer point differs from the retained button")
    return expected


def prepare(hwnd, pid, target, output):
    require(target in TARGETS and type(hwnd) is int and hwnd > 0
            and type(pid) is int and pid > 0, "invalid owned Studio pointer request")
    output = Path(output)
    output.mkdir(parents=True, exist_ok=False)
    ui, client = Win32(), None
    to_screen = ui.user.ClientToScreen
    to_screen.argtypes, to_screen.restype = (W.HWND, C.POINTER(W.POINT)), W.BOOL
    evidence = dict(schema=SCHEMA, hwnd=hwnd, pid=pid, target=target,
                    input_sent=False, commands=[], passed=False)

    def owned_bounds():
        actual_pid, klass = W.DWORD(), C.create_unicode_buffer(128)
        rect, origin = W.RECT(), W.POINT()
        require(ui.is_window(hwnd) and ui.visible(hwnd) and ui.enabled(hwnd)
                and ui.pid(hwnd, C.byref(actual_pid)) and actual_pid.value == pid
                and ui.class_name(hwnd, klass, len(klass)) and klass.value == MAIN_CLASS
                and ui.get_client(hwnd, C.byref(rect)) and to_screen(hwnd, C.byref(origin)),
                "Studio bounds request no longer names its owned visible window")
        return [origin.x, origin.y, rect.right - rect.left, rect.bottom - rect.top]

    try:
        owned_bounds()
        client = Client(output, evidence, startup_timeout=45)
        client.call("bind", "bind", hwnd=hwnd, pid=pid)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            bounds = owned_bounds()
            response = client.call(f"studio_snapshot_{attempt}", "snapshot", allow_error=True)
            if snapshot_reply(response):
                nodes = tree(response["result"], pid)
                if target in nodes:
                    evidence.update(point=point(nodes, target, bounds),
                                    client_bounds=bounds, snapshot=response["result"])
                    break
            time.sleep(.025)
        else:
            raise ValueError("Studio action was not published in a bounded read")
        client.finish()
        require(owned_bounds() == bounds, "Studio client moved during pointer preparation")
        verify_preparation(evidence, output)
        evidence["passed"] = True
    finally:
        if client is not None:
            client.cleanup()
        (output / "studio-action.json").write_text(
            json.dumps(evidence, ensure_ascii=False, indent=2), encoding="utf-8")
    return {key: evidence[key] for key in ("hwnd", "pid", "target", "point")}


def reference_path(schema, ordinal, target):
    """Give each dispatched action its own retained read within its proof."""
    require(isinstance(schema, str) and re.fullmatch(r"[a-z0-9.-]+", schema)
            and type(ordinal) is int and 0 < ordinal < 1000 and target in TARGETS,
            "invalid Studio pointer reference identity")
    return f"{schema}-studio-pointer/{ordinal:03d}-{target}/studio-action.json"


def prepare_reference(hwnd, pid, target, root, schema, ordinal):
    name = reference_path(schema, ordinal, target)
    path = Path(root) / name
    result = prepare(hwnd, pid, target, path.parent)
    data = path.read_bytes()
    return result["point"], dict(file=name, bytes=len(data), sha256=sha256(data).hexdigest())


def bound_point(row, root, schema, target):
    """Bind a queued click to its exact no-input read, including PID and HWND."""
    require(root is not None, "Studio pointer read requires its retained directory")
    name = reference_path(schema, row["ordinal"], target)
    reference = row.get("preparation", {})
    require(isinstance(reference, dict) and reference.get("file") == name,
            "Studio pointer reference path or action differs")
    root = Path(root)
    path = root / name
    require(all(not parent.is_symlink() for parent in (path, path.parent, path.parent.parent))
            and path.is_file() and path.stat().st_size <= 1024 * 1024,
            "Studio pointer read is missing, redirected or excessive")
    data = path.read_bytes()
    require(type(reference.get("bytes")) is int and reference["bytes"] == len(data)
            and reference.get("sha256") == sha256(data).hexdigest(),
            "Studio pointer retained read bytes differ")
    evidence = parse_json(data)
    transcript = path.parent / "accessibility-client-transcript.jsonl"
    require(transcript.is_file() and not transcript.is_symlink()
            and transcript.stat().st_size <= 1024 * 1024,
            "Studio pointer transcript is missing, redirected or excessive")
    require(evidence.get("passed") is True and evidence.get("target") == target
            and evidence.get("pid") == row.get("pid") and evidence.get("hwnd") == row.get("hwnd")
            and evidence.get("client_bounds", [])[2:] == row.get("client"),
            "Studio pointer read differs from its dispatched owner or geometry")
    return verify_preparation(evidence, path.parent)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hwnd", type=int, required=True)
    parser.add_argument("--pid", type=int, required=True)
    parser.add_argument("--target", choices=TARGETS, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(prepare(args.hwnd, args.pid, args.target, args.output), ensure_ascii=False))


if __name__ == "__main__":
    main()
