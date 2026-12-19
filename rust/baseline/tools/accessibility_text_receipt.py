"""Independent, bounded readback of the native TextPattern route. No PE runs."""
from hashlib import sha256
import argparse
import json
import math
from pathlib import Path
import re
import struct
import sys
import tempfile

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels

ROOT = Path(__file__).resolve().parents[3]
SUBDIR = "accessibility-text"
SCHEMA = "pianino.accessibility-text.native.v1"
DIAGNOSTIC_SCHEMA = "pianino.accessibility-text.diagnostic.v1"
TEXT_API = "IUIAutomationTextPattern/IUIAutomationTextRange"
EVENT_OBSERVER = "System.Windows.Automation"
CLIENT = dict(ready=True, apartment="MTA", api=TEXT_API, event_observer=EVENT_OBSERVER)
RAW = "; Проверка Я😀e\u0301 ЁЖ ёж\r\n[t u]\n" + "".join(
    f"; Строка {i:02d}: " + "яйца abc " * 7 + "\r\n" for i in range(32)) + "[a"
FRAMES = ("text-initial.png", "text-selected.png", "text-scrolled.png", "text-restored-wide.png")
METRICS = (0, 43, 160, 162, 163, 165, 167, 168, 169, 171, 172, 173, 174, 175)
STEPS = ("initial", "keyboard_tab", "search_escape", "selected_emoji", "disabled", "scrolled_tail", "caret_end",
         "edited", "undo_restored", "wide", "closed")
STALE_METHODS = ("clone", "compare", "compare_endpoints", "expand", "find_attribute", "find_text", "attribute",
                 "rectangles", "enclosing", "text", "move", "move_endpoint", "move_by_range", "select",
                 "add", "remove", "scroll", "children")
COMMANDS = ("bind", "text_bind", "focus_initial", "initial", "watch", "keyboard_tab", "tab_tree", "focus_search", "search_escape", "focus_again",
    "document", "emoji", "surrogate_short", "surrogate_pair", "clone", "clone_equal", "collapse_clone", "clone_different",
    "combining", "combining_character", "backwards_case", "move_character", "endpoint_character", "point_emoji",
    "single_add_refused", "select_emoji", "selected_emoji", "disabled", "disabled_select", "disabled_scroll", "focus_enabled",
    "tail", "scroll_tail", "scrolled_tail", "collapse_tail", "select_caret", "caret_end", "edited", "stale_after_edit",
    "undo", "undo_restored", "stale_after_undo", "restored_document", "scroll_restored", "wide", "resize_retained",
    "events", "focus_back", "closed", "stale_after_close", "client_quit")
SOURCE_FILES = (
    *("rust/crates/neon/src/" + name for name in (
        "main.rs", "win.rs", "canvas.rs", "accessibility.rs", "accessibility/text.rs", "notes.rs",
        "notes/pad.rs", "notes/pad/accessibility.rs", "notes/pad/navigation.rs", "notes/pad/grapheme.rs",
        "notes/pad/unicode.rs", "notes/pad/syntax.rs", "notes/pad/tests.rs", "notes/writing.rs",
        "notes/writing/composition.rs", "notes/writing/recovery.rs", "text_commands.rs",
        "canvas/accessibility.rs", "canvas/source.rs", "canvas/source/notation.rs", "win/writing.rs",
        "win/source.rs", "win/document.rs", "win/versions.rs", "win/ime.rs", "win/accessibility.rs",
        "win/accessibility/scene.rs", "win/accessibility/actions.rs", "win/accessibility/ffi.rs",
        "win/accessibility/provider.rs", "win/accessibility/provider/text.rs")),
    "rust/crates/midi/src/project_file.rs", "rust/crates/midi/src/project_file/writing.rs",
    *("rust/baseline/tools/" + name for name in (
        "accessibility_text_window.py", "accessibility_text_receipt.py", "accessibility_text_client.cs",
        "accessibility_text_client.ps1", "accessibility_window.py", "accessibility_receipt.py",
        "accessibility_fixture.py", "accessibility_client.cs", "accessibility_client.ps1",
        "desktop_settings_window.py", "desktop_settings_receipt.py", "browser_window.py", "browser_receipt.py")),
    ".github/scripts/rust_candidate_receipt.py", "rust/fixtures/neon-etude.mid",
)


