"""Independent bytes/UIA readback for bounded main-canvas forced colours.

This reader never runs the PE or changes Windows. The twelve retained RGB
frames cover Home, Studio and Source at actual/dark/light/restored palettes;
they do not claim every dialog, physical DPI, narrator or enlarged text.
"""
import argparse
import copy
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import tempfile

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.appearance.native.v1"
SUBDIR = "appearance"
SIZE = (880, 520)
CI = 0x8168
COLORS = ("window", "window_text", "button", "button_text", "disabled",
          "highlight", "highlight_text")
DARK = [0x000000, 0xffffff, 0x000000, 0xffffff, 0x808080, 0xffff00, 0x000000]
LIGHT = [0xffffff, 0x000000, 0xffffff, 0x000000, 0x555555, 0x000080, 0xffffff]
NEON = [0x080914, 0xf3f6ff, 0x14162b, 0xf3f6ff, 0xa7afd0, 0x44ffdf, 0x080914]
SURFACES = ("home", "studio", "source")
MODES = ("actual", "dark", "light", "restored")
STEPS = tuple(page + "_" + mode for page in SURFACES for mode in MODES)
METRICS = (0, 30, 37, 38, 39, 42, 43, 70, 315)
FLAGS = ("physical_input", "physical_sound", "physical_game", "narrator_manual",
         "os_settings_changed", "physical_monitor_dpi", "all_surfaces",
         "text_scale_activated", "production_acceptance")
CONTROLS = {
    "home": ("home.open", "home.new", "home.music", "home.versions", "home.controls",
             "home.recognition", "home.import"),
    "studio": ("studio.play", "studio.pause", "studio.stop", "studio.volume", "studio.source"),
    "source": ("source.notes", "source.action.edit", "source.action.undo", "source.action.back"),
}


def digest(raw):
    return sha256(raw).hexdigest()


def fixture_bytes():
    # Format 0, PPQ 480, program 0; three sequential 480-tick notes. The source
    # is fully synthetic and has no percussion, pedal or hidden second layer.
    events = b"\0\xff\x03\x0cP appearance\0\xff\x51\x03\x07\xa1\x20\0\xc0\0"
    for pitch in (60, 64, 67):
        events += bytes((0, 0x90, pitch, 96, 0x83, 0x60, 0x80, pitch, 0))
    events += b"\0\xff\x2f\0"
    return (b"MThd" + struct.pack(">IHHH", 6, 0, 1, 480)
            + b"MTrk" + struct.pack(">I", len(events)) + events)


def sources():
    code = sorted(p.relative_to(ROOT).as_posix()
                  for p in (ROOT / "rust/crates").rglob("*.rs"))
    tools = ("appearance_window.py", "appearance_receipt.py", "accessibility_window.py",
             "accessibility_receipt.py", "accessibility_fixture.py", "accessibility_client.cs",
             "accessibility_client.ps1", "browser_window.py", "browser_receipt.py",
             "browser_lifecycle.py", "desktop_settings_window.py", "desktop_settings_receipt.py",
             "diagnostic_disk.py", "profile_plan.py", "draft_transfer_inputs.py",
             "webview2_loader.py", "package_portable.py")
    return tuple(code + ["rust/baseline/tools/" + name for name in tools]
                 + [".github/scripts/rust_candidate_receipt.py",
                    ".github/workflows/pianino-editor-focused.yml",
                    ".github/workflows/pianino-rust3187-reference.yml"])


def checked(root, row, maximum=16 * 1024 * 1024):
    name = row.get("file")
    require(isinstance(name, str) and Path(name).name == name and name not in (".", "..")
            and ":" not in name and "\\" not in name, "appearance retained file path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and 0 <= path.stat().st_size <= maximum,
            "appearance missing or large file: " + name)
    raw = path.read_bytes()
    require(len(raw) == row.get("bytes") and digest(raw) == row.get("sha256"),
            "appearance retained bytes differ: " + name)
    return raw


def system_value(value):
    require(isinstance(value, dict) and value.get("api") == "SPI_GETHIGHCONTRAST/GetSysColor"
            and value.get("query_ok") is True and type(value.get("flags")) is int
            and 0 <= value["flags"] <= 0xffffffff
            and type(value.get("high_contrast")) is bool
            and value["high_contrast"] == bool(value["flags"] & 1),
            "appearance actual system query")
    colors = value.get("colors")
    require(isinstance(colors, list) and len(colors) == len(COLORS)
            and all(type(c) is int and 0 <= c <= 0xffffff for c in colors),
            "appearance actual system colour format")
    return colors


