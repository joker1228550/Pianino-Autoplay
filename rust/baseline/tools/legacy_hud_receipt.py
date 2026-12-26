#!/usr/bin/env python3
"""Independent readback of actual CLR, production HUD geometry and UIA sessions."""
import argparse
import copy
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import zlib

from accessibility_receipt import parse_json, require, tree, node_bounds
from audio_profiles_receipt import ROOT, retained, sources as audio_sources
from browser_receipt import png_pixels
from draft_transfer_inputs import inventory
from legacy_hud_fixture import (PIN, SOURCE, KEYBOARD_PIN, KEYBOARD_SOURCE, HARNESS,
    FILES as CLR_FILES, SCHEMA as CLR_SCHEMA, VECTORS_SCHEMA, INPUT, extract,
    SETTING_NAMES, RANGE_NAMES)
from midi_output_receipt import snapshot_attempts

SCHEMA = "pianino.legacy-hud.native.v1"
SUBDIR = "legacy-hud"
ORACLE = "hud::oracle_tests::original_clr_schema_range_and_geometry_vectors_agree"
METRICS = (0, 43, 710, 711, 715, 716, 717, 718, 719, 724,
           970, 971, 972, 973, 974, 975, 976, 977, 979, 981)
FRAMES = ("preview", "adjusted", "stale_refused", "writer_refused", "restart", "missing_source")
HUD_FRAMES = ("preview", "wide", "next_session")
FIELDS = ("CenterX", "Top", "Width", "Height", "Scale", "Opacity", "LookAheadMs")


def sources():
    return audio_sources() + ("rust/reference/sources.sha256",) + tuple(
        "rust/baseline/tools/" + name for name in
        ("legacy_hud_fixture.py", "legacy_hud_window.py", "legacy_hud_receipt.py"))


def guidance_midi():
    """Public deterministic 32.5-second C4/E4 score for the actual Assist UI."""
    def vlq(value):
        out = [value & 127]
        while value >> 7:
            value >>= 7
            out.insert(0, (value & 127) | 128)
        return bytes(out)
    track = bytearray(b"\0\xff\x51\x03\x07\xa1\x20")
    for index in range(5):
        track.extend(vlq(0 if index == 0 else 15 * 480) + b"\x90\x3c\x60")
        track.extend(b"\0\x90\x40\x60" + vlq(480) + b"\x80\x3c\0\0\x80\x40\0")
    track.extend(b"\0\xff\x2f\0")
    return b"MThd" + struct.pack(">IHHH", 6, 0, 1, 480) + b"MTrk" + struct.pack(">I", len(track)) + track


INITIAL = b"PNDESK2\0" + bytes((17, 28, 125, 200, 1, 65)) + struct.pack("<H", 9) + b"\1fixture-a"
FINAL = (b"PNDESK3\0" + INITIAL[8:17] + bytes((1, 0))
         + struct.pack("<7d", *(INPUT[name] for name in FIELDS)) + b"fixture-a")

# name, process, editing, legacy, reviewed, error, visible, phase, source,
# persisted profile. Every state is linked to an actual successful UIA snapshot.
STATES = (
    ("initial", "initial", False, False, False, False, False, 0, "original", INITIAL),
    ("preview", "initial", True, True, True, False, True, 0, "original", INITIAL),
    ("wide", "initial", True, True, True, False, True, 0, "original", INITIAL),
    ("adjusted", "initial", True, True, True, False, True, 0, "original", INITIAL),
    ("cancelled", "initial", False, False, False, False, False, 0, "original", INITIAL),
    ("stale_draft", "initial", True, True, True, False, True, 0, "original", INITIAL),
    ("stale_refused", "initial", True, True, True, True, True, 0, "changed", INITIAL),
    ("reloaded", "initial", True, True, True, False, True, 0, "original", INITIAL),
    ("writer_refused", "initial", True, True, True, True, True, 0, "original", INITIAL),
    ("saved", "initial", False, True, False, False, False, 0, "original", FINAL),
    ("restart", "restart", False, True, False, False, False, 0, "missing", FINAL),
    ("restored_edit", "restart", True, True, False, False, True, 0, "missing", FINAL),
    ("restart_ready", "restart", False, True, False, False, False, 0, "missing", FINAL),
    ("auto_playing", "restart", False, True, False, False, True, 2, "missing", FINAL),
    ("auto_paused", "restart", False, True, False, False, True, 3, "missing", FINAL),
    ("session_hidden", "restart", False, True, False, False, False, 3, "missing", FINAL),
    ("resume_hidden", "restart", False, True, False, False, False, 2, "missing", FINAL),
    ("stopped", "restart", False, True, False, False, False, 4, "missing", FINAL),
    ("next_session", "restart", False, True, False, False, True, 2, "missing", FINAL),
    ("next_stopped", "restart", False, True, False, False, False, 4, "missing", FINAL),
    ("missing_source", "restart", True, True, False, True, True, 4, "missing", FINAL),
    ("missing_save_refused", "restart", True, True, False, True, True, 4, "missing", FINAL),
    ("invalid_source", "restart", True, True, False, True, True, 4, "invalid", FINAL),
    ("complete", "restart", False, True, False, False, False, 4, "invalid", FINAL),
)


