"""Strict independent readback of the native buffer-profile UIA scenario."""
import argparse
import copy
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import struct

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels
from draft_transfer_inputs import inventory
from midi_output_receipt import snapshot_attempts

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.audio-profiles.native.v1"
SUBDIR = "audio-profiles"
METRICS = (0, 43, 717, 718, 720, 721, 722, 724, 725)
FRAMES = ("stable_picker", "remember_low_draft", "blocked_save", "restart_low_picker", "missing_picker")
SOURCES = (
    ".github/workflows/pianino-calibration-focused.yml",
    ".github/scripts/calibration_route_check.py",
    ".github/scripts/rust_candidate_receipt.py",
    "Release3187/native.py",
    "rust/Cargo.toml", "rust/Cargo.lock", "rust/rust-toolchain.toml", "rust/.cargo/config.toml",
    *("rust/baseline/tools/" + name for name in (
        "audio_profiles_window.py", "audio_profiles_receipt.py", "accessibility_window.py",
        "accessibility_receipt.py", "accessibility_fixture.py", "accessibility_client.cs",
        "accessibility_client.ps1", "browser_window.py", "browser_receipt.py",
        "browser_lifecycle.py", "desktop_settings_window.py", "desktop_settings_receipt.py",
        "draft_transfer_inputs.py", "webview2_loader.py", "midi_output_receipt.py",
        "appearance_receipt.py", "diagnostic_disk.py", "profile_plan.py")),
)


def sources():
    return tuple(sorted(path.relative_to(ROOT).as_posix()
                        for path in (ROOT / "rust/crates").rglob("*.rs"))) + SOURCES


def encoded(low, endpoint):
    data = endpoint.encode("utf-8")
    return ((b"PNDESK2\0" if low else b"PNDESK1\0")
            + bytes((50, 45, 100, 245, 0, 65)) + struct.pack("<H", len(data))
            + (b"\1" if low else b"") + data)


LOW = encoded(True, "fixture-a")
STABLE = encoded(False, "fixture-a")
MISSING = encoded(True, "disconnected-profile-fixture")
# (step, process, active policy, visible picker policy, selected endpoint, error, saved bytes)
STATES = (
    ("initial_default", "initial", 0, None, 0, 0, None),
    ("stable_picker", "initial", 0, 0, 0, 0, None),
    ("cancel_low_draft", "initial", 0, 1, 0, 0, None),
    ("cancel_unchanged", "initial", 0, None, 0, 0, None),
    ("remember_low_draft", "initial", 0, 1, 0, 0, None),
    ("blocked_save", "initial", 0, None, 0, 1, None),
    ("saved_low", "initial", 1, None, 1, 0, LOW),
    ("restart_low", "restart", 1, None, 1, 0, LOW),
    ("restart_low_picker", "restart", 1, 1, 1, 0, LOW),
    ("stable_draft", "restart", 1, 0, 1, 0, LOW),
    ("saved_stable", "restart", 0, None, 1, 0, STABLE),
    ("missing_selected", "disconnected", 1, None, 1, 0, MISSING),
    ("missing_picker", "disconnected", 1, 1, 1, 0, MISSING),
    ("missing_preserved", "disconnected", 1, None, 1, 0, MISSING),
)


def actions():
    result = []
    def put(label, op, identifier):
        result.append((label, op, identifier))
    def picker(prefix):
        put(prefix + "_sound", "invoke", "studio.sound")
        put(prefix + "_output", "invoke", "sound.output")
    picker("cancel")
    put("cancel_low", "toggle", "sound.output.low-latency")
    put("cancel_choose", "invoke", "sound.output.select")
    put("cancel_dismiss", "invoke", "sound.cancel")
    picker("save")
    put("save_endpoint", "invoke", "sound.output.next")
    put("save_low", "toggle", "sound.output.low-latency")
    put("save_remember", "toggle", "sound.output.remember")
    put("save_choose", "invoke", "sound.output.select")
    put("blocked_apply", "invoke", "sound.apply")
    put("save_apply", "invoke", "sound.apply")
    picker("stable")
    put("stable_mode", "toggle", "sound.output.low-latency")
    put("stable_remember", "toggle", "sound.output.remember")
    put("stable_choose", "invoke", "sound.output.select")
    put("stable_apply", "invoke", "sound.apply")
    picker("missing")
    put("missing_back", "invoke", "sound.output.cancel")
    put("missing_sound_cancel", "invoke", "sound.cancel")
    return tuple(result)


def retained(folder, row, maximum):
    require(isinstance(row, dict), "audio profile file descriptor")
    name = row.get("file")
    require(isinstance(name, str) and Path(name).name == name and name not in (".", ".."),
            "audio profile retained path")
    path = folder / name
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= maximum,
            "audio profile missing/large file: " + name)
    raw = path.read_bytes()
    require(sha256(raw).hexdigest() == row.get("sha256"), "audio profile retained hash: " + name)
    if "bytes" in row:
        require(type(row["bytes"]) is int and len(raw) == row["bytes"], "audio profile retained length")
    return raw