def units(text):
    return len(text.encode("utf-16-le")) // 2


def fixture():
    text = RAW.encode()
    body = b"PNPROJ06TEXT" + struct.pack("<4I", 1, 0, 0, len(text)) + bytes(32)
    body += struct.pack("<3I", 0, 0, 0) + text
    return body + sha256(body).digest()


def _file(root, row):
    name = row.get("file")
    require(isinstance(name, str) and Path(name).name == name and len(name) < 120, "unsafe text proof path")
    raw = (root / name).read_bytes()
    require(row.get("bytes") == len(raw) and row.get("sha256") == sha256(raw).hexdigest(), "text proof file hash/size")
    return raw


def _identity(report, main, fixture_sha):
    for key, size in (("commit", 40), ("exe_sha256", 64), ("bank_sha256", 64), ("midi_sha256", 64)):
        value = report.get(key)
        require(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{" + str(size) + "}", value),
                "text proof identity: " + key)
        if main is not None:
            require(value == main.get(key), "text/main proof identity: " + key)
    require(report["midi_sha256"] == fixture_sha, "text proof uses another MIDI fixture")


def _mode(report, allow_diagnostic=False):
    diagnostic = report.get("diagnostic_only")
    require(type(diagnostic) is bool, "text diagnostic mode flag missing")
    if diagnostic:
        require(allow_diagnostic is True, "diagnostic text run cannot satisfy native acceptance")
        require(report.get("schema") == DIAGNOSTIC_SCHEMA and report.get("main_window_bound") is False
                and report.get("native_acceptance") is False, "text diagnostic identity/acceptance flags")
    else:
        require(report.get("schema") == SCHEMA and report.get("main_window_bound") is True
                and report.get("native_acceptance", True) is True, "text native acceptance identity/flags")
    return diagnostic


def _client(report, ready):
    require(ready == CLIENT and report.get("client") == CLIENT, "native COM text transport/event observer differs")


