#!/usr/bin/env python3
"""Continue a catalog-owned saved source through the current D02 UIA route.

The app is already running on the caller's isolated fixture window. This
helper neither loads a document nor writes the exported material. It selects
the configured new destination, reviews its current context and acknowledges
the listed limits before Save. The original catalog reader checks the actual
exported bytes independently, including the later standalone restart.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import time

from accessibility_receipt import require, tree
from document_export_receipt import STAMP, current
from midi_output_receipt import snapshot_reply
from score_fragment_receipt import button, owned_surface
from search_rehearsal_receipt import refused_open

SNAPSHOT_ATTEMPTS = 40


def observe_snapshot(call, evidence, pid, hwnd, label, check):
    """Retry a retired read within the original budget; never replay an action."""
    for attempt in range(SNAPSHOT_ATTEMPTS):
        response = call(f"{label}-{attempt}", "snapshot", allow_error=True)
        # The client retains every raw reply before this classification. Only
        # UIA_E_ELEMENTNOTAVAILABLE without a result allows a new enumeration.
        if snapshot_reply(response):
            nodes = tree(response["result"], pid)
            owned_surface(nodes, dict(pid=pid, hwnd=hwnd))
            try:
                check(nodes)
            except ValueError:
                pass
            else:
                evidence["observations"].append(dict(step=label, command=len(evidence["commands"])))
                return nodes
        time.sleep(.025)
    raise ValueError("catalog source export did not settle: " + label)


def context(nodes):
    actions = [STAMP.fullmatch(name) for name in nodes
               if name.startswith("export.") and ":visit:" in name]
    require(actions and all(actions) and len({(m[2], m[3]) for m in actions}) == 1,
            "catalog source export has mixed or missing ownership")
    required = {"export.format.source-sequence", "export.version.original",
                "export.version.working", "export.version.adapted", "export.destination",
                "export.preview", "export.acknowledge", "export.save", "export.cancel"}
    names = {m[1] for m in actions}
    require(required <= names and all(name in required or
            re.fullmatch(r"export.details.page.[0-9]+", name) for name in names),
            "catalog source export changed format or allowed replacement")
    require(not any(name.startswith("source.") or name == "studio.play" for name in nodes),
            "catalog source export exposed a covered source action")
    require(nodes[current(nodes, "export.version.original")]["name"].endswith(" · выбран"),
            "catalog source export did not preserve Original")
    current(nodes, "export.version.working", False)
    current(nodes, "export.version.adapted", False)


def run(pid, hwnd, destination, expected, output):
    # Defer the native controller import so context validation can run anywhere.
    from accessibility_window import Client

    require(type(pid) is int and pid > 0 and type(hwnd) is int and hwnd > 0,
            "catalog source export requires the exact owned process and HWND")
    require(destination.is_absolute() and not destination.exists() and not destination.is_symlink(),
            "catalog source export refuses an existing destination")
    require(re.fullmatch(r"[0-9a-f]{64}", expected), "catalog source digest is invalid")
    output.mkdir(exist_ok=False)
    evidence = dict(schema="pianino.catalog-source-export.native.v1", pid=pid, hwnd=hwnd,
                    destination=str(destination), expected_sha256=expected, completed=False,
                    commands=[], observations=[])
    started, client = time.monotonic(), None
    deadline = started + 120
    try:
        client = Client(output, evidence, startup_timeout=45)

        def call(label, op, **args):
            require(time.monotonic() + 12 < deadline, "catalog source export deadline")
            return client.call(label, op, **args)

        def observe(label, check):
            return observe_snapshot(call, evidence, pid, hwnd, label, check)

        def action(label, prefix, enabled=True):
            nodes = observe(label + "-ready", context)
            reply = call(label, "invoke", id=current(nodes, prefix, enabled), allow_error=not enabled)
            if not enabled:
                refused_open(reply)

        call("bind", "bind", pid=pid, hwnd=hwnd)
        observe("context", context)
        action("destination", "export.destination")

        def destination_selected(nodes):
            context(nodes)
            label = nodes[current(nodes, "export.destination")]["name"]
            require(label.startswith("Файл: ") and
                    PureWindowsPath(label[6:]) == PureWindowsPath(str(destination)),
                    "catalog source export selected another destination")

        observe("selected-destination", destination_selected)
        action("preview", "export.preview")

        def reviewed(nodes):
            context(nodes)
            current(nodes, "export.acknowledge")
            current(nodes, "export.save", False)
            require(not destination.exists(), "catalog Preview wrote its destination")

        observe("reviewed", reviewed)
        action("unacknowledged-save", "export.save", False)
        observe("unacknowledged-refused", reviewed)
        action("acknowledge", "export.acknowledge")
        observe("ready-to-save", lambda nodes: current(nodes, "export.save"))
        action("save", "export.save")

        def published(nodes):
            context(nodes)
            current(nodes, "export.save", False)
            require(destination.is_file() and not destination.is_symlink(),
                    "catalog Save did not publish a regular output")
            require(sha256(destination.read_bytes()).hexdigest() == expected,
                    "catalog Save changed retained source bytes")

        observe("published", published)
        action("return", "export.cancel")
        observe("source-returned", lambda nodes: button(nodes, "source.action.midi-events"))
        client.finish()
        evidence["completed"] = True
    except BaseException as error:
        evidence["failure"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        if client is not None:
            client.cleanup()
        evidence["elapsed_ms"] = int((time.monotonic() - started) * 1000)
        (output / "result.json").write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n",
                                           encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("hwnd", type=int)
    parser.add_argument("destination", type=Path)
    parser.add_argument("sha256")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    run(args.pid, args.hwnd, args.destination, args.sha256, args.output)


if __name__ == "__main__":
    main()
