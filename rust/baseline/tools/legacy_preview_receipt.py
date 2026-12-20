#!/usr/bin/env python3
"""Independent readback of legacy preview review, rebind and explicit save."""
import argparse
import copy
from hashlib import sha256
import json
from pathlib import Path
import re
import struct

from accessibility_receipt import parse_json, require, tree, node_bounds
from audio_profiles_receipt import ROOT, retained, sources as audio_sources
from browser_receipt import png_pixels
from draft_transfer_inputs import inventory
from legacy_preview_fixture import PIN, SOURCE, HARNESS, FILES as CLR_FILES
from midi_output_receipt import snapshot_attempts

SCHEMA = "pianino.legacy-preview.native.v1"
SUBDIR = "legacy-preview"
METRICS = (0, 43, 717, 718, 720, 721, 722, 724, 725)
FRAMES = ("legacy_preview", "stale_refused", "writer_refused", "saved", "restart", "missing_source")


def sources():
    return audio_sources() + ("rust/reference/sources.sha256",) + tuple(
        "rust/baseline/tools/" + name for name in
        ("legacy_preview_fixture.py", "legacy_preview_window.py", "legacy_preview_receipt.py"))


def encoded(endpoint, volume):
    value = endpoint.encode()
    return b"PNDESK2\0" + bytes((17, 28, 125, 200, 1, volume)) + struct.pack("<H", len(value)) + b"\1" + value


INITIAL = encoded("fixture-a", 65)
FINAL = encoded("fixture-b", 37)
# step, process, active volume, active endpoint, picker index, error, draft volume,
# visible legacy source, source file state, persistent bytes.
STATES = (
    ("initial", "initial", 65, "fixture-a", -1, 0, None, False, "original", INITIAL),
    ("legacy_preview", "initial", 65, "fixture-a", 1, 0, 65, True, "original", INITIAL),
    ("cancelled", "initial", 65, "fixture-a", -1, 0, None, False, "original", INITIAL),
    ("stale_draft", "initial", 65, "fixture-a", -1, 0, 37, False, "original", INITIAL),
    ("stale_refused", "initial", 65, "fixture-a", -1, 1, 37, False, "changed", INITIAL),
    ("legacy_reloaded", "initial", 65, "fixture-a", 1, 0, 65, True, "original", INITIAL),
    ("writer_refused", "initial", 65, "fixture-a", -1, 1, 37, False, "original", INITIAL),
    ("saved", "initial", 37, "fixture-b", -1, 0, None, False, "original", FINAL),
    ("restart", "restart", 37, "fixture-b", -1, 0, None, False, "missing", FINAL),
    ("missing_source", "restart", 37, "fixture-b", 2, 1, 37, False, "missing", FINAL),
    ("invalid_source", "restart", 37, "fixture-b", 2, 1, 37, False, "invalid", FINAL),
    ("midi_no_import", "restart", 37, "fixture-b", 3, 1, 37, False, "invalid", FINAL),
)


def actions():
    rows = []
    def action(label, suffix): rows.append((label, "invoke", suffix))
    def picker(prefix):
        action(prefix + "_sound", "studio.sound")
        action(prefix + "_output", "sound.output")
        action(prefix + "_legacy", "sound.output.legacy-preview")
    picker("cancel")
    action("cancel_picker", "sound.output.cancel")
    action("cancel_sound", "sound.cancel")
    picker("stale")
    action("stale_endpoint", "sound.output.next")
    action("stale_choose", "sound.output.select")
    action("stale_apply", "sound.apply")
    action("stale_cancel", "sound.cancel")
    picker("save")
    action("save_endpoint", "sound.output.next")
    action("save_choose", "sound.output.select")
    action("blocked_apply", "sound.apply")
    action("save_apply", "sound.apply")
    picker("missing")
    action("invalid_legacy", "sound.output.legacy-preview")
    action("midi_row", "sound.output.next")
    action("restart_picker_cancel", "sound.output.cancel")
    action("restart_sound_cancel", "sound.cancel")
    return tuple(rows)