def _span(row, text, expected=None):
    require(isinstance(row, dict) and type(row.get("start")) is int and type(row.get("end")) is int,
            "text range endpoint schema")
    start, end = row["start"], row["end"]
    raw = text.encode("utf-16-le")
    require(0 <= start <= end <= len(raw) // 2, "text range outside document")
    require(raw[start * 2:end * 2].decode("utf-16-le") == row.get("text"), "text range UTF-16 indices differ")
    require(row.get("enclosing") == "source.text" and row.get("children") == 0, "text range enclosing provider/children")
    if expected is not None:
        require(row["text"] == expected, "text range content differs")
    rectangles = row.get("rectangles")
    require(isinstance(rectangles, list) and len(rectangles) <= 128, "text rectangle bound")
    for rect in rectangles:
        require(isinstance(rect, list) and len(rect) == 4 and all(type(n) in (float, int) and abs(n) < 100000 for n in rect)
                and rect[2] > 0 and rect[3] > 0, "invalid text rectangle")
    if start == end:
        require(not rectangles, "degenerate range has a painted area")
    return start, end


def _stale(rows):
    require(isinstance(rows, list) and [r.get("method") for r in rows] == list(STALE_METHODS), "stale text method coverage")
    require(all(row.get("ok") is False and row.get("hresult") == -2147220991 for row in rows),
            "stale range was accepted or returned another HRESULT")


def _commands(commands):
    require([r.get("label") for r in commands if r.get("label") != "events_wait"] == list(COMMANDS),
            "text operation order/coverage differs")
    # Polling may repeat only the read-only event query at this exact stage.
    polling = False
    for row in commands:
        label = row.get("label")
        if label == "resize_retained":
            polling = True
        elif label == "events_wait":
            require(polling and row.get("request") == dict(op="text-events"), "unexpected text event polling operation/stage")
        else:
            polling = False


def verify(path, exe, commit, *, allow_diagnostic=False):
    path = Path(path)
    receipt = path if path.name == "check.json" else path / SUBDIR / "check.json"
    root = receipt.parent
    report = parse_json(receipt.read_bytes())
    diagnostic = _mode(report, allow_diagnostic)
    require(report.get("commit") == commit and report.get("passed") is True, "text receipt source/pass")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "text tested EXE mismatch")
    main = None if diagnostic else parse_json((root.parent / "window-check.json").read_bytes())
    _identity(report, main, sha256((ROOT / "rust/fixtures/neon-etude.mid").read_bytes()).hexdigest())
    for key in ("physical_input", "physical_sound", "physical_game", "narrator_manual", "shipped_managed_client"):
        require(report.get(key) is False, "text proof claims unobserved acceptance: " + key)
    require(report.get("clean_exits") == 1 and report.get("client_exit") == 0,
            "text proof did not close cleanly")
    processes = report.get("processes")
    require(isinstance(processes, list) and len(processes) == 1 and type(processes[0]) is int and processes[0] > 0,
            "text owned process identity")
    sources = report.get("source_files", [])
    require([r.get("file") for r in sources] == list(SOURCE_FILES), "text source closure differs")
    for row in sources:
        require(row.get("sha256") == sha256((ROOT / row["file"]).read_bytes()).hexdigest(), "text source bytes differ: " + row["file"])
    files = report.get("files", [])
    require([r.get("file") for r in files] == ["owned-input.pianino"], "text retained file inventory")
    require(_file(root, files[0]) == fixture(), "text input differs from exact Unicode/CRLF fixture")
    require(report.get("original_after_sha256") == sha256(fixture()).hexdigest(), "UIA edited the source file")
    transcript = _file(root, report["transcript"])
    lines = transcript.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    _client(report, replies[0])
    commands = report.get("commands", [])
    require(1 < len(commands) <= 256 and len(replies) == len(commands) + 1, "text transcript command bound/count")
    _commands(commands)
    labels = {}
    expected_errors = {"single_add_refused": -2146233079,
                       "disabled_select": -2147220992, "disabled_scroll": -2147220992}
    for i, row in enumerate(commands, 1):
        require(row.get("ordinal") == i and row.get("response_sha256") == sha256(lines[i]).hexdigest()
                and row.get("response_bytes") == len(lines[i]) and len(lines[i]) <= 1024 * 1024,
                "text response/transcript binding")
        label = row.get("label")
        require(isinstance(label, str) and (label not in labels or label == "events_wait"), "duplicate text proof command")
        labels[label] = (row.get("request", {}), replies[i])
        if label in expected_errors:
            require(replies[i].get("ok") is False and replies[i].get("hresult") == expected_errors[label], "wrong text refusal")
        else:
            require(replies[i].get("ok") is True, "text UIA command failed: " + label)

    def result(label, op, **args):
        require(label in labels, "missing text operation: " + label)
        request, response = labels[label]
        require(request.get("op") == op and all(request.get(k) == v for k, v in args.items()), "text operation contract differs: " + label)
        return response.get("result")

    binding = labels["bind"][0]
    require(type(binding.get("hwnd")) is int and binding["hwnd"] > 0 and binding == dict(op="bind", hwnd=binding["hwnd"], pid=processes[0]),
            "text root bind ownership")
    bound = result("text_bind", "text-bind", hwnd=binding["hwnd"], pid=processes[0])
    require(bound.get("text_api") == TEXT_API and bound.get("event_observer") == EVENT_OBSERVER,
            "text binding uses another transport/observer")
    for label in ("focus_initial", "focus_again", "focus_enabled"):
        result(label, "focus", id="source.text", text="", number=0)
    result("focus_back", "focus", id="source.text.back", text="", number=0)
    result("focus_search", "focus", id="source.text.search", text="", number=0)
    result("undo", "invoke", id="source.text.undo", text="", number=0)
    result("watch", "text-watch")
    result("scroll_restored", "text-scroll", key="restored", top=True)

    _span(result("document", "text-document", key="original"), RAW, RAW)
    emoji = result("emoji", "text-find", source="original", key="emoji", text="😀", backwards=False, ignore_case=False)
    emoji_span = _span(emoji, RAW, "😀")
    require(emoji_span == (units(RAW[:RAW.index("😀")]), units(RAW[:RAW.index("😀")]) + 2), "emoji UTF-16 position")
    require(result("surrogate_short", "text-get", key="emoji", maximum=1) == ""
            and result("surrogate_pair", "text-get", key="emoji", maximum=2) == "😀", "GetText split a surrogate pair")
    _span(result("clone", "text-clone", source="emoji", key="clone"), RAW, "😀")
    require(result("clone_equal", "text-compare", key="emoji", other="clone") == dict(equal=True, start=0, end=0), "range clone identity/endpoints")
    collapsed = result("collapse_clone", "text-by-range", key="clone", endpoint=0, other="emoji", target=1)
    require(_span(collapsed, RAW, "") == (emoji_span[1], emoji_span[1]), "MoveEndpointByRange used another endpoint")
    compare = result("clone_different", "text-compare", key="emoji", other="clone")
    require(compare.get("equal") is False and compare.get("start") < 0 and compare.get("end") == 0, "range comparison signs")
    _span(result("combining", "text-find", source="original", key="combining", text="\u0301", backwards=False, ignore_case=False), RAW, "\u0301")
    _span(result("combining_character", "text-expand", key="combining", unit=0), RAW, "e\u0301")
    _span(result("backwards_case", "text-find", source="original", key="case", text="ЁЖ", backwards=True, ignore_case=True), RAW, "ёж")
    moved = result("move_character", "text-move", key="combining", unit=0, count=1)
    require(moved.get("moved") == 1, "character Move count")
    _span(moved["range"], RAW, " ")
    moved = result("endpoint_character", "text-endpoint", key="clone", endpoint=1, unit=0, count=1)
    require(moved.get("moved") == 1, "character endpoint count")
    _span(moved["range"], RAW, "e\u0301")
    hit = result("point_emoji", "text-point", key="point")
    require(_span(hit, RAW, "") == (emoji_span[0], emoji_span[0]), "RangeFromPoint missed the visible grapheme")
    point_request = labels["point_emoji"][0]
    require(emoji["rectangles"] and type(point_request.get("x")) is int and type(point_request.get("y")) is int
            and point_request["x"] == math.floor(emoji["rectangles"][0][0] + 1)
            and point_request["y"] == math.floor(emoji["rectangles"][0][1] + 1),
            "native physical POINT not bound to actual range geometry")
    result("single_add_refused", "text-select", key="emoji", operation="add")
    result("select_emoji", "text-select", key="emoji", operation="select")
    result("disabled_select", "text-select", key="emoji", operation="select")
    result("disabled_scroll", "text-scroll", key="emoji", top=True)
    _span(result("tail", "text-find", source="original", key="tail", text="[a", backwards=True, ignore_case=False), RAW, "[a")
    result("scroll_tail", "text-scroll", key="tail", top=True)
    _span(result("collapse_tail", "text-by-range", key="tail", endpoint=0, other="tail", target=1), RAW, "")
    result("select_caret", "text-select", key="tail", operation="select")
    for label, key in (("stale_after_edit", "original"), ("stale_after_undo", "original"), ("stale_after_close", "restored")):
        _stale(result(label, "text-stale", key=key))
    _span(result("restored_document", "text-document", key="restored"), RAW, RAW)
    _span(result("resize_retained", "text-read", key="restored"), RAW, RAW)
    event_data = result("events", "text-events")
    require(event_data.get("overflow") is False and isinstance(event_data.get("records"), list)
            and event_data["records"].count(20015) >= 2 and event_data["records"].count(20014) >= 2
            and set(event_data["records"]) <= {20014, 20015}, "native text/selection events absent")
    require(labels["client_quit"][0] == dict(op="quit"), "text client termination")

    observations = report.get("observations", [])
    require([r.get("step") for r in observations] == list(STEPS), "text route observation coverage")
    states = {}
    for row in observations:
        step, values, index = row["step"], row.get("values", {}), row.get("command")
        require(row.get("pid") == processes[0] and set(values) == {str(k) for k in METRICS}
                and all(type(v) is int for v in values.values()), "text process/metric schema")
        require(values["0"] == 0 and values["43"] == 0, "text route started playback")
        require(type(index) is int and 1 <= index <= len(commands) and commands[index-1]["label"] == step,
                "text observation not bound to the recorded command")
        state = replies[index]["result"]
        states[step] = (state, values)
        if step == "closed":
            require(commands[index-1]["request"] == dict(op="snapshot") and values["160"] == 0
                    and "source.text" not in tree(state, processes[0]), "closed editor still exposes text")
            continue
        expected_text = RAW + "]" if step == "edited" else RAW
        require(commands[index-1]["request"] == dict(op="text-state") and state.get("document") == expected_text
                and state.get("utf16_length") == units(expected_text), "TextPattern differs from the raw document")
        require(state.get("automation_id") == "source.text" and state.get("process_id") == processes[0]
                and state.get("text_api") == TEXT_API and state.get("event_observer") == EVENT_OBSERVER
                and state.get("supported_selection") == 1 and state.get("value_pattern") is False
                and state.get("readonly") is False and state.get("hidden") is False
                and state.get("unsupported_font") is True, "text pattern/attribute contract")
        require(values["160"] == values["175"] == 1 and values["162"] == len(expected_text.encode())
                and values["165"] == (0 if step == "edited" else 1), "UIA changed raw/saved state unexpectedly")
        require(len(state.get("selection", [])) == len(state.get("visible", [])) == 1, "text selection/visibility cardinality")
        start, end = _span(state["selection"][0], expected_text)
        require(values["167"] == len(state["selection"][0]["text"].encode()) and values["172"] == end,
                "UIA selection differs from editor UTF-8/UTF-16 caret")
        _span(state["visible"][0], expected_text)
        require(state.get("enabled") is (step != "disabled"), "disabled UIA state mismatch")
    require(states["keyboard_tab"][1]["169"] == 0x1401 and states["keyboard_tab"][0]["focused"] is False,
            "Tab did not focus the existing Back command")
    tab_tree = tree(result("tab_tree", "snapshot"), processes[0])
    require(tab_tree["source.text.back"]["focused"] is True, "Tab lost UIA focus")
    require(states["search_escape"][0]["focused"] is True and states["search_escape"][1]["171"] == 0,
            "Escape from search retained stale UIA focus instead of the text body")
    for step in ("selected_emoji", "disabled", "scrolled_tail"):
        require(states[step][0]["selection"][0]["text"] == "😀", "read/scroll/disabled request changed selection")
    require(states["scrolled_tail"][1]["168"] > 0 and states["scrolled_tail"][0]["visible"][0]["text"].endswith("[a"),
            "ScrollIntoView did not reveal the offscreen range")
    require(states["caret_end"][1]["172"] == units(RAW) and states["edited"][1]["172"] == units(RAW + "]"), "caret endpoint semantics")
    keyboard = report.get("keyboard", [])
    require([r.get("kind") for r in keyboard] == ["tab", "escape", "type", "enter"], "text keyboard route coverage")
    require(all(r.get("pid") == processes[0] and r.get("hwnd") == binding["hwnd"] and r.get("physical") is False for r in keyboard), "text keyboard ownership")
    require(keyboard[0].get("key") == 9 and keyboard[1].get("key") == 27
            and keyboard[2].get("unit") == ord("]") and keyboard[3].get("key") == 13,
            "unexpected injected text/keyboard action")
    captures = report.get("captures", [])
    require([r.get("file") for r in captures] == list(FRAMES), "text screenshot coverage")
    for row, size, label in zip(captures, ((880, 520), (880, 520), (880, 520), (1024, 640)),
                                ("initial", "selected_emoji", "scrolled_tail", "resize_retained")):
        index = row.get("command")
        require(type(index) is int and 1 <= index <= len(commands) and commands[index-1]["label"] == label,
                "text capture is not bound to its UIA state")
        raw = (root / row["file"]).read_bytes()
        require(row.get("sha256") == sha256(raw).hexdigest() and row.get("dpi") == 96
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "text PNG identity")
        width, height, pixels = png_pixels(raw, size)
        require((width, height) == size == (row.get("width"), row.get("height"))
                and len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8, "text blank/wrong-size PNG")
    return dict(schema=report["schema"], native_passed=not diagnostic, diagnostic_only=diagnostic,
                native_acceptance=not diagnostic, main_window_bound=not diagnostic, scenario_completed=True,
                text_api=TEXT_API, event_observer=EVENT_OBSERVER,
                observations=len(observations), commands=len(commands),
                screenshots=len(captures), stale_refusals=3 * len(STALE_METHODS),
                clean_exits=1, source_files=len(sources), raw_utf8_bytes=len(RAW.encode()), raw_utf16_units=units(RAW),
                physical_input=False, physical_sound=False, physical_game=False, narrator_manual=False)