def actions():
    rows = []
    def act(label, identifier, op="invoke"): rows.append((label, op, identifier))
    def editor(prefix, load=True):
        act(prefix + "_controls", "studio.controls")
        act(prefix + "_editor", "studio.hud-settings")
        if load: act(prefix + "_import", "hud.legacy-import")
    editor("cancel", False)
    act("keep_save", "hud.save", "keep")
    act("cancel_import", "hud.legacy-import")
    act("stale_save", "before-import", "retained-invoke")
    act("wide_keys", "hud.all-keys", "toggle")
    act("narrow_keys", "hud.all-keys", "toggle")
    act("width_increase", "hud.width-up")
    act("height_decrease", "hud.height-down")
    act("ahead_increase", "hud.ahead-up")
    act("auto_disable", "hud.auto-show", "toggle")
    act("cancel_draft", "hud.cancel")
    editor("stale")
    act("stale_apply", "hud.save")
    act("stale_cancel", "hud.cancel")
    editor("save")
    act("blocked_apply", "hud.save")
    act("save_apply", "hud.save")
    editor("restored", False)
    act("restored_cancel", "hud.cancel")
    act("session_play", "studio.play")
    act("session_pause", "studio.pause")
    act("session_hide", "studio.hud", "toggle")
    act("session_resume", "studio.pause")
    act("session_stop", "studio.stop")
    act("next_play", "studio.play")
    act("next_stop", "studio.stop")
    editor("missing")
    act("missing_apply", "hud.save")
    act("invalid_import", "hud.legacy-import")
    act("invalid_cancel", "hud.cancel")
    return tuple(rows)


def transport(folder, report):
    processes = report.get("processes", [])
    require([p.get("label") for p in processes] == ["initial", "restart"]
        and len({p.get("pid") for p in processes}) == 2, "HUD process sequence")
    for p in processes:
        require(type(p.get("pid")) is int and p["pid"] > 0 and type(p.get("hwnd")) is int
            and p["hwnd"] > 0 and p.get("ci") is True and p.get("mode") == "--part easy --fixed"
            and p.get("midi_sha256") == report.get("midi_sha256"), "HUD actual owned Assist process")
    owners = {p["label"]: p for p in processes}
    require(report.get("process_exits") == [dict(label=p["label"], pid=p["pid"], hwnd=p["hwnd"], exit_code=0)
        for p in processes], "HUD process exits")
    commands = report.get("commands", [])
    require(isinstance(commands, list) and 1 <= len(commands) <= 256, "HUD command bound")
    lines = retained(folder, report.get("transcript"), 16 * 1024 * 1024).splitlines(keepends=True)
    bootstrap = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(len(lines) == len(commands) + 1 and parse_json(lines[0]) == bootstrap
        and report.get("client") == bootstrap and report.get("client_exit") == 0, "HUD UIA client")
    replies, command_owners, performed, binds = [], [], [], []
    owner = None
    for i, (command, raw) in enumerate(zip(commands, lines[1:]), 1):
        require(command.get("ordinal") == i and command.get("response_bytes") == len(raw)
            and command.get("response_sha256") == sha256(raw).hexdigest(), "HUD raw UIA response binding")
        reply = parse_json(raw); replies.append(reply)
        request = command.get("request", {}); op = request.get("op")
        if op == "bind":
            label = command.get("label", "").removesuffix("_bind")
            require(label in owners, "unknown HUD UIA binding")
            owner = label; binds.append(label)
            require(request == dict(op="bind", pid=owners[label]["pid"], hwnd=owners[label]["hwnd"]), "foreign HUD bind")
        elif op in ("invoke", "toggle"):
            performed.append((command.get("label"), op, request.get("id")))
            require(owner is not None and request == dict(op=op, id=request.get("id"), text="", number=0), "HUD action arguments")
        elif op == "keep":
            performed.append((command.get("label"), op, request.get("id")))
            require(owner == "initial" and request == dict(op="keep", id="hud.save", key="before-import")
                and reply.get("result", {}).get("automation_id") == "hud.save"
                and reply["result"].get("retained_invoke") is True, "HUD retained provider identity")
        elif op == "retained-invoke":
            performed.append((command.get("label"), op, request.get("key")))
            require(owner == "initial" and request == dict(op="retained-invoke", key="before-import")
                and reply.get("ok") is False and reply.get("error") == "System.Windows.Automation.ElementNotAvailableException",
                "HUD retired provider was not refused")
        elif op == "snapshot":
            require(owner is not None and request == {"op": "snapshot"}, "HUD snapshot arguments")
            if reply.get("ok") is True: tree(reply.get("result"), owners[owner]["pid"])
        else:
            require(op == "quit" and i == len(commands) and request == {"op": "quit"}, "unexpected HUD UIA operation")
        if op not in ("snapshot", "retained-invoke"):
            require(reply.get("ok") is True, "failed HUD UIA action")
        command_owners.append(owner)
    require(tuple(performed) == actions() and binds == list(owners), "HUD exact action sequence")
    snapshot_attempts(commands, replies)
    return owners, commands, replies, command_owners