def transport(folder, report):
    processes = report.get("processes", [])
    require([p.get("label") for p in processes] == ["initial", "restart"], "legacy preview process sequence")
    require(all(p.get("ci") is True and type(p.get("pid")) is int and p["pid"] > 0
        and type(p.get("hwnd")) is int and p["hwnd"] > 0 for p in processes)
        and len({p["pid"] for p in processes}) == 2, "legacy preview process identity")
    owners = {p["label"]: p for p in processes}
    require(report.get("process_exits") == [dict(label=p["label"], pid=p["pid"], hwnd=p["hwnd"], exit_code=0)
        for p in processes], "legacy preview process exits")
    commands = report.get("commands", [])
    require(isinstance(commands, list) and 1 <= len(commands) <= 256, "legacy preview command bound")
    lines = retained(folder, report.get("transcript"), 16 * 1024 * 1024).splitlines(keepends=True)
    bootstrap = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(len(lines) == len(commands) + 1 and parse_json(lines[0]) == bootstrap
        and report.get("client") == bootstrap and report.get("client_exit") == 0, "legacy preview UIA client")
    replies, command_owners, performed, binds = [], [], [], []
    owner = None
    for i, (command, raw) in enumerate(zip(commands, lines[1:]), 1):
        require(command.get("ordinal") == i and command.get("response_bytes") == len(raw)
            and command.get("response_sha256") == sha256(raw).hexdigest(), "legacy preview UIA raw binding")
        reply = parse_json(raw); replies.append(reply)
        request = command.get("request", {}); op = request.get("op")
        if op == "bind":
            label = command.get("label", "").removesuffix("_bind")
            require(label in owners, "legacy preview unknown binding")
            owner = label; binds.append(label)
            require(request == dict(op="bind", pid=owners[label]["pid"], hwnd=owners[label]["hwnd"]), "legacy preview foreign bind")
        elif op == "invoke":
            performed.append((command.get("label"), op, request.get("id")))
            require(owner is not None and request == dict(op=op, id=request.get("id"), text="", number=0), "legacy preview action arguments")
        elif op == "snapshot":
            require(owner is not None and request == {"op": "snapshot"}, "legacy preview snapshot arguments")
            if reply.get("ok") is True: tree(reply.get("result"), owners[owner]["pid"])
        else:
            require(op == "quit" and i == len(commands) and request == {"op": "quit"}, "legacy preview unexpected UIA operation")
        if op != "snapshot": require(reply.get("ok") is True, "legacy preview failed UIA action")
        command_owners.append(owner)
    require(tuple(performed) == actions() and binds == list(owners), "legacy preview exact action sequence")
    snapshot_attempts(commands, replies)
    return owners, commands, replies, command_owners