def geometry(nodes, page):
    root = nodes["pianino.studio"]["bounds"]
    require(tuple(root[2:]) == SIZE, "appearance client geometry")
    rx, ry, rw, rh = root
    for key in CONTROLS[page]:
        require(key in nodes and not nodes[key]["offscreen"], "appearance required control: " + key)
    for key, node in nodes.items():
        if key == "pianino.studio" or node["offscreen"]:
            continue
        x, y, w, h = node["bounds"]
        require(w > 0 and h > 0 and rx <= x and ry <= y
                and x + w <= rx + rw + 1 and y + h <= ry + rh + 1,
                "appearance control outside actual client: " + key)
    if page == "studio":
        require(nodes["studio.play"]["enabled"] and not nodes["studio.pause"]["enabled"]
                and not nodes["studio.stop"]["enabled"], "appearance inactive transport state")
    if page == "source":
        require(not nodes["source.action.undo"]["enabled"], "appearance inactive Undo state")
        rows = [node for key, node in nodes.items() if key.startswith("source.note.")]
        require(len(rows) == 3 and [row["name"] for row in rows] == [
            f"Нота {i + 1}, MIDI {pitch}, сила 96, начало {i * 480}"
            for i, pitch in enumerate((60, 64, 67))], "appearance synthetic note identity")


def view_identity(nodes):
    # The runtime IDs remain checked by tree(). Theme changes must not change
    # controls, layout, enabled states or the selected source note.
    return {key: {name: node.get(name) for name in
            ("name", "bounds", "enabled", "offscreen", "control_type", "patterns",
             "focused", "selected", "selection", "range")}
            for key, node in nodes.items()}


def pixel_count(rgb, width, bounds, color):
    left, top, right, bottom = bounds
    wanted = bytes((color >> 16, (color >> 8) & 255, color & 255))
    return sum(rgb[(y * width + x) * 3:(y * width + x) * 3 + 3] == wanted
               for y in range(top, bottom) for x in range(left, right))


def frame_contract(raw, nodes, page, palette, forced):
    width, height, rgb = png_pixels(raw, SIZE)
    colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
    require(len(colors) >= 8, "appearance frame is blank/flat")
    if not forced:
        return dict(colors=len(colors))
    coverage = {name: pixel_count(rgb, width, (0, 0, width, height), color)
                for name, color in (("background", palette[0]), ("text", palette[1]),
                                    ("highlight", palette[5]))}
    require(coverage["background"] >= width * height // 8 and coverage["text"] >= 250
            and coverage["highlight"] >= 20, "appearance system palette absent from pixels")
    require(rgb[-3:] == bytes((palette[0] >> 16, (palette[0] >> 8) & 255, palette[0] & 255)),
            "appearance client bottom edge is not painted in the system background")
    disabled = {"studio": "studio.pause", "source": "source.action.undo"}.get(page)
    if disabled:
        rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
        x, y, w, h = nodes[disabled]["bounds"]
        bounds = (max(0, int(x - rx)), max(0, int(y - ry)),
                  min(width, int(x - rx + w)), min(height, int(y - ry + h)))
        coverage["disabled"] = pixel_count(rgb, width, bounds, palette[4])
        require(coverage["disabled"] >= 8, "appearance disabled control has no system gray text")
    return dict(colors=len(colors), **coverage)


