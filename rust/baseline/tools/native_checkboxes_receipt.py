"""Read back native BUTTON semantics and exact Neon checkbox pixels.

Real OS UIA/keyboard evidence and exact regions of native panel captures are
separate from four font-scaled GDI renderings; these do not claim a change to
the runner's monitor DPI or OS contrast.
"""
from hashlib import sha256
import json
from pathlib import Path
import re

from browser_receipt import png_pixels, require
from keyboard_timing_settings_receipt import SOURCE_FILES as TIMING_SOURCES
from midi_import_settings_receipt import owned_pointer_contract
from accessibility_receipt import parse_json

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.native-checkboxes.v1"
SUBDIR = "native-checkboxes"
RECEIPT = "native-checkboxes-check.json"
SCALES = (96, 120, 144, 192)
STATES = ("unchecked", "checked", "pressed", "focused", "disabled")
SOURCE_FILES = tuple(dict.fromkeys((*TIMING_SOURCES,
    "rust/crates/neon/src/win/native_checkboxes.rs",
    "rust/crates/neon/src/win/native_checkboxes/tests.rs",
    "rust/crates/neon/src/win/preparation_settings/theme.rs",
    "rust/crates/neon/src/win/recognition/theme.rs",
    "rust/baseline/tools/accessibility_client.cs",
    "rust/baseline/tools/accessibility_client.ps1",
    "rust/baseline/tools/accessibility_window.py",
    "rust/baseline/tools/accessibility_receipt.py",
    "rust/baseline/tools/native_checkboxes_window.py",
    "rust/baseline/tools/native_checkboxes_receipt.py",
    "rust/baseline/tools/test_native_checkboxes_receipt.py",
)))
POINTER_SEQUENCE = (
    (1, "shortcuts"), (1, "keyboard-timing"),
    (1, "keyboard-timing"), (1, "keyboard-timing"),
)
POINTER_POINTS = {"shortcuts": "studio.controls", "keyboard-timing": [415, 401]}


def pointer_contract(rows, processes, root=None):
    return owned_pointer_contract(rows, processes, POINTER_SEQUENCE, POINTER_POINTS, root, SCHEMA)


EXPECTED = (
    ("initial", True, 1, "1001"),
    ("uia_off", True, 0, "1001"),
    ("space_on", True, 1, "1001"),
    ("tab_skips_disabled", True, 1, "1013"),
    ("uia_manual", True, 0, "1001"),
    ("tab_manual", True, 0, "1002"),
    ("corrupt", False, 0, "1012"),
    ("disabled_refused", False, 0, None),
    ("disabled_focus_restored", False, 0, "1012"),
    ("reopened", True, 1, "1001"),
)
PANEL_FRAMES = ("native-checkbox-focused.png", "native-checkbox-unchecked.png",
                "native-checkbox-disabled.png")
CONTROL_FRAMES = ("native-checkbox-control-checked", "native-checkbox-control-unchecked",
                  "native-checkbox-control-disabled")
CONTROL_BOUNDS = (20, 318, 720, 28)
CONTROL_CAPTURE = "PrintWindow/owned panel; exact native BUTTON RGB region"
CONTROL_PIXEL_ORIGIN = "Lossless parent PNG RGB to BGRA; alpha=0"


def checked(root, item, maximum=4 * 1024 * 1024):
    require(type(item) is dict and type(item.get("file")) is str,
            "missing checkbox file identity")
    name = item["file"]
    require(Path(name).name == name and not name.startswith("."), "unsafe checkbox file path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= maximum,
            "missing or excessive checkbox evidence: " + name)
    data = path.read_bytes()
    require(sha256(data).hexdigest() == item.get("sha256"), "checkbox file digest differs: " + name)
    if "bytes" in item:
        require(item["bytes"] == len(data), "checkbox file size differs")
    return data