def verify(folder, exe, commit, *, report=None):
    folder, exe = Path(folder), Path(exe)
    if report is None:
        require((folder / "check.json").stat().st_size <= 1024 * 1024, "legacy preview receipt bound")
        report = parse_json((folder / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and re.fullmatch(r"[0-9a-f]{40}", commit), "legacy preview commit")
    require(report.get("passed") is True and report.get("clean_exits") == 2 and report.get("cleanup_errors") == []
        and report.get("fixture_device_only") is True, "legacy preview incomplete native run")
    require(all(report.get(k) is False for k in ("physical_input", "physical_sound", "physical_game",
        "acoustic_latency_measured", "release_accepted")), "legacy preview scope")
    require(report.get("exe_sha256") == sha256(exe.read_bytes()).hexdigest(), "legacy preview executable")
    files = report.get("files", []); by_name = {row.get("file"): row for row in files}
    expected_files = {"focused-inputs.json", "blocked-writer.bin", "clr-fixture.json"}
    expected_files.update("clr-" + name for name in CLR_FILES)
    expected_files.update(state[0] + ".settings" for state in STATES)
    expected_files.update(state[0] + ".source" for state in STATES if state[8] != "missing")
    require(len(files) == len(expected_files) and set(by_name) == expected_files,
            "legacy preview exact retained file inventory")
    for row in files: retained(folder, row, 512 * 1024)
    def read(name): return retained(folder, by_name[name], 512 * 1024)
    prepared = parse_json(read("focused-inputs.json"))
    require(prepared.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
        and all(prepared.get(k) == report.get(k) for k in ("commit", "exe_sha256", "bank_sha256", "midi_sha256")), "legacy preview prepared inputs")
    require(prepared.get("fonts") == inventory(exe.parent / "fonts")
        and prepared.get("loader_sha256") == sha256((exe.parent / "WebView2Loader.dll").read_bytes()).hexdigest()
        and prepared.get("worker_sha256") == sha256(exe.with_name("pianino-profile.exe").read_bytes()).hexdigest()
        and prepared.get("bank_sha256") == sha256(exe.with_name("piano.bin").read_bytes()).hexdigest(), "legacy preview actual assets")
    clr = parse_json(read("clr-fixture.json"))
    require(clr.get("schema") == "pianino.legacy-preview.clr-fixture.v1" and clr.get("passed") is True
        and clr.get("original_source") == SOURCE and clr.get("original_sha256") == PIN
        and clr.get("compile_exit") == clr.get("run_exit") == 0 and clr.get("source_modified") is False
        and clr.get("hardware") is False, "legacy preview actual CLR fixture")
    require(sha256(read("clr-PreviewAudioPreferences.cs")).hexdigest() == PIN
        and read("clr-Fixture.cs").decode("utf-8").replace("\r\n", "\n") == HARNESS
        and read("clr-run.stderr.log") == b""
        and read("clr-run.stdout.log").strip() == b"original_validator_rejections=4", "legacy preview original validator")
    require(isinstance(clr.get("files"), dict) and set(clr["files"]) == set(CLR_FILES),
            "legacy preview CLR file inventory")
    for name, pin in clr["files"].items():
        raw = read("clr-" + name)
        require(len(raw) == pin["bytes"] and sha256(raw).hexdigest() == pin["sha256"], "legacy preview CLR bytes")
    original = read("clr-preview-audio.json")
    require(original.startswith(b"\xef\xbb\xbf") and parse_json(original.decode("utf-8-sig")) ==
        dict(SchemaVersion=1, DeviceKey="interface:old-waveout-id", DeviceName="Наушники · USB", VolumePercent=37), "legacy preview CLR schema bytes")
    require(parse_json(read("clr-preview-default.json").decode("utf-8-sig")) ==
        dict(SchemaVersion=1, DeviceKey="", DeviceName="", VolumePercent=100), "legacy preview CLR null conversion")
    variants = dict(original=original, changed=original.replace(b'"VolumePercent":37', b'"VolumePercent":44'),
        invalid=original.replace(b'"SchemaVersion":1', b'"SchemaVersion":2'), missing=None)
    require(variants["changed"] != original and variants["invalid"] != original, "legacy preview mutation fixtures")
    require(read("blocked-writer.bin") == b"legacy preview fixture writer", "legacy preview writer sentinel")
    pins = report.get("source_files", [])
    require([row.get("file") for row in pins] == list(sources()), "legacy preview source inventory")
    for row in pins:
        raw = (ROOT / row["file"]).read_bytes()
        require(len(raw) == row["bytes"] and sha256(raw).hexdigest() == row["sha256"], "legacy preview source binding")
    owners, commands, replies, command_owners = transport(folder, report)
    observations = report.get("observations", [])
    require([o.get("step") for o in observations] == [s[0] for s in STATES], "legacy preview state coverage")
    previous = 0; observed = {}
    for row, (step, process, volume, endpoint, cursor, error, draft, legacy, source, saved) in zip(observations, STATES):
        ordinal = row.get("command")
        require(type(ordinal) is int and previous < ordinal <= len(commands) and command_owners[ordinal - 1] == process
            and row.get("process") == process, "legacy preview observation owner/order")
        previous = ordinal
        require(commands[ordinal - 1]["request"] == {"op": "snapshot"}
            and commands[ordinal - 1]["label"].startswith(step + "_snapshot_"), "legacy preview observed UIA binding")
        nodes = tree(replies[ordinal - 1]["result"], owners[process]["pid"])
        values = row.get("values", {})
        require(set(values) == {str(k) for k in METRICS} and all(type(v) is int for v in values.values()), "legacy preview metric schema")
        require(values["0"] == values["43"] == 0 and values["717"] == volume and values["718"] == 1
            and values["724"] == 1 and values["721"] == error and values["722"] == cursor
            and row.get("endpoint_sha256") == sha256(endpoint.encode()).hexdigest()
            and row.get("draft_volume") == draft and row.get("midi_sha256") == report.get("midi_sha256"), "legacy preview active/draft state: " + step)
        require(row.get("profile") == by_name[step + ".settings"] and read(step + ".settings") == saved, "legacy preview persisted settings")
        expected_source = variants[source]
        if expected_source is None: require(row.get("source") is None, "legacy preview missing source invented")
        else: require(row.get("source") == by_name[step + ".source"] and read(step + ".source") == expected_source, "legacy preview source changed")
        require(("sound.output.legacy-source" in nodes) is legacy, "legacy preview proposal visibility")
        if legacy:
            require(nodes["sound.output.legacy-source"]["name"] == "Прежний выход: Наушники · USB · 37%"
                and nodes["sound.output.device"]["name"] == "Наушники · USB"
                and nodes["sound.output.remember"]["toggle"] == 1, "legacy preview did not preserve explicit selected row")
        if 0 <= cursor <= 2:
            button = nodes.get("sound.output.legacy-preview", {})
            require(button.get("enabled") is True and button.get("control_type") == 50000, "legacy preview accessible import action")
            items = [node_bounds(n) for key, n in nodes.items() if key.startswith("sound.output.")
                and n.get("control_type") in (50000, 50002) and not n.get("offscreen")]
            for i, (x, y, w, h) in enumerate(items):
                for xx, yy, ww, hh in items[i + 1:]:
                    require(x + w <= xx or xx + ww <= x or y + h <= yy or yy + hh <= y, "legacy preview overlapping controls")
        else: require("sound.output.legacy-preview" not in nodes, "legacy audio import leaked into MIDI/closed panel")
        observed[step] = row
    captures = report.get("captures", [])
    require([c.get("step") for c in captures] == list(FRAMES), "legacy preview frame coverage")
    for c in captures:
        step = c["step"]; row = observed[step]; owner = owners[row["process"]]
        require(c.get("file") == step + ".png" and c.get("command") == row["command"]
            and c.get("pid") == owner["pid"] and c.get("hwnd") == owner["hwnd"]
            and c.get("process") == owner["label"] and c.get("dpi") == 96
            and c.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "legacy preview capture owner")
        w, h, rgb = png_pixels(retained(folder, c, 4 * 1024 * 1024), frame_size=(880, 520))
        require((c.get("width"), c.get("height")) == (w, h)
            and len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3]))) >= 8, "legacy preview empty frame")
    return dict(schema=SCHEMA, passed=True, commit=commit, observations=len(STATES), captures=len(FRAMES),
        actions=len(actions()), commands=len(commands), source_files=len(pins), clean_exits=2,
        legacy_schema_fields=4, automatic_device_matching=False, physical_sound=False, release_accepted=False)