def origin(root, report, exe, bank, commit):
    """Two explicit real origins; a focused receipt is never a main proof."""
    require(report.get("commit") == commit and report.get("exe_sha256") == digest(Path(exe).read_bytes())
            and report.get("bank_sha256") == digest(Path(bank).read_bytes()),
            "appearance executable/bank identity")
    bound = report.get("main_window_bound")
    require(type(bound) is bool, "appearance main binding must be explicit")
    if bound:
        require(report.get("origin") == "main-window" and "focused_inputs" not in report,
                "appearance mixed proof origins")
        main = parse_json(checked(root, report.get("parent_proof", {})))
        for key in ("commit", "exe_sha256", "bank_sha256"):
            require(main.get(key) == report.get(key), "appearance main proof identity: " + key)
        require(main.get("passed") is True, "appearance parent main proof did not pass")
    else:
        require(report.get("origin") == "focused-inputs" and "parent_proof" not in report,
                "appearance focused origin cannot impersonate a main proof")
        inputs = parse_json(checked(root, report.get("focused_inputs", {})))
        worker = Path(exe).with_name("pianino-profile.exe")
        require(inputs.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
                and report.get("worker_sha256") == digest(worker.read_bytes())
                and all(inputs.get(key) == report.get(key) for key in
                        ("commit", "exe_sha256", "worker_sha256", "bank_sha256")),
                "appearance focused input/executable identities")
        require(all(inputs.get(key) is False for key in ("full_corpus", "user_playlist", "physical_input",
                    "physical_sound", "physical_game", "production_acceptance", "portable_built")),
                "appearance focused input unsupported acceptance claim")
        require(re.fullmatch(r"[0-9a-f]{64}", inputs.get("source_asset_tree_sha256", ""))
                and re.fullmatch(r"[0-9a-f]{64}", inputs.get("loader_sha256", ""))
                and re.fullmatch(r"[0-9a-f]{64}", inputs.get("midi_sha256", "")),
                "appearance focused asset bindings")
        fonts = inputs.get("fonts")
        require(isinstance(fonts, dict) and fonts and len(fonts) <= 64
                and all(isinstance(name, str) and name and not Path(name).is_absolute()
                        and ".." not in Path(name).parts and "\\" not in name and ":" not in name
                        and isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value)
                        for name, value in fonts.items()), "appearance focused font inventory")
    return bound