def verify(folder, exe, commit, *, report=None):
    folder, exe = Path(folder), Path(exe)
    if report is None:
        require((folder / "check.json").stat().st_size <= 1024 * 1024, "audio profile receipt bound")
        report = parse_json((folder / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "audio profile source identity")
    require(report.get("passed") is True and report.get("clean_exits") == 3
            and report.get("cleanup_errors") == [] and report.get("fixture_device_only") is True,
            "audio profile native scenario incomplete")
    require(all(report.get(key) is False for key in (
        "physical_input", "physical_sound", "physical_game", "acoustic_latency_measured", "release_accepted")),
        "audio profile scope claims")
    require(report.get("exe_sha256") == sha256(exe.read_bytes()).hexdigest(), "audio profile executable binding")

    files = report.get("files", [])
    expected_names = ["focused-inputs.json", "blocked-writer.bin"] + [s[0] + ".settings" for s in STATES if s[6] is not None]
    require(len(files) == len(expected_names) and {row.get("file") for row in files} == set(expected_names),
            "audio profile file inventory")
    by_name = {row["file"]: row for row in files}
    prepared = parse_json(retained(folder, by_name["focused-inputs.json"], 128 * 1024))
    require(prepared.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
            and all(prepared.get(key) == report.get(key) for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256")),
            "audio profile focused input binding")
    require(prepared.get("fonts") == inventory(exe.parent / "fonts")
            and prepared.get("loader_sha256") == sha256((exe.parent / "WebView2Loader.dll").read_bytes()).hexdigest()
            and prepared.get("worker_sha256") == sha256(exe.with_name("pianino-profile.exe").read_bytes()).hexdigest()
            and report.get("bank_sha256") == sha256(exe.with_name("piano.bin").read_bytes()).hexdigest(),
            "audio profile actual assets/binaries differ")
    require(retained(folder, by_name["blocked-writer.bin"], 4096) == b"owned profile writer sentinel",
            "audio profile refused save lost another writer")

    pins = report.get("source_files", [])
    require([row.get("file") for row in pins] == list(sources()), "audio profile source manifest")
    for row in pins:
        raw = (ROOT / row["file"]).read_bytes()
        require(len(raw) == row.get("bytes") and sha256(raw).hexdigest() == row.get("sha256"),
                "audio profile source bytes: " + row["file"])
    processes = report.get("processes", [])
    require([p.get("label") for p in processes] == ["initial", "restart", "disconnected"], "audio profile process stages")
    require(all(p.get("ci") is True and type(p.get("pid")) is int and p["pid"] > 0
                and type(p.get("hwnd")) is int and p["hwnd"] > 0 for p in processes)
            and len({p["pid"] for p in processes}) == 3, "audio profile owned process identities")
    owners = {p["label"]: p for p in processes}
    require(report.get("process_exits") == [dict(label=p["label"], pid=p["pid"], hwnd=p["hwnd"], exit_code=0) for p in processes],
            "audio profile process exits")
    commands = report.get("commands", [])
    require(isinstance(commands, list) and 1 <= len(commands) <= 256, "audio profile command bound")
    raw_lines = retained(folder, report.get("transcript"), 16 * 1024 * 1024).splitlines(keepends=True)
    require(len(raw_lines) == len(commands) + 1 and parse_json(raw_lines[0]) ==
            dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "audio profile actual UIA bootstrap")
    replies, bound, seen_actions, bindings = [], None, [], []
    for index, (command, raw) in enumerate(zip(commands, raw_lines[1:]), 1):
        require(command.get("ordinal") == index and command.get("response_bytes") == len(raw)
                and command.get("response_sha256") == sha256(raw).hexdigest(), "audio profile raw UIA reply binding")
        reply = parse_json(raw); replies.append(reply)
        request = command.get("request", {}); op = request.get("op")
        if op == "bind":
            label = command.get("label", "").removesuffix("_bind")
            require(label in owners, "audio profile unknown process bind")
            bound = owners[label]; bindings.append(label)
            require(request == dict(op="bind", pid=bound["pid"], hwnd=bound["hwnd"]), "audio profile bind escaped owner")
        elif op in ("invoke", "toggle"):
            seen_actions.append((command.get("label"), op, request.get("id")))
            require(bound is not None and request == dict(op=op, id=request.get("id"), text="", number=0),
                    "audio profile action arguments")
        elif op == "snapshot":
            if reply.get("ok") is True:
                tree(reply.get("result"), bound["pid"])
        else:
            require(op == "quit" and index == len(commands) and request == {"op": "quit"}, "audio profile unexpected UIA operation")
        if op != "snapshot":
            require(reply.get("ok") is True, "audio profile UIA action failed")
    require(tuple(seen_actions) == actions() and bindings == list(owners), "audio profile action sequence/repeated action")
    transient_reads = snapshot_attempts(commands, replies)
    require(report.get("client_exit") == 0 and report.get("client") == parse_json(raw_lines[0]), "audio profile UIA client exit")

    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == [s[0] for s in STATES], "audio profile observation coverage")
    observed = {}
    previous = 0
    for row, (step, process, active, picker, endpoint, error, saved) in zip(observations, STATES):
        ordinal = row.get("command")
        require(type(ordinal) is int and previous < ordinal <= len(commands), "audio profile observation order")
        previous = ordinal
        require(row.get("process") == process and row.get("source_sha256") == report.get("midi_sha256"), "audio profile observation owner/source")
        command = commands[ordinal - 1]
        require(command["request"] == {"op": "snapshot"} and command["label"].startswith(step + "_snapshot_"), "audio profile observation snapshot binding")
        nodes = tree(replies[ordinal - 1].get("result"), owners[process]["pid"])
        values = row.get("values", {})
        require(set(values) == {str(k) for k in METRICS} and all(type(value) is int for value in values.values()), "audio profile state metric shape")
        require(values["0"] == values["43"] == 0 and values["717"] == 65
                and values["724"] == active and values["718"] == endpoint and values["721"] == error,
                "audio profile active selection/playback/error state: " + step)
        if picker is not None:
            node = nodes.get("sound.output.low-latency", {})
            require(node.get("toggle") == picker and node.get("enabled") is True
                    and node.get("control_type") == 50002 and 10015 in node.get("patterns", [])
                    and values["725"] == picker, "audio profile actual Toggle state: " + step)
            require(nodes.get("sound.output.select", {}).get("enabled") is (step != "missing_picker"), "audio profile unavailable output selection")
            if step == "missing_picker":
                require(nodes.get("sound.output.device", {}).get("name") == "Выбранный аудиовыход недоступен", "audio profile missing endpoint label")
        else:
            require("sound.output.low-latency" not in nodes, "audio profile unexpectedly open picker")
        if saved is None:
            require(row.get("profile") is None, "audio profile cancel/refusal wrote settings")
        else:
            require(row.get("profile") == by_name[step + ".settings"]
                    and retained(folder, row["profile"], 4096) == saved, "audio profile persisted bytes differ: " + step)
        observed[step] = row
    captures = report.get("captures", [])
    require([r.get("step") for r in captures] == list(FRAMES), "audio profile screenshot coverage")
    for row in captures:
        step = row["step"]; owner = owners[observed[step]["process"]]
        require(row.get("file") == step + ".png" and row.get("command") == observed[step]["command"]
                and row.get("process") == owner["label"] and row.get("pid") == owner["pid"]
                and row.get("hwnd") == owner["hwnd"] and row.get("dpi") == 96
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes",
                "audio profile capture owner/origin")
        width, height, rgb = png_pixels(retained(folder, row, 4 * 1024 * 1024), frame_size=(880, 520))
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require((row.get("width"), row.get("height")) == (width, height)
                and row.get("colors") == len(colors) and len(colors) >= 8
                and sum(count for color, count in colors.items() if max(color) > 150) >= 100,
                "audio profile blank/unbound screenshot")
    return dict(schema=SCHEMA, commit=commit, passed=True, states=len(STATES), captures=len(FRAMES),
                uia_actions=len(seen_actions), uia_commands=len(commands), transient_reads=transient_reads,
                clean_exits=3, source_files=len(pins), stable_v1_compatible=True,
                low_profile_restarted=True, physical_sound=False, acoustic_latency_measured=False)


def negative_controls(folder, exe, commit):
    original = parse_json((Path(folder) / "check.json").read_bytes())
    controls = (
        ("physical-latency-claim", lambda r: r.update(acoustic_latency_measured=True)),
        ("lost-restart-profile", lambda r: r["observations"][7]["values"].update({"724": 0})),
        ("cancel-applied-profile", lambda r: r["observations"][3]["values"].update({"724": 1})),
        ("failed-save-applied-profile", lambda r: r["observations"][5]["values"].update({"724": 1})),
        ("missing-endpoint-fallback", lambda r: r["observations"][11]["values"].update({"718": 0})),
        ("snapshot-unbound", lambda r: r["observations"][8].update(command=1)),
        ("foreign-capture-owner", lambda r: r["captures"][0].update(pid=0)),
        ("missing-clean-exit", lambda r: r["process_exits"].pop()),
        ("different-source", lambda r: r["source_files"][0].update(sha256="0" * 64)),
    )
    rejected = []
    for name, damage in controls:
        changed = copy.deepcopy(original); damage(changed)
        try:
            verify(folder, exe, commit, report=changed)
        except ValueError:
            rejected.append(name)
        else:
            raise ValueError("audio profile reader accepted damaged evidence: " + name)
    return rejected


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("folder", "exe", "commit"):
        parser.add_argument(name)
    parser.add_argument("--negative-controls", action="store_true")
    args = parser.parse_args()
    result = verify(args.folder, args.exe, args.commit)
    if args.negative_controls:
        result["negative_controls"] = negative_controls(args.folder, args.exe, args.commit)
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))