def verify(folder, exe, commit, tests, *, report=None):
    folder, exe, tests = Path(folder), Path(exe), Path(tests)
    if report is None:
        require((folder / "check.json").stat().st_size <= 1024 * 1024, "HUD receipt bound")
        report = parse_json((folder / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
        and re.fullmatch(r"[0-9a-f]{40}", commit), "HUD exact revision")
    require(report.get("passed") is True and report.get("clean_exits") == 2
        and report.get("cleanup_errors") == [] and report.get("fixture_device_only") is True, "HUD incomplete native proof")
    require(all(report.get(k) is False for k in ("physical_input", "physical_sound", "physical_game",
        "acoustic_latency_measured", "release_accepted")), "HUD proof exceeded owned fixture scope")
    require(report.get("exe_sha256") == sha256(exe.read_bytes()).hexdigest(), "HUD production executable")
    files = report.get("files", []); by_name = {row.get("file"): row for row in files}
    expected_files = {"focused-inputs.json", "guidance.mid", "blocked-writer.bin", "clr-fixture.json",
                      "oracle.stdout.log", "oracle.stderr.log"}
    expected_files.update("clr-" + name for name in CLR_FILES)
    expected_files.update(s[0] + ".settings" for s in STATES)
    expected_files.update(s[0] + ".source" for s in STATES if s[8] != "missing")
    expected_files.update(s + suffix for s in HUD_FRAMES for suffix in ("-hud.png", "-hud.bgra.zlib"))
    require(len(files) == len(expected_files) and set(by_name) == expected_files, "HUD retained file inventory")
    for row in files: retained(folder, row, 4 * 1024 * 1024)
    def read(name): return retained(folder, by_name[name], 4 * 1024 * 1024)
    require(read("guidance.mid") == guidance_midi()
        and report.get("midi_sha256") == sha256(read("guidance.mid")).hexdigest(), "HUD actual opened score")
    prepared = parse_json(read("focused-inputs.json"))
    require(prepared.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
        and all(prepared.get(k) == report.get(k) for k in ("commit", "exe_sha256", "bank_sha256"))
        and prepared.get("midi_sha256") == report.get("prepared_midi_sha256"), "HUD prepared bundle differs")
    require(prepared.get("fonts") == inventory(exe.parent / "fonts")
        and prepared.get("loader_sha256") == sha256((exe.parent / "WebView2Loader.dll").read_bytes()).hexdigest()
        and prepared.get("worker_sha256") == sha256(exe.with_name("pianino-profile.exe").read_bytes()).hexdigest()
        and prepared.get("bank_sha256") == sha256(exe.with_name("piano.bin").read_bytes()).hexdigest(), "HUD actual native assets")
    clr = parse_json(read("clr-fixture.json"))
    compiled, extraction = extract(read("clr-Model.cs"))
    require(clr.get("schema") == CLR_SCHEMA and clr.get("passed") is True
        and clr.get("original_source") == SOURCE and clr.get("original_sha256") == PIN
        and clr.get("keyboard_source") == KEYBOARD_SOURCE and clr.get("keyboard_sha256") == KEYBOARD_PIN
        and clr.get("extraction") == extraction and read("clr-Model.SettingsRangeLayout.cs") == compiled
        and sha256(read("clr-PianoKeyboardLayout.cs")).hexdigest() == KEYBOARD_PIN
        and clr.get("compile_exit") == clr.get("run_exit") == 0 and clr.get("source_modified") is False
        and clr.get("hardware") is False and clr.get("original_application_started") is False
        and clr.get("compilation_mode") == "original-contiguous-model-prefix-and-complete-keyboard", "HUD original CLR provenance")
    require(read("clr-Fixture.cs").decode("utf-8").replace("\r\n", "\n") == HARNESS
        and read("clr-run.stderr.log") == b""
        and read("clr-run.stdout.log").strip() == b"original_hud_settings=9;bounds=54;ranges=6;invalid_pitch_rejections=2",
        "HUD actual CLR execution")
    require(isinstance(clr.get("files"), dict) and set(clr["files"]) == set(CLR_FILES), "HUD CLR file list")
    for name, pin in clr["files"].items():
        raw = read("clr-" + name)
        require(len(raw) == pin["bytes"] and sha256(raw).hexdigest() == pin["sha256"], "HUD CLR file bytes")
    vectors = parse_json(read("clr-vectors.json").decode("utf-8-sig"))
    require(vectors.get("schema") == VECTORS_SCHEMA
        and [v.get("name") for v in vectors.get("settings", [])] == list(SETTING_NAMES)
        and [v.get("name") for v in vectors.get("ranges", [])] == list(RANGE_NAMES)
        and len(vectors.get("bounds", [])) == 54 and vectors.get("invalid_pitch_rejections") == 2
        and all(vectors.get(k) is True for k in ("original_load", "original_placement", "original_pitch_range"))
        and vectors.get("hardware") is False and vectors.get("original_application_started") is False, "HUD CLR vector scope")
    original = read("clr-hud-import.json")
    require(original.startswith(b"\xef\xbb\xbf") and parse_json(original.decode("utf-8-sig")) == INPUT, "HUD exact original schema")
    oracle = report.get("oracle", {})
    raw = read("oracle.stdout.log"); text = raw.decode("utf-8")
    require(oracle.get("name") == ORACLE and oracle.get("exit_code") == 0
        and oracle.get("capture") == "synchronous-subprocess-wait"
        and oracle.get("test_executable_sha256") == sha256(tests.read_bytes()).hexdigest()
        and oracle.get("stdout") == by_name["oracle.stdout.log"] and oracle.get("stderr") == by_name["oracle.stderr.log"]
        and read("oracle.stderr.log") == b""
        and text.count("LEGACY_HUD_ORACLE settings=6 bounds=54 ranges=6 settings_refused=2 original_pitch_refused=2") == 1
        and len(re.findall(r"(?m)^test " + re.escape(ORACLE) + r" \.\.\. LEGACY_HUD_ORACLE", text)) == 1
        and len(re.findall(r"(?m)^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out;", text)) == 1,
        "HUD production Rust / direct original CLR semantic comparison")
    variants = dict(original=original, changed=original.replace(b'"LookAheadMs":5250', b'"LookAheadMs":6000'),
                    invalid=original.replace(b'"Version":2', b'"Version":3'), missing=None)
    require(variants["changed"] != original and variants["invalid"] != original
        and read("blocked-writer.bin") == b"legacy HUD fixture writer", "HUD refusal fixtures")
    pins = report.get("source_files", [])
    require([row.get("file") for row in pins] == list(sources()), "HUD source closure")
    for row in pins:
        raw = (ROOT / row["file"]).read_bytes()
        require(len(raw) == row["bytes"] and sha256(raw).hexdigest() == row["sha256"], "HUD exact source bytes")
    owners, commands, replies, command_owners = transport(folder, report)
    observations = report.get("observations", [])
    require([o.get("step") for o in observations] == [s[0] for s in STATES], "HUD state coverage")
    previous, observed = 0, {}
    numeric_controls = ("left", "right", "up", "down", "zoom-out", "zoom-in", "opacity-up", "opacity-down",
                        "width-down", "width-up", "height-down", "height-up", "ahead-down", "ahead-up")
    for row, (step, process, editing, legacy, review, error, visible, phase, source, saved) in zip(observations, STATES):
        ordinal = row.get("command")
        require(type(ordinal) is int and previous < ordinal <= len(commands) and command_owners[ordinal - 1] == process
            and row.get("process") == process, "HUD observation owner/order")
        previous = ordinal
        require(commands[ordinal - 1]["request"] == {"op": "snapshot"}
            and commands[ordinal - 1]["label"].startswith(step + "_snapshot_"), "HUD observation UIA binding")
        nodes = tree(replies[ordinal - 1]["result"], owners[process]["pid"])
        values = row.get("values", {})
        require(set(values) == {str(k) for k in METRICS} and all(type(v) is int for v in values.values()), "HUD metric types")
        expected = {43:0, 710:int(editing), 711:0, 715:96 if legacy else 200, 716:1, 717:65, 718:1,
            719:int(error), 724:1, 970:int(legacy), 971:int(legacy and step != "adjusted"),
            972:int(step == "wide"), 973:int(visible), 974:242550 if step == "adjusted" else 231525 if legacy else 132300,
            977:int(review), 979:phase, 981:1}
        require(all(values[str(k)] == v for k, v in expected.items()) and values["0"] >= 0
            and (phase != 0 or values["0"] == 0)
            and row.get("endpoint_sha256") == sha256(b"fixture-a").hexdigest()
            and row.get("midi_sha256") == report.get("midi_sha256"), "HUD state or independent audio changed: " + step)
        parameters = [round(INPUT[k] * 1_000_000) for k in FIELDS] if legacy else [-1] * 7
        if step == "adjusted": parameters[2], parameters[3], parameters[6] = 645000, 555000, 5500000000
        require(row.get("parameters") == parameters, "HUD imported values or edit semantics: " + step)
        if legacy:
            require((values["975"], values["976"]) == ((36, 96) if step == "wide" else (53, 69)), "HUD stable score range")
        require(row.get("profile") == by_name[step + ".settings"] and read(step + ".settings") == saved, "HUD persistence/CAS/audio merge")
        if source == "missing": require(row.get("source") is None, "HUD missing source fabricated")
        else: require(row.get("source") == by_name[step + ".source"] and read(step + ".source") == variants[source], "HUD source was altered")
        require(("hud.save" in nodes) is editing, "HUD editor visibility")
        if editing:
            ids = ["hud." + key for key in numeric_controls] + ["hud.auto-show", "hud.all-keys", "hud.legacy-import", "hud.reset-position", "hud.save", "hud.cancel", "hud.motion"]
            require(all(nodes.get(k, {}).get("enabled") is True for k in ids), "HUD accessible editing actions")
            require(nodes["hud.auto-show"]["toggle"] == expected[971]
                and nodes["hud.all-keys"]["toggle"] == expected[972], "HUD accessible toggles")
            rectangles = [node_bounds(nodes[k]) for k in ids]
            for i, (x, y, w, h) in enumerate(rectangles):
                require(not nodes[ids[i]].get("offscreen"), "HUD control offscreen")
                for xx, yy, ww, hh in rectangles[i + 1:]:
                    require(x + w <= xx or xx + ww <= x or y + h <= yy or yy + hh <= y, "HUD overlapping actions")
        viewport = row.get("viewport")
        require(isinstance(viewport, list) and len(viewport) == 4 and all(type(v) is int for v in viewport)
            and viewport[2:] == [880, 520], "HUD owned viewport bounds")
        popup = row.get("popup")
        if not visible: require(popup is None, "HUD automatic show occurred without a session")
        else:
            require(isinstance(popup, dict) and popup.get("pid") == owners[process]["pid"]
                and type(popup.get("hwnd")) is int and popup["hwnd"] > 0 and popup["hwnd"] != owners[process]["hwnd"], "HUD foreign popup")
            if step != "adjusted":
                count = 36 if step == "wide" else 10
                candidates = [v for v in vectors["bounds"] if v["setting"] == "import"
                    and v["viewport"] == [0,0,880,520] and v["white_count"] == count]
                require(len(candidates) == 1, "HUD original geometry vector missing")
                bounds = candidates[0]["bounds"]
                require(popup.get("bounds") == [bounds[0] + viewport[0], bounds[1] + viewport[1], *bounds[2:]],
                        "HUD actual owned window disagrees with original CLR placement")
            else:
                before, after = observed["preview"]["popup"]["bounds"], popup.get("bounds", [])
                require(len(after) == 4 and after[2] > before[2] and after[3] < before[3], "HUD size controls did not affect rendering")
        observed[step] = row
    captures = report.get("captures", [])
    require([c.get("step") for c in captures] == list(FRAMES), "HUD client frame coverage")
    for c in captures:
        row = observed[c["step"]]; owner = owners[row["process"]]
        require(c.get("file") == c["step"] + ".png" and c.get("command") == row["command"]
            and c.get("pid") == owner["pid"] and c.get("hwnd") == owner["hwnd"]
            and c.get("process") == owner["label"] and c.get("dpi") == 96
            and c.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "HUD client capture owner")
        w, h, rgb = png_pixels(retained(folder, c, 4 * 1024 * 1024), frame_size=(880,520))
        require((c.get("width"), c.get("height")) == (w,h)
            and len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3]))) >= 8, "HUD blank owner frame")
    captures = report.get("hud_captures", [])
    require([c.get("step") for c in captures] == list(HUD_FRAMES), "HUD submitted pixel coverage")
    for c in captures:
        step = c["step"]; row = observed[step]; owner = owners[row["process"]]
        require(c.get("command") == row["command"] and c.get("process") == owner["label"]
            and c.get("owner") == owner["hwnd"] and all(c.get(k) == row["popup"][k] for k in ("pid","hwnd","bounds"))
            and c.get("opacity") == 96 and c.get("capture") == "owned submitted premultiplied DIB before global opacity"
            and c.get("frame") == by_name[step + "-hud.png"] and c.get("pixels") == by_name[step + "-hud.bgra.zlib"], "HUD raster ownership")
        width, height = c["bounds"][2:]
        require(0 < width <= 880 and 0 < height <= 520, "HUD raster bound")
        decoder = zlib.decompressobj(); raw = decoder.decompress(read(step + "-hud.bgra.zlib"), width * height * 4 + 1)
        require(decoder.eof and not decoder.unused_data and not decoder.unconsumed_tail
            and len(raw) == width * height * 4 and sha256(raw).hexdigest() == c.get("raw_sha256"), "HUD submitted raster bytes")
        _, _, rgb = png_pixels(read(step + "-hud.png"), frame_size=(width,height))
        require(rgb[0::3] == raw[2::4] and rgb[1::3] == raw[1::4] and rgb[2::3] == raw[0::4]
            and len(set(zip(rgb[0::3],rgb[1::3],rgb[2::3]))) >= 8, "HUD PNG differs from submitted pixels")
    return dict(schema=SCHEMA, passed=True, commit=commit, observations=len(STATES),
        captures=len(FRAMES) + len(HUD_FRAMES), actions=len(actions()), commands=len(commands),
        source_files=len(pins), original_fields=10, original_bounds=54, original_ranges=6,
        clean_exits=2, owned_viewport_only=True, physical_game=False, release_accepted=False)