def verify(path, exe, bank, commit, *, require_main_window=False):
    path = Path(path)
    if path.name != "check.json":
        path /= "check.json"
    root = path.parent
    report = parse_json(path.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "appearance exact source/schema")
    require(report.get("passed") is True and report.get("cleanup_errors") == []
            and all(report.get(key) is False for key in FLAGS)
            and report.get("text_scale_percent") == 100,
            "appearance unsupported acceptance claim")
    main_bound = origin(root, report, exe, bank, commit)
    require(not require_main_window or main_bound, "appearance Portable requires an actual main window proof")
    source = report.get("source_files", [])
    require([row.get("file") for row in source] == list(sources()), "appearance source closure")
    for row in source:
        raw = (ROOT / row["file"]).read_bytes()
        require(len(raw) == row.get("bytes") and digest(raw) == row.get("sha256"),
                "appearance source bytes differ: " + row["file"])
    require(checked(root, report.get("fixture", {})) == fixture_bytes()
            and report.get("fixture_after_sha256") == digest(fixture_bytes()),
            "appearance synthetic source changed")
    require(report.get("appearance_settings_created") is False,
            "appearance system policy unexpectedly wrote preferences")

    owners = report.get("processes", [])
    require([row.get("label") for row in owners] == ["home", "document", "ordinary"]
            and [row.get("ci") for row in owners] == [True, True, False]
            and all(type(row.get("pid")) is int and row["pid"] > 0
                    and type(row.get("hwnd")) is int and row["hwnd"] > 0 for row in owners),
            "appearance owned process coverage")
    require(report.get("clean_exits") == 3 and report.get("process_exits") == [
        dict(label=row["label"], pid=row["pid"], code=0) for row in owners],
        "appearance clean process exits")
    raw = checked(root, report.get("transcript", {}))
    lines = raw.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    commands = report.get("commands", [])
    require(1 <= len(commands) <= 256 and len(replies) == len(commands) + 1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client") == replies[0] and report.get("client_exit") == 0,
            "appearance real cross-process UIA transcript")
    labels, command_owner, bound, bindings = set(), {}, None, []
    for i, row in enumerate(commands, 1):
        require(row.get("ordinal") == i and row.get("label") not in labels
                and row.get("response_bytes") == len(lines[i])
                and row.get("response_sha256") == digest(lines[i])
                and replies[i].get("ok") is True, "appearance UIA reply bytes/ordinal")
        labels.add(row["label"])
        request = row.get("request", {})
        op = request.get("op")
        require(op in ("bind", "snapshot", "invoke", "quit"), "appearance unexpected UIA action")
        if op == "bind":
            require(len(bindings) < len(owners), "appearance extra UIA binding")
            bound = owners[len(bindings)]
            require(request.get("pid") == bound["pid"] and request.get("hwnd") == bound["hwnd"],
                    "appearance UIA binding owner")
            bindings.append(row)
        command_owner[i] = bound
        if op == "snapshot":
            require(bound is not None, "appearance unbound snapshot")
            tree(replies[i]["result"], bound["pid"])
    require(len(bindings) == 3 and commands[-1]["request"]["op"] == "quit",
            "appearance UIA binding/completion coverage")
    actions = [(row["label"], row["request"].get("id")) for row in commands
               if row["request"]["op"] == "invoke"]
    require(actions == [("open_source", "studio.source")], "appearance explicit source route")

    stages, captures = report.get("observations", []), report.get("captures", [])
    require([row.get("step") for row in stages] == list(STEPS)
            and [row.get("file") for row in captures] == [step + ".png" for step in STEPS],
            "appearance surface/palette/frame coverage")
    require(len(stages) == len(captures), "appearance capture count")
    before = report.get("system_before")
    system_colors = system_value(before)
    require(report.get("system_after") == before, "appearance changed actual OS theme")
    actual_palette = system_colors if before["high_contrast"] else NEON
    views, frames, coverage = {}, {}, {}
    for row, capture in zip(stages, captures):
        step = row["step"]
        page, mode = step.split("_")
        owner = owners[0 if page == "home" else 1]
        require(row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"],
                "appearance observation owner")
        command = row.get("command")
        require(type(command) is int and 1 <= command <= len(commands)
                and command_owner[command] == owner
                and commands[command - 1]["request"]["op"] == "snapshot"
                and commands[command - 1]["label"].startswith(step + "_snapshot"),
                "appearance observation/reply binding")
        nodes = tree(replies[command]["result"], owner["pid"])
        geometry(nodes, page)
        require(row.get("system") == before and row.get("app_system") == dict(
                    high_contrast=int(before["high_contrast"]), colors=system_colors),
                "appearance actual system/app colour disagreement")
        wanted = DARK if mode == "dark" else LIGHT if mode == "light" else actual_palette
        fixture_mode = 1 if mode == "dark" else 2 if mode == "light" else 0
        forced = mode in ("dark", "light") or before["high_contrast"]
        require(row.get("palette") == wanted and row.get("mode") == fixture_mode
                and row.get("high_contrast") == int(forced) and row.get("set_result") == 1,
                "appearance applied palette differs")
        values = row.get("values", {})
        require(set(values) == {str(k) for k in METRICS}
                and all(type(v) is int for v in values.values())
                and values["0"] == values["43"] == 0
                and values["30"] == int(page == "source")
                and values["315"] == int(page == "home"),
                "appearance theme action changed transport/page")
        key = page + "_actual"
        views[step] = view_identity(nodes)
        if mode != "actual":
            require(views[step] == views[key] and values == stages[STEPS.index(key)]["values"],
                    "appearance theme changed UIA state/layout or document")
        require((capture.get("width"), capture.get("height")) == SIZE and capture.get("dpi") == 96
                and capture.get("step") == step and capture.get("command") == command
                and capture.get("pid") == owner["pid"] and capture.get("hwnd") == owner["hwnd"]
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes",
                "appearance capture ownership/geometry")
        frame = checked(root, capture)
        frames[step] = frame
        coverage[step] = frame_contract(frame, nodes, page, wanted, forced)
        require(capture.get("colors") == coverage[step]["colors"], "appearance decoded colour count")
        if mode == "restored":
            require(frame == frames[key], "appearance restored actual frame differs")
    refusals = report.get("invalid_mode", [])
    require([row.get("surface") for row in refusals] == list(SURFACES)
            and all(row.get("result") == -1 and row.get("before") == row.get("after")
                    == dict(mode=0, colors=actual_palette) for row in refusals),
            "appearance invalid fixture mode changed the palette")
    ordinary = report.get("ordinary_guard", {})
    require(ordinary.get("pid") == owners[2]["pid"] and ordinary.get("hwnd") == owners[2]["hwnd"]
            and ordinary.get("protocol_result") == ordinary.get("fixture_result") == 0
            and ordinary.get("system_before") == ordinary.get("system_after") == before,
            "appearance fixture escaped the owned CI window")
    ordinary_command = ordinary.get("command")
    require(type(ordinary_command) is int and command_owner.get(ordinary_command) == owners[2]
            and commands[ordinary_command - 1]["request"]["op"] == "snapshot",
            "appearance ordinary window observation missing")
    geometry(tree(replies[ordinary_command]["result"], owners[2]["pid"]), "home")
    return dict(schema=SCHEMA, passed=True, commit=commit, exe_sha256=report["exe_sha256"],
                bank_sha256=report["bank_sha256"], observations=len(stages), commands=len(commands),
                frames=len(frames), clean_exits=3, text_scale_percent=100,
                origin=report["origin"], main_window_bound=main_bound,
                system_high_contrast=before["high_contrast"], pixel_coverage=coverage,
                receipt_sha256=digest(path.read_bytes()))