def negative_controls(folder, exe, commit):
    original = parse_json((Path(folder) / "check.json").read_bytes())
    cases = (
        ("claimed_physical", lambda r: r.update(physical_sound=True)),
        ("cancel_volume", lambda r: r["observations"][2]["values"].update({"717": 37})),
        ("source_refusal_changed_device", lambda r: r["observations"][4].update(endpoint_sha256=sha256(b"fixture-b").hexdigest())),
        ("writer_refusal_changed_volume", lambda r: r["observations"][6]["values"].update({"717": 37})),
        ("restart_missing", lambda r: r["observations"][8]["values"].update({"717": 65})),
        ("foreign_capture", lambda r: r["captures"][0].update(pid=0)),
        ("missing_source_pin", lambda r: r["source_files"].pop()),
    )
    rejected = []
    for name, change in cases:
        value = copy.deepcopy(original); change(value)
        try: verify(folder, exe, commit, report=value)
        except ValueError: rejected.append(name)
        else: raise ValueError("legacy preview reader accepted " + name)
    return rejected


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("folder", "exe", "commit"): parser.add_argument(name)
    parser.add_argument("--negative-controls", action="store_true")
    args = parser.parse_args()
    result = verify(args.folder, args.exe, args.commit)
    if args.negative_controls: result["negative_controls"] = negative_controls(args.folder, args.exe, args.commit)
    print(json.dumps(result, ensure_ascii=False))