def negative_controls(folder, exe, commit, tests):
    original = parse_json((Path(folder) / "check.json").read_bytes())
    cases = (
        ("claimed_game_acceptance", lambda r: r.update(physical_game=True)),
        ("cancel_changed_audio", lambda r: r["observations"][4]["values"].update({"717":37})),
        ("refusal_published_hud", lambda r: r["observations"][6].update(profile=r["observations"][9]["profile"])),
        ("wide_range_ignored", lambda r: r["observations"][2]["values"].update({"976":69})),
        ("wrong_original_geometry", lambda r: r["observations"][1]["popup"]["bounds"].__setitem__(2,1)),
        ("restart_auto_started", lambda r: r["observations"][10]["values"].update({"973":1})),
        ("pause_lost_session", lambda r: r["observations"][14]["values"].update({"973":0})),
        ("resume_ignored_hide", lambda r: r["observations"][16]["values"].update({"973":1})),
        ("missing_clr_oracle", lambda r: r.pop("oracle")),
        ("foreign_hud_pixels", lambda r: r["hud_captures"][0].update(pid=0)),
        ("source_pin_missing", lambda r: r["source_files"].pop()),
    )
    rejected = []
    for name, change in cases:
        report = copy.deepcopy(original); change(report)
        try: verify(folder, exe, commit, tests, report=report)
        except ValueError: rejected.append(name)
        else: raise ValueError("HUD reader accepted " + name)
    return rejected


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("folder", "exe", "commit", "tests"): parser.add_argument(name)
    parser.add_argument("--negative-controls", action="store_true")
    args = parser.parse_args()
    result = verify(args.folder, args.exe, args.commit, args.tests)
    if args.negative_controls: result["negative_controls"] = negative_controls(args.folder, args.exe, args.commit, args.tests)
    print(json.dumps(result, ensure_ascii=False))