def negative_controls(path, exe, bank, commit):
    """Mutate only fresh copies of a fully verified artifact.

    Recomputed inventories cannot make the wrong pixels/input/owner pass. No
    record in the original extraction is rewritten, and no PE is executed.
    """
    path = Path(path)
    if path.name != "check.json":
        path /= "check.json"
    verify(path, exe, bank, commit)
    original = parse_json(path.read_bytes())
    bound_input = original["parent_proof"] if original["main_window_bound"] else original["focused_inputs"]
    retained = [bound_input, original["fixture"], original["transcript"],
                *original["captures"]]
    files = {row["file"]: checked(path.parent, row) for row in retained}
    cases = ("wrong_palette_pixels", "changed_synthetic_source", "wrong_snapshot_owner",
             "changed_restored_frame", "ordinary_fixture_accepted", "missing_source_binding", "wrong_origin")
    results = []
    with tempfile.TemporaryDirectory(prefix="pianino-appearance-reader-") as directory:
        root = Path(directory)
        for case in cases:
            folder = root / case
            folder.mkdir()
            for name, raw in files.items():
                (folder / name).write_bytes(raw)
            report = copy.deepcopy(original)
            if case in ("wrong_palette_pixels", "changed_restored_frame"):
                index = 1 if case == "wrong_palette_pixels" else 3
                target = report["captures"][index]
                replacement_index = 2
                if case == "changed_restored_frame" and files["home_light.png"] == files[target["file"]]:
                    replacement_index = 1
                replacement_row = report["captures"][replacement_index]
                replacement = files[replacement_row["file"]]
                (folder / target["file"]).write_bytes(replacement)
                target.update(bytes=len(replacement), sha256=digest(replacement),
                              colors=replacement_row["colors"])
            elif case == "changed_synthetic_source":
                row = report["fixture"]
                replacement = bytearray(files[row["file"]])
                replacement[replacement.index(b"\x90\x3c\x60") + 2] = 95
                replacement = bytes(replacement)
                (folder / row["file"]).write_bytes(replacement)
                row.update(bytes=len(replacement), sha256=digest(replacement))
                report["fixture_after_sha256"] = digest(replacement)
            elif case == "wrong_snapshot_owner":
                command = report["observations"][0]["command"]
                report["observations"][8]["command"] = command
                report["captures"][8]["command"] = command
            elif case == "ordinary_fixture_accepted":
                report["ordinary_guard"]["fixture_result"] = 1
            elif case == "wrong_origin":
                report["main_window_bound"] = not original["main_window_bound"]
            else:
                report["source_files"].pop()
            receipt = folder / "check.json"
            receipt.write_text(json.dumps(report, ensure_ascii=False) + "\n", encoding="utf-8")
            try:
                verify(receipt, exe, bank, commit)
            except ValueError as error:
                results.append(dict(case=case, refused=True, reason=str(error)))
            else:
                raise ValueError("appearance reader accepted negative control: " + case)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("path", "exe", "bank", "commit"):
        parser.add_argument(name)
    parser.add_argument("--negative-controls", action="store_true")
    parser.add_argument("--require-main-window", action="store_true")
    args = parser.parse_args()
    result = verify(args.path, args.exe, args.bank, args.commit,
                    require_main_window=args.require_main_window)
    if args.negative_controls:
        result["negative_controls"] = negative_controls(args.path, args.exe, args.bank, args.commit)
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