def self_test():
    identity = dict(commit="a" * 40, exe_sha256="b" * 64, bank_sha256="c" * 64, midi_sha256="d" * 64)
    _identity(identity, identity, identity["midi_sha256"])
    native = dict(schema=SCHEMA, diagnostic_only=False, main_window_bound=True)
    diagnostic = dict(schema=DIAGNOSTIC_SCHEMA, diagnostic_only=True, main_window_bound=False, native_acceptance=False)
    require(_mode(native) is False and _mode(diagnostic, allow_diagnostic=True) is True, "text mode controls")
    _identity(identity, None, identity["midi_sha256"])
    _client(dict(client=CLIENT), CLIENT)
    def mandatory_diagnostic(schema):
        # Exercise the public default reader before any PE/main receipt exists.
        with tempfile.TemporaryDirectory(prefix="text-reader-negative-") as directory:
            receipt = Path(directory) / "check.json"
            receipt.write_text(json.dumps(dict(identity, **dict(diagnostic, schema=schema), passed=True)), encoding="utf-8")
            verify(receipt, Path(directory) / "absent.exe", identity["commit"])
    require(fixture()[-32:] == sha256(fixture()[:-32]).digest() and fixture()[72:-32] == RAW.encode(), "text fixture envelope")
    valid = dict(start=1, end=3, text="😀", rectangles=[[1, 2, 3, 4]], enclosing="source.text", children=0)
    _span(valid, "a😀z", "😀")
    stale = [dict(method=m, ok=False, hresult=-2147220991) for m in STALE_METHODS]
    _stale(stale)
    commands = [dict(label=label, request={}) for label in COMMANDS]
    at = COMMANDS.index("events")
    poll = dict(label="events_wait", request=dict(op="text-events"))
    _commands(commands[:at] + [poll, poll] + commands[at:])
    failures = 0
    calls = [lambda: _span(dict(valid, end=2), "a😀z"), lambda: _span(dict(valid, start=2), "a😀z"),
             lambda: _span(dict(valid, enclosing="other"), "a😀z"),
             lambda: _span(dict(valid, rectangles=[[0, 0, -1, 2]]), "a😀z"),
             lambda: _stale(stale[:-1]), lambda: _stale([dict(r, ok=True) for r in stale]),
             lambda: _stale([dict(r, hresult=-2146233079) for r in stale]),
             lambda: _identity(identity, identity, "e" * 64),
             lambda: _commands([poll] + commands),
             lambda: _commands(commands + [poll]),
             lambda: _commands(commands[:at] + [dict(label="events_wait", request=dict(op="invoke", id="source.text.save"))] + commands[at:]),
             lambda: _commands(commands[:at] + [dict(label="events_wait", request=dict(op="text-events", extra=1))] + commands[at:]),
             lambda: mandatory_diagnostic(SCHEMA), lambda: mandatory_diagnostic(DIAGNOSTIC_SCHEMA),
             lambda: _mode(dict(diagnostic, main_window_bound=True), allow_diagnostic=True),
             lambda: _mode(dict(diagnostic, native_acceptance=True), allow_diagnostic=True),
             lambda: _client(dict(client=CLIENT), dict(ready=True, apartment="MTA", api=EVENT_OBSERVER)),
             lambda: _client(dict(client=dict(CLIENT, event_observer="unknown")), CLIENT)]
    for key in identity:
        changed = dict(identity, **{key: "e" * len(identity[key])})
        calls.append(lambda changed=changed: _identity(identity, changed, identity["midi_sha256"]))
    for call in calls:
        try:
            call()
        except (ValueError, UnicodeError):
            failures += 1
    require(failures == 22, "text negative reader controls accepted")
    return dict(negative_controls=failures, utf8_bytes=len(RAW.encode()), utf16_units=units(RAW), source_files=len(SOURCE_FILES))


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        print(json.dumps(self_test(), sort_keys=True))
    else:
        parser = argparse.ArgumentParser()
        parser.add_argument("--allow-diagnostic", action="store_true",
                            help="explicit focused readback only; never native or Portable acceptance")
        for name in ("path", "exe", "commit"):
            parser.add_argument(name)
        args = parser.parse_args()
        print(json.dumps(verify(args.path, args.exe, args.commit, allow_diagnostic=args.allow_diagnostic), sort_keys=True))