def rgb_bytes(raw):
    result = bytearray(len(raw) // 4 * 3)
    result[0::3], result[1::3], result[2::3] = raw[2::4], raw[1::4], raw[0::4]
    return result


def bgra_bytes(rgb):
    require(len(rgb) % 3 == 0, "checkbox RGB byte count differs")
    # A lossless diagnostic conversion of the retained native parent pixels,
    # not an independent child-HWND print. PNG has no alpha; use explicit zero.
    result = bytearray(len(rgb) // 3 * 4)
    result[0::4], result[1::4], result[2::4] = rgb[2::3], rgb[1::3], rgb[0::3]
    return bytes(result)


def checkbox_pixels(raw, width, height, start):
    require(len(raw) == width * height * 4, "checkbox raw length differs")
    margin = max(2, height // 6)
    require(0 <= start < width - margin and margin * 2 < height,
            "checkbox caption region is empty")
    background = ink = 0
    # Ignore the glyph and outer focus border. A black, background-only or
    # glyph-only capture must not pass as a visible caption.
    for y in range(margin, height - margin):
        for x in range(start, width - margin):
            pixel = raw[(y * width + x) * 4:(y * width + x) * 4 + 3]
            background += pixel == b"\x14\x09\x08"
            ink += max(pixel) > 0x60
    area = (height - margin * 2) * (width - margin - start)
    require(background > area // 2, "checkbox capture has no Neon caption background")
    require(ink > 30, "checkbox caption is blank")


def panel_region(rgb, width, height, bounds):
    require(len(rgb) == width * height * 3 and len(bounds) == 4
            and all(type(value) is int for value in bounds), "checkbox panel crop is malformed")
    x, y, w, h = bounds
    require(0 <= x < x + w <= width and 0 <= y < y + h <= height,
            "checkbox panel crop escapes its native parent")
    return b"".join(rgb[((y + row) * width + x) * 3:((y + row) * width + x + w) * 3]
                    for row in range(h))


def flat_disabled(raw, width, height, start):
    checkbox_pixels(raw, width, height, start)
    # MUTED = 0xa7afd0, BG = 0x080914. A classic white embossed shadow
    # exceeds these component bounds; a single muted text pass never does.
    maxima = (0xD0, 0xAF, 0xA7)
    for y in range(height):
        for x in range(start, width):
            pixel = raw[(y * width + x) * 4:(y * width + x) * 4 + 3]
            require(all(a <= b for a, b in zip(pixel, maxima)),
                    "disabled checkbox caption has bright/embossed pixels")


def verify(path, exe, commit):
    path = Path(path)
    receipt = path if path.name == RECEIPT else path / SUBDIR / RECEIPT
    root = receipt.parent
    require(receipt.is_file() and receipt.stat().st_size < 1024 * 1024,
            "native checkbox receipt missing or excessive")
    report = parse_json(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "checkbox source identity differs")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(),
            "checkbox EXE differs")
    main = parse_json((root.parent / "window-check.json").read_bytes())
    require(all(report.get(key) == main.get(key) for key in
                ("commit", "exe_sha256", "bank_sha256", "midi_sha256")), "checkbox/main build differs")
    require(report.get("passed") is True and report.get("clean_exits") == 1
            and report.get("client_exit") == 0, "checkbox native execution incomplete")
    require(all(report.get(key) is False for key in
                ("physical_input", "physical_sound", "physical_game", "narrator_manual",
                 "os_high_contrast_changed", "monitor_dpi_changed")), "checkbox proof overclaims scope")
    processes = report.get("processes", [])
    require(len(processes) == 1 and type(processes[0]) is int and processes[0] > 0
            and report.get("process_exits") == [dict(pid=processes[0], code=0)], "checkbox process differs")
    pointers = pointer_contract(report.get("pointers"), processes, root)
    sources = report.get("source_files", [])
    require([row.get("file") for row in sources] == list(SOURCE_FILES), "checkbox source closure differs")
    for row in sources:
        data = (ROOT / row["file"]).read_bytes()
        require(sha256(data).hexdigest() == row.get("sha256"), "checkbox source changed: " + row["file"])
    transcript = checked(root, report.get("transcript"), 1024 * 1024).splitlines(keepends=True)
    commands = report.get("commands", [])
    require(1 < len(commands) < 128 and len(transcript) == len(commands) + 1,
            "checkbox UIA transcript incomplete")
    require(parse_json(transcript[0]) == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "checkbox client is not the real MTA UIA client")
    responses = {}
    for index, (command, raw) in enumerate(zip(commands, transcript[1:]), 1):
        require(command.get("ordinal") == index and command.get("response_bytes") == len(raw)
                and command.get("response_sha256") == sha256(raw).hexdigest(), "checkbox UIA response differs")
        require(command.get("label") not in responses, "duplicate checkbox UIA label")
        responses[command["label"]] = parse_json(raw)
    rows = report.get("observations", [])
    require(len(rows) == len(EXPECTED), "checkbox observation inventory differs")
    for row, (step, enabled, state, focus) in zip(rows, EXPECTED):
        require(row.get("step") == step and row.get("enabled") is enabled
                and row.get("check") == state and row.get("style") & 0xF == 3,
                "native BUTTON check/style differs: " + step)
        protected = sha256(b"future keyboard timing schema").hexdigest() if step in (
            "corrupt", "disabled_refused", "disabled_focus_restored") else None
        require(row.get("profile_sha256") == protected, "native checkbox route changed protected settings: " + step)
        require(row.get("frame") == row.get("audition") == 0
                and row.get("source_sha256") == report["midi_sha256"], "checkbox changed playback/source")
        checkbox = responses[step + "_checkbox"]
        require(checkbox.get("ok") is True, "checkbox UIA node unavailable")
        node = checkbox["result"]
        require(node.get("automation_id") == "1001" and node.get("control_type") == 50002
                and node.get("name") == "Подбирать интервалы автоматически"
                and node.get("process_id") == processes[0] and node.get("framework") == "Win32"
                and node.get("enabled") is enabled and node.get("toggle") == state
                and 10015 in node.get("patterns", []), "native system Toggle semantics differ: " + step)
        focused = responses[step + "_focus"]
        # Rejected native Toggle can retain Cancel focus or move it to the
        # disabled target. Both are observed before explicit focus restoration;
        # neither relaxes enabled/check/profile or the Windows exception.
        allowed_focus = ("1001", "1012") if focus is None else (focus,)
        require(focused.get("ok") is True and row.get("focus_id") in allowed_focus
                and focused["result"].get("automation_id") == row["focus_id"]
                and focused["result"].get("process_id") == processes[0]
                and focused["result"].get("framework") == "Win32"
                and focused["result"].get("focused") is True, "native keyboard focus differs: " + step)
    refusal = responses.get("disabled_toggle", {})
    require(refusal.get("ok") is False
            and refusal.get("error") == "System.Windows.Automation.ElementNotEnabledException",
            "disabled Toggle was not refused by Windows")
    restoration = responses.get("restore_cancel_after_refusal", {})
    require(restoration.get("ok") is True and restoration.get("result") is True,
            "native Cancel focus was not explicitly restored")
    labels = [command["label"] for command in commands]
    refusal_at = labels.index("disabled_toggle")
    require(labels[refusal_at:refusal_at + 6] == ["disabled_toggle", "disabled_refused_checkbox",
            "disabled_refused_focus", "restore_cancel_after_refusal", "disabled_focus_restored_checkbox",
            "disabled_focus_restored_focus"], "native refusal was not observed before focus restoration")
    for position, operation, identity in ((refusal_at, "toggle", "1001"), (refusal_at + 3, "focus", "1012")):
        require(commands[position].get("request") == dict(op=operation, id=identity, text="", number=0),
                "native disabled Toggle/focus operation differs")
    require(report.get("keyboard") == [dict(step="space_on", key=32, id=1001),
            dict(step="tab_skips_disabled", key=9, id=1001), dict(step="tab_manual", key=9, id=1001)],
            "native queued keyboard route differs")
    require(report.get("corrupt_preserved") is True and report.get("settings_unwritten") is True,
            "checkbox proof modified settings")
    panels = report.get("captures", [])
    require([row.get("file") for row in panels] == list(PANEL_FRAMES), "checkbox panel captures differ")
    panel_pixels = {}
    for row in panels:
        _, _, panel_pixels[row["file"]] = png_pixels(checked(root, row), frame_size=(760, 600))
        require(row.get("geometry", {}).get("dpi") == 96
                and row["geometry"].get("overlaps") == 0, "checkbox panel geometry differs")
    controls = report.get("control_captures", [])
    require([row.get("name") for row in controls] == list(CONTROL_FRAMES), "checkbox control captures differ")
    control_pixels = []
    for row, panel in zip(controls, panels):
        raw = checked(root, row.get("raw"))
        require(row.get("size") == [720, 28] and row.get("dpi") == 96
                and row.get("capture") == CONTROL_CAPTURE and row.get("pixel_origin") == CONTROL_PIXEL_ORIGIN
                and row.get("capture_flags") == panel.get("capture_flags")
                and row.get("capture_flags") in (1, 3) and row.get("process_id") == processes[0]
                and row.get("control_id") == 1001 and row.get("bounds") == list(CONTROL_BOUNDS)
                and row.get("panel_file") == panel["file"] and row.get("panel_sha256") == panel["sha256"],
                "checkbox control capture origin differs")
        _, _, rgb = png_pixels(checked(root, row.get("png")), frame_size=(720, 28))
        require(rgb == rgb_bytes(raw), "checkbox PNG differs from native bytes")
        checkbox_pixels(raw, 720, 28, 40)
        region = panel_region(panel_pixels[panel["file"]], 760, 600, CONTROL_BOUNDS)
        require(rgb == region and raw == bgra_bytes(region),
                "checkbox region differs from the exact parent RGB conversion")
        control_pixels.append(bytes(rgb))
        if row["name"].endswith("disabled"):
            flat_disabled(raw, 720, 28, 40)
    require(len(set(control_pixels)) == len(CONTROL_FRAMES), "native checkbox states have identical pixels")
    scales = report.get("render_scales", [])
    require([row.get("font_scale") for row in scales] == list(SCALES), "checkbox font scale coverage differs")
    for row, scale in zip(scales, SCALES):
        width, height = 440 * scale // 96, 28 * scale // 96
        require(row.get("monitor_dpi_changed") is False and row.get("size") == [width, height]
                and [part.get("state") for part in row.get("frames", [])] == list(STATES),
                "checkbox scale mislabeled")
        raw = [checked(root, part) for part in row["frames"]]
        require(all(len(data) == width * height * 4 for data in raw)
                and len(set(raw)) == len(STATES), "checkbox states have blank or identical rasters")
        for data in raw:
            checkbox_pixels(data, width, height, 40 * scale // 96)
        flat_disabled(raw[-1], width, height, 40 * scale // 96)
        _, _, sheet = png_pixels(checked(root, row.get("sheet")), frame_size=(width, height * 5))
        require(sheet == rgb_bytes(b"".join(raw)), "checkbox scale sheet changes native pixels")
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"], passed=True,
        observations=len(EXPECTED), uia_commands=len(commands), disabled_refusals=1,
        disabled_refusal_focus=responses["disabled_refused_focus"]["result"]["automation_id"],
        focus_restored_after_refusal=True,
        keyboard_routes=3, panel_captures=len(PANEL_FRAMES), control_captures=len(CONTROL_FRAMES),
        control_panel_matches=len(CONTROL_FRAMES), distinct_control_states=len(CONTROL_FRAMES),
        control_capture_source="owned_panel_rgb_region",
        font_scale_frames=len(SCALES) * len(STATES), source_files=len(SOURCE_FILES),
        pointers=pointers, clean_exits=1, receipt_sha256=sha256(receipt.read_bytes()).hexdigest())


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument("path")
    parser.add_argument("exe")
    parser.add_argument("commit")
    args = parser.parse_args()
    print(json.dumps(verify(args.path, args.exe, args.commit), ensure_ascii=False, sort_keys=True))
