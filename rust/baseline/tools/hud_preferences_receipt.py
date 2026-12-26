"""Independent readback of the ordinary clean-profile G06 HUD editor.

Reads retained source, UIA replies, profile bytes and native popup geometry.
It never starts the application, opens an audio device or modifies a profile.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from desktop_settings_receipt import SOURCE_FILES
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import FLAGS as PERSONAL_FLAGS, ROOT, checked_binary, skill_bytes, source_binding as personal_sources, source_tree

SCHEMA = "pianino.hud-preferences.native.v1"
FLAGS = (*PERSONAL_FLAGS, "transport_started", "legacy_import_used", "user_profile_modified", "full_g06_accepted")
DEFAULT = dict(x=50, y=45, zoom=100, opacity=245, still=False, width=100, height=100,
    ahead=3000, auto=True, all=False)
EDITED = DEFAULT | dict(zoom=105, opacity=235, still=True, width=95, height=105,
    ahead=3250, auto=False, all=True)
SAVED = b"PNDESK4\0" + bytes([50,45,105,235,1,65,0,0,0,95,105,178,12,0,1])
WRITER = b"owned G06 competing writer fixture\n"
METRICS = (0, 43, 70, 286, 710, 711, 712, 713, 714, 715, 716, 717, 718, 719,
    724, 970, 971, 972, 973, 974, 975, 976, 977, 981)
NUMERIC = ("left", "right", "up", "down", "zoom-out", "zoom-in", "opacity-down", "opacity-up",
    "width-down", "width-up", "height-down", "height-up", "ahead-down", "ahead-up")
BUTTONS = (*NUMERIC, "legacy-import", "reset-position", "cancel", "save")
TOGGLES = ("auto-show", "all-keys", "motion")
STEPS = ("home", "library", "studio", "cancel-controls-ready", "cancel-editor-ready", "cancel-draft",
    "cancelled", "save-controls-ready", "save-editor-ready", "save-draft", "writer-refused", "saved",
    "restart-home", "restart-library", "restart-studio", "restart-controls-ready", "restart-editor-ready",
    "restart-cancelled", "shown", "hidden")
EDITORS = ("cancel-editor-ready", "cancel-draft", "save-editor-ready", "save-draft", "writer-refused", "restart-editor-ready")
CHANGED = ("cancel-draft", "save-draft", "writer-refused", "saved", "restart-home", "restart-library",
    "restart-studio", "restart-controls-ready", "restart-editor-ready", "restart-cancelled", "shown", "hidden")
CAPTURES = {"hud-clean-880x520.png": "cancel-editor-ready", "hud-restarted-880x520.png": "restart-editor-ready"}
PROFILE_STAGES = ("clean", "draft", "cancelled", "before-save", "writer-refused", "saved", "restarted", "restart-cancelled")
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
    "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json", "library-before.pnlib",
    "library-after.pnlib", "blocked-writer.bin", "saved.settings", "restarted.settings", "restart-cancelled.settings")
EXTRA_SOURCES = (*SOURCE_FILES, *("rust/baseline/tools/"+name for name in (
    "hud_preferences_window.py", "hud_preferences_receipt.py", "test_hud_preferences_receipt.py",
    "accessibility_receipt.py", "appearance_receipt.py", "midi_output_receipt.py", "attempt_review_window.py")),
    "rust/crates/neon/src/layer.rs", "rust/crates/neon/src/win/game/acapella.rs",
    "rust/crates/neon/src/win/game/acapella/picker.rs")


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = personal_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name not in known:
            raw = (ROOT/name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit+":"+name], cwd=ROOT),
                    "uncommitted G06 source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def button(nodes, identity):
    row = nodes.get(identity, {})
    require(row.get("control_type") == 50000 and row.get("enabled") is True
            and row.get("offscreen") is False and row.get("focusable") is True
            and 10000 in row.get("patterns", []), "G06 available button: " + identity)


def help_text(value):
    return (f"Горизонталь {value['x']}%, вертикаль {value['y']}%, масштаб {value['zoom']}%, "
        f"непрозрачность {(100*value['opacity']+127)//255}%. Ширина {value['width']}%, "
        f"высота {value['height']}% от стандартного размера; вперёд {value['ahead']/1000:.2f} с. "
        "Размер ограничен доступной областью экрана.")


def hud_surface(nodes, value, error=False):
    for name in BUTTONS:
        button(nodes, "hud."+name)
    for name in NUMERIC:
        require(nodes["hud."+name].get("help") == help_text(value), "G06 accessible HUD values: " + name)
    for name, enabled in (("auto-show", value["auto"]), ("all-keys", value["all"]), ("motion", not value["still"])):
        row = nodes.get("hud."+name, {})
        require(row.get("control_type") == 50002 and row.get("enabled") is True and row.get("offscreen") is False
                and row.get("focusable") is True and 10015 in row.get("patterns", [])
                and row.get("toggle") == int(enabled), "G06 accessible checkbox: " + name)
    names = ["hud."+name for name in (*BUTTONS, *TOGGLES)]
    for index, name in enumerate(names):
        x, y, w, h = nodes[name]["bounds"]
        require(w >= 22 and h >= 20, "G06 control target is too small")
        for other in names[index+1:]:
            a, b, c, d = nodes[other]["bounds"]
            require(x+w <= a or a+c <= x or y+h <= b or b+d <= y, "G06 HUD controls overlap")
    status = nodes.get("screen.status", {}).get("name", "")
    require(isinstance(status, str) and status and ("черновик" in status if not error else "занят" in status),
            "G06 draft/save failure is not available to accessibility")


def popup_bounds(viewport, value):
    x, y, w, h = viewport
    require(all(type(v) is int for v in viewport) and w >= 360 and h >= 160, "G06 usable viewport")
    width = min(max(352, min(2048, 864*value["zoom"]//100)), w-8, (h-8)*864//389)
    height = (width*389+432)//864
    width = min(max(min(352, width), min(2048, width*value["width"]//100)), w-8)
    height = min(max(min(156, height), min(1024, height*value["height"]//100)), h-8)
    return [x+4+(w-width-8)*value["x"]//100, y+4+(h-height-8)*value["y"]//100, width, height]


def popup_contract(row, value, visible):
    popup = row.get("popup")
    if not visible:
        require(popup is None, "G06 opened a HUD without an explicit visible state")
        return
    require(isinstance(popup, dict) and popup.get("pid") == row.get("pid")
            and popup.get("owner") == row.get("hwnd") and type(popup.get("hwnd")) is int
            and popup["hwnd"] > 0 and popup["hwnd"] != row["hwnd"] and popup.get("dpi") == 96
            and popup.get("bounds") == popup_bounds(row["viewport"], value), "G06 actual owned HUD rectangle")


def stale(reply):
    require(reply.get("ok") is False and reply.get("error") == "System.Windows.Automation.ElementNotAvailableException"
            and reply.get("hresult") == -2147220991, "G06 cancelled Save provider remained actionable")


def actions():
    result = [("hud-clean-bind", "bind", None), ("open-library", "invoke", "home.music"),
        ("open-song", "invoke", "library.song.43"), ("cancel-controls", "invoke", "workspace.controls"),
        ("cancel-editor", "invoke", "studio.hud-settings"), ("keep-cancel-save", "keep", "hud.save")]
    for prefix, keyboard in (("cancel-", False), ("save-", True)):
        if keyboard:
            result.extend([("save-controls", "invoke", "workspace.controls"), ("save-editor", "invoke", "studio.hud-settings")])
            result.append((prefix+"focus-width", "focus", "hud.width-down"))
        else:
            result.append((prefix+"width", "invoke", "hud.width-down"))
        result.extend((prefix+name, "invoke", "hud."+identity) for name, identity in (
            ("height", "height-up"), ("ahead", "ahead-up"), ("right", "right"), ("down", "down"),
            ("zoom", "zoom-in"), ("opacity", "opacity-down")))
        result.extend((prefix+name, "toggle", "hud."+identity) for name, identity in (
            ("auto", "auto-show"), ("all", "all-keys"), ("motion", "motion")))
        result.append((prefix+"reset", "invoke", "hud.reset-position"))
        if not keyboard:
            result.extend([("cancel-draft", "invoke", "hud.cancel"), ("stale-cancel-save", "retained-invoke", None)])
    result.extend([("blocked-save", "invoke", "hud.save"), ("explicit-save", "invoke", "hud.save"),
        ("hud-restart-bind", "bind", None), ("restart-open-library", "invoke", "home.music"),
        ("restart-open-song", "invoke", "library.song.43"), ("restart-controls", "invoke", "workspace.controls"),
        ("restart-editor", "invoke", "studio.hud-settings"), ("restart-cancel", "invoke", "hud.cancel"),
        ("explicit-show", "toggle", "studio.hud"), ("explicit-hide", "toggle", "studio.hud"), ("client_quit", "quit", None)])
    return result


def command_contract(commands):
    actual = [(row.get("label"), row.get("request", {}).get("op"), row.get("request", {}).get("id"))
        for row in commands if row.get("request", {}).get("op") != "snapshot"]
    require(actual == actions(), "G06 exact ordinary action sequence")


def profile_contract(checks):
    require([row.get("step") for row in checks] == list(PROFILE_STAGES), "G06 profile check inventory")
    for row in checks:
        saved = row["step"] in ("saved", "restarted", "restart-cancelled")
        blocked = row["step"] == "writer-refused"
        require(row.get("exists") is saved and row.get("stage_exists") is blocked, "G06 explicit profile publication timing")
        require((row.get("bytes"), row.get("sha256")) == ((len(SAVED), digest(SAVED)) if saved else (None, None)),
                "G06 exact saved HUD/audio preferences")
        require(row.get("stage_sha256") == (digest(WRITER) if blocked else None), "G06 competing writer preservation")


def verify(folder, commit):
    root = Path(folder)
    report = parse_json((root/"check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("execution_completed") is True and report.get("cleanup_errors") == [] and "failure" not in report
            and report.get("clean_exits") == 2 and all(report.get(key) is False for key in FLAGS)
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 180000,
            "G06 execution, deadline or acceptance scope")
    require(report.get("source_files") == source_binding(commit), "G06 exact source binding")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "G06 retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["library-before.pnlib"] == files["library-after.pnlib"], "G06 changed source, skill or music library")
    require(all(files[name] == SAVED for name in ("saved.settings", "restarted.settings", "restart-cancelled.settings"))
            and files["blocked-writer.bin"] == WRITER, "G06 saved preference/writer bytes")
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "G06 executable/input binding")
    checked_binary(root.parent/"bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent/"bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners = report.get("processes", [])
    require(len(owners) == 2 and [row.get("label") for row in owners] == ["hud-clean", "hud-restart"]
            and len({row.get("pid") for row in owners}) == 2
            and report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in owners],
            "G06 owned process/restart exits")
    attempts = report.get("launch_attempts", [])
    require(len(attempts) == 2, "G06 startup attempt count")
    for owner, attempt in zip(owners, attempts):
        args = owner.get("args", [])
        profile = PureWindowsPath(attempt.get("desktop_profile", ""))
        require(len(args) == 6 and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
                and PureWindowsPath(args[0]).name == "pianino-neon.exe"
                and all(attempt.get(key) == owner[key] for key in ("label", "pid", "args"))
                and profile.is_absolute() and profile.parts[-6:] == ("work", "profile", "Local", "PianinoStudio", "NeonPreview", "desktop-settings.v1")
                and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "G06 ordinary isolated launch")
        for stream in ("stdout", "stderr"):
            name = owner["label"]+"-"+stream+".log"
            require(attempt.get(stream) == name and (root/name).is_file() and (root/name).stat().st_size <= 4*1024*1024,
                    "G06 bounded startup log")
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies, commands = [parse_json(line) for line in raw], report["commands"]
    command_contract(commands)
    require(len(replies) == len(commands)+1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "G06 actual UIA transcript")
    snapshots, performed, labels, current, retained = {}, {}, set(), None, False
    for ordinal, (command, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label, request = command["label"], command["request"]
        require(command["ordinal"] == ordinal and label not in labels and command["response_bytes"] == len(line)
                and command["response_sha256"] == digest(line), "G06 original UIA response bytes")
        labels.add(label)
        op = request["op"]
        if op == "snapshot" and reply.get("ok") is False:
            stale(reply)
            continue
        if op == "retained-invoke":
            require(retained and label == "stale-cancel-save" and request.get("key") == "cancel-save",
                    "G06 stale Save lacks actual retained provider")
            stale(reply)
            performed[label] = ordinal
            continue
        require(reply.get("ok") is True, "G06 native operation failed")
        result = reply.get("result")
        if op == "bind":
            current = next((row for row in owners if row["pid"] == request.get("pid") and row["hwnd"] == request.get("hwnd")), None)
            require(current is not None and result.get("process_id") == current["pid"]
                    and result.get("native_window_handle") == current["hwnd"] and result.get("automation_id") == "pianino.studio",
                    "G06 bound another native owner")
        elif op == "snapshot":
            require(current is not None, "G06 snapshot before binding")
            nodes = tree(result, current["pid"])
            require(nodes["pianino.studio"]["native_window_handle"] == current["hwnd"], "G06 snapshot HWND changed")
            snapshots[ordinal] = (nodes, current)
        elif op == "keep":
            require(not retained and current == owners[0] and request.get("key") == "cancel-save"
                    and result.get("automation_id") == "hud.save" and result.get("process_id") == current["pid"]
                    and result.get("retained_invoke") is True, "G06 retained another Save provider")
            retained = True
        else:
            require(op in ("invoke", "toggle", "focus", "quit") and current is not None and result is True,
                    "G06 unexpected native action result")
        if op != "snapshot":
            performed[label] = ordinal
    observations = report["observations"]
    require([row.get("step") for row in observations] == list(STEPS), "G06 observed state inventory/order")
    rows = {row["step"]: row for row in observations}
    for row in observations:
        require(row["command"] in snapshots, "G06 observation lacks original snapshot")
        nodes, owner = snapshots[row["command"]]
        step, values = row["step"], row.get("values", {})
        choice = EDITED if step in CHANGED else DEFAULT
        editing, visible = step in EDITORS, step in EDITORS or step == "shown"
        require(all(row.get(key) == owner[key] for key in ("pid", "hwnd")) and row.get("process") == owner["label"]
                and row.get("kind") == "studio" and row.get("size") == [880,520]
                and row.get("phase") in ("Ready", "Stopped") and row.get("game_open") == 0
                and set(values) == {str(key) for key in METRICS} and all(type(v) is int for v in values.values()),
                "G06 observed owner/state/metric shape")
        expected = {0:0, 43:0, 710:int(editing), 711:int(step == "shown"), 712:choice["x"], 713:choice["y"],
            714:choice["zoom"], 715:choice["opacity"], 716:int(choice["still"]), 717:65, 718:0, 719:int(step == "writer-refused"),
            724:0, 970:0, 971:int(choice["auto"]), 972:int(choice["all"]), 973:int(visible),
            974:choice["ahead"]*44100//1000, 977:0, 981:0}
        require(all(values[str(key)] == value for key, value in expected.items()), "G06 exact observed preference values: " + step)
        geometry(nodes, row["size"])
        popup_contract(row, choice, visible)
        if editing:
            hud_surface(nodes, choice, step == "writer-refused")
        else:
            require("hud.save" not in nodes, "G06 editor remained active")
        if choice["all"]:
            require(values["975"] == 36 and values["976"] == 96, "G06 complete 61-key range")
        if step not in ("home", "library", "restart-home", "restart-library"):
            require(values["286"] == 43 and values["70"] == 9 and row.get("project_sha256") == digest(fixture_bytes())
                    and row.get("document_metrics") == {"18":0,"19":0}, "G06 changed the opened source")
    profile_contract(report.get("profile_checks", []))
    for row in report["profile_checks"]:
        expected = 0 if row["step"] == "clean" else rows[{"draft":"cancel-draft", "before-save":"save-draft",
            "restarted":"restart-studio"}.get(row["step"], row["step"])]["command"]
        require(row.get("command") == expected, "G06 profile check is detached from its observation")
    for before, action, after in (("cancel-draft", "cancel-draft", "cancelled"),
            ("save-draft", "blocked-save", "writer-refused"), ("writer-refused", "explicit-save", "saved"),
            ("restart-editor-ready", "restart-cancel", "restart-cancelled"),
            ("restart-cancelled", "explicit-show", "shown"), ("shown", "explicit-hide", "hidden")):
        require(rows[before]["command"] < performed[action] < rows[after]["command"], "G06 ordinary event order")
    keys = report.get("owned_keys", [])
    require(keys == [dict(step="save-width-enter", key=13, message="WM_KEYDOWN/WM_KEYUP", keydown_lparam=1,
        keyup_lparam=1 | (1 << 30) | (1 << 31), pid=owners[0]["pid"], hwnd=owners[0]["hwnd"],
        command=performed["save-focus-width"], physical=False)], "G06 actual owned keyboard activation")
    captures = report.get("captures", [])
    require(len(captures) == len(CAPTURES) and {row.get("file") for row in captures} == set(CAPTURES), "G06 capture inventory")
    for row in captures:
        state = rows[CAPTURES[row["file"]]]
        require(row.get("step") == state["step"] and row.get("command") == state["command"]
                and row.get("pid") == state["pid"] and row.get("capture_hwnd") == row.get("hwnd") == state["hwnd"]
                and row.get("width") == 880 and row.get("height") == 520 and row.get("dpi") == 96, "G06 capture owner/state")
        width, height, pixels = png_pixels(checked(root, row), (880,520))
        require((width,height) == (880,520) and len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8,
                "G06 blank or wrong-sized native PNG")
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"],
        clean_profile_complete_hud_editor=True, cancel_writes_nothing=True,
        competing_writer_preserved=True, explicit_save_and_restart=True,
        owned_popup_geometry_and_keyboard_verified=True, source_and_audio_preferences_preserved=True,
        captures=2, clean_exits=2, physical_input=False, physical_sound=False,
        transport_started=False, legacy_import_used=False, full_g06_accepted=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    encoded = json.dumps(verify(args.folder, args.commit), ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded, end="")


if __name__ == "__main__":
    main()
