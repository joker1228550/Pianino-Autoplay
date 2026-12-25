"""Independent bounded text-scale receipt reader; never executes Windows PE.

The source-bound GDI advances come from the same synchronous submitted paint
as each PNG. UIA rectangles independently locate its visible action labels.
This is Home/Studio/plain Source at 96 DPI, not every panel or physical DPI.
"""
import argparse
import copy
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import tempfile

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import (ROOT, checked, digest, origin, sources as appearance_sources)
from browser_receipt import png_pixels

SCHEMA = "pianino.text-scale.native.v1"
SUBDIR = "text-scale"
CI = 0x8168
SIZE = (880, 520)
FLAGS = ("physical_input", "physical_sound", "physical_game", "physical_monitor_dpi",
         "narrator_manual", "all_surfaces", "header_scaled", "hud_scaled",
         "os_settings_changed", "production_acceptance")
METRICS = (0, 30, 37, 38, 39, 42, 43, 70, 315, 690, 695, 697)
FONT_FILES = ("Manrope-Regular.ttf", "Manrope-SemiBold.ttf", "Manrope-Bold.ttf", "Unbounded-Medium.ttf")
# step, page, applied percent, file percent (None means absent), capture
STAGES = (
    ("home_100", "home", 100, None, True),
    ("cancel_draft_125", "appearance", 100, None, True),
    ("home_cancelled_100", "home", 100, None, False),
    ("home_110", "home", 110, 110, True),
    ("home_125", "home", 125, 125, True),
    ("studio_125", "studio", 125, 125, True),
    ("source_125", "source", 125, 125, True),
    ("source_125_scrolled", "source", 125, 125, True),
    ("source_125_restored", "source", 125, 125, False),
    ("studio_110", "studio", 110, 110, True),
    ("source_110", "source", 110, 110, True),
    ("studio_100", "studio", 100, 100, True),
    ("source_100", "source", 100, 100, True),
    ("restart_100", "home", 100, 100, True),
)


def fixture_bytes():
    events = b"\0\xff\x03\x0aText scale\0\xff\x51\x03\x07\xa1\x20\0\xc0\0"
    for pitch in range(60, 70):
        events += bytes((0, 0x90, pitch, 96, 0x83, 0x60, 0x80, pitch, 0))
    events += b"\0\xff\x2f\0"
    return b"MThd" + struct.pack(">IHHH", 6, 0, 1, 480) + b"MTrk" + struct.pack(">I", len(events)) + events


def sources():
    return tuple(dict.fromkeys((*appearance_sources(),
        "rust/baseline/tools/text_scale_window.py", "rust/baseline/tools/text_scale_receipt.py",
        "rust/crates/neon/src/canvas/quick_music.rs",
        "rust/crates/neon/src/win/music/quick.rs",
        "rust/crates/neon/src/canvas/game.rs")))


def font_files(exe):
    root=Path(exe).parent/"fonts"
    require(root.is_dir() and not root.is_symlink(),"text-scale font directory")
    result={}
    for name in FONT_FILES:
        path=root/name
        require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= 8*1024*1024,
                "text-scale packaged font: "+name)
        result[name]=digest(path.read_bytes())
    return result


def geometry(nodes, page, percent):
    root = nodes["pianino.studio"]["bounds"]
    require(tuple(root[2:]) == SIZE, "text-scale actual client size")
    rx, ry, rw, rh = root
    for key, node in nodes.items():
        if key == "pianino.studio" or node["offscreen"]:
            continue
        x, y, w, h = node["bounds"]
        require(w > 0 and h > 0 and rx <= x and ry <= y and x+w <= rx+rw+1 and y+h <= ry+rh+1,
                "text-scale visible control outside client: " + key)
        if node["parent"] in nodes and node["parent"] != "pianino.studio":
            px,py,pw,ph=nodes[node["parent"]]["bounds"]
            require(px <= x and py <= y and x+w <= px+pw+1 and y+h <= py+ph+1,
                    "text-scale child escaped its parent: " + key)
    interactive=[(key,node) for key,node in nodes.items() if not node["offscreen"]
                 and node["control_type"] in (50000,50002,50015,50007)]
    for index,(key,node) in enumerate(interactive):
        x,y,w,h=node["bounds"]
        for other,previous in interactive[:index]:
            if node["parent"] != previous["parent"]: continue
            px,py,pw,ph=previous["bounds"]
            require(x+w <= px or px+pw <= x or y+h <= py or py+ph <= y,
                    "text-scale sibling controls overlap: " + key + "/" + other)
    if page == "appearance":
        require(nodes["appearance.scales"]["selection"] == ["appearance.scale.125"]
                and nodes["appearance.scale.125"]["selected"] is True,
                "text-scale visible draft selection")
        return
    if page == "home":
        require(all("home." + key in nodes for key in
                    ("open", "new", "music", "versions", "controls", "recognition", "import")),
                "text-scale Home actions missing")
    elif page == "studio":
        require(all("studio." + key in nodes for key in
                    ("play", "pause", "stop", "volume", "source", "controls", "open", "hud", "music", "versions", "new",
                     "game", "performance", "assist")),
                "text-scale Studio actions missing")
        require(nodes["studio.play"]["enabled"] and not nodes["studio.pause"]["enabled"]
                and not nodes["studio.stop"]["enabled"], "text-scale idle transport")
    elif page == "source":
        require(all("source.action." + key in nodes for key in
                    ("back", "undo", "redo", "save", "edit", "source", "result")),
                "text-scale Source actions missing")
        require(not nodes["source.action.undo"]["enabled"] and not nodes["source.action.redo"]["enabled"],
                "text-scale source became edited")
        visible = [v for key, v in nodes.items() if key.startswith("source.note.") and not v["offscreen"]]
        require(len(visible) == {100: 4, 110: 4, 125: 3}[percent], "text-scale source viewport row count")
        for row in visible:
            match = re.fullmatch(r"Нота (\d+), MIDI (\d+), сила 96, начало (\d+)", row["name"])
            require(match is not None, "text-scale fixture note label")
            index, pitch, tick = map(int, match.groups())
            require(1 <= index <= 10 and pitch == index + 59 and tick == (index-1)*480,
                    "text-scale source identity changed")


def visible_action_label(key, node):
    name = node["name"].split("  ")[0].strip()
    # These are intentional icon-only actions. Their UIA names must
    # describe the action, not merely pronounce its glyph. Still require
    # exactly one real glyph inside the corresponding clickable rectangle.
    symbols = {
        "studio.compact.import": {"Добавить MIDI": "+"},
        "studio.compact.favorite": {"В избранное": "☆", "Убрать из избранного": "★"},
        "studio.compact.more": {"Действия с композицией": "···"},
        "studio.compact.dismiss": {"Закрыть меню": "×"},
    }
    if key in symbols:
        require(name in symbols[key], "text-scale compact semantic name differs: " + key)
        return symbols[key][name]
    # The compact captions and accessible names are intentionally distinct.
    # Require the current explicit actions rather than accepting any text.
    navigation = {
        "studio.game": ("Адаптация Majestic", "Адаптация"),
        "studio.new": ("Новая партия", "+ Новая"),
        "studio.source": ("Разбор нот", "Ноты"),
        "studio.performance": ("Majestic / MP3", "Majestic / MP3"),
        "studio.assist": ("Assist (ПК)", "Assist (ПК)"),
    }
    if key in navigation:
        semantic, caption = navigation[key]
        require(name == semantic, "text-scale Studio semantic name differs: " + key)
        return caption
    return name


def glyph_contract(raw, nodes, page, percent):
    layout = parse_json(raw)
    require(layout.get("format") == "pianino-text-layout-1" and layout.get("client") == list(SIZE)
            and layout.get("text_scale") == percent and layout.get("dpi_scale") == 1
            and layout.get("scope") == {"home": 1, "studio": 2, "source": 3}[page],
            "text-scale submitted layout identity")
    labels = layout.get("labels")
    require(isinstance(labels, list) and 1 <= len(labels) <= 256, "text-scale glyph receipt bound")
    for row in labels:
        require(isinstance(row.get("text"), str) and 0 < len(row["text"]) <= 8192
                and isinstance(row.get("position"), list) and len(row["position"]) == 3
                and all(type(v) is int for v in row["position"])
                and isinstance(row.get("font"), list) and len(row["font"]) == 2
                and all(type(v) is int and 1 <= v <= 1000 for v in row["font"])
                and isinstance(row.get("natural"), list) and len(row["natural"]) == 2
                and all(type(v) is int and 0 <= v <= 65536 for v in row["natural"]),
                "text-scale invalid natural font measurement")
    rx, ry, _, _ = nodes["pianino.studio"]["bounds"]
    actions = {}
    for key, node in nodes.items():
        # HUD is a Toggle-pattern CheckBox, not an Invoke-pattern Button. Its
        # visible label must satisfy the same bounds/font checks as the other
        # Studio actions; filtering only Buttons silently omitted that label.
        if node["control_type"] not in (50000, 50002) or node["offscreen"]:
            continue
        x, y, w, h = node["bounds"]
        x, y = x-rx, y-ry
        if y <= 64 or not key.startswith(("home.", "studio.", "source.")):
            continue
        name = visible_action_label(key, node)
        matches = [row for row in labels if row["text"] == name
                   and x <= row["position"][0] and y <= row["position"][1] <= y+h
                   and row["position"][0] + row["position"][2] <= x+w+1]
        require(len(matches) == 1, "text-scale action has no unique drawn label in its UIA rectangle: " + key)
        row = matches[0]
        require(0 < row["natural"][0] <= row["position"][2],
                "text-scale main action would be ellipsized: " + key)
        actions[key] = dict(text=name, font=row["font"], natural=row["natural"],
                            available=row["position"][2], bounds=[x,y,w,h])
    require(len(actions) >= {"home": 7, "studio": 13, "source": 10}[page],
            "text-scale essential action coverage")
    if page == "studio":
        require(all("studio." + key in actions for key in
                    ("play", "pause", "stop", "source", "controls", "open", "hud", "music", "versions", "new",
                     "game", "performance", "assist")),
                "text-scale essential Studio action identity")
        compact = {key for key in nodes if key.startswith("studio.compact.")}
        if compact:
            require(all("studio.compact." + key in actions for key in ("open", "import", "favorite", "more")),
                    "text-scale compact visible controls missing")
        hud = nodes["studio.hud"]
        require(hud["control_type"] == 50002 and 10015 in hud["patterns"] and hud["toggle"] == 0,
                "text-scale idle HUD toggle contract")
    header = [row for row in labels if row["position"][1] <= 64]
    require(header and any(row["text"] == "Pianino Studio" and row["font"] == [18,500] for row in header),
            "text-scale header unexpectedly scaled")
    return dict(actions=actions, header=header, label_count=len(labels))


def ruler_contract(raw, nodes, percent):
    """Check actual timestamp ink from the same submitted compact Studio paint.

    The fixture's initial view is ten seconds. This supplements the existing
    action-label contract, whose historical witnesses remain action evidence.
    It does not infer font widths from character counts or rendered pixels.
    """
    layout = parse_json(raw)
    require(layout.get("client") == list(SIZE) and layout.get("scope") == 2
            and layout.get("text_scale") == percent and layout.get("dpi_scale") == 1,
            "text-scale ruler submitted layout identity")
    labels = [row for row in layout["labels"]
              if row["position"][1] == 215 and re.fullmatch(r"\d{2}:\d{2}", row["text"])]
    require(3 <= len(labels) <= 11, "text-scale ruler timestamp coverage")
    seconds = [int(row["text"][:2])*60 + int(row["text"][3:]) for row in labels]
    require(seconds[0] == 0 and seconds[-1] == 10 and seconds == sorted(set(seconds)),
            "text-scale ruler visible time order and endpoints")
    require(len({b-a for a, b in zip(seconds, seconds[1:])}) == 1,
            "text-scale ruler regular label interval")
    root_x = nodes["pianino.studio"]["bounds"][0]
    panel_left = nodes["studio.compact.open"]["bounds"][0] - root_x - 9
    previous_right = None
    measured = []
    for row in labels:
        left, _, available = row["position"]
        width, height = row["natural"]
        require(type(width) is int and type(height) is int and 0 < width <= available
                and height > 0 and row["font"] == [(12*percent+99)//100, 600],
                "text-scale ruler timestamp ellipsized or unmeasured")
        ink_left = left + (available-width)//2
        ink_right = ink_left + width
        require(54 <= ink_left < ink_right <= panel_left-2,
                "text-scale ruler overlaps the compact list or left margin")
        require(previous_right is None or ink_left-previous_right >= 6,
                "text-scale ruler timestamps overlap or have no readable gap")
        measured.append(dict(text=row["text"], ink=[ink_left, ink_right], font=row["font"]))
        previous_right = ink_right
    return dict(labels=measured, interval_seconds=seconds[1]-seconds[0],
                actual_glyph_advances=True, minimum_gap=6)


def expected_actions():
    result = []
    def settings(prefix, page, percent, cancel=False):
        result.extend([(prefix+"_controls", "invoke", page+".controls", None),
            (prefix+"_find", "invoke", "controls.find", None),
            (prefix+"_query", "set-value", "controls.find", "масштаб текст"),
            (prefix+"_open", "invoke", "controls.open-appearance", None),
            (prefix+"_choose", "select", f"appearance.scale.{percent}", None),
            (prefix+"_finish", "invoke", "appearance.cancel" if cancel else "appearance.save", None),
            (prefix+"_return", "invoke", "controls.cancel", None)])
    settings("cancel", "home", 125, True)
    settings("home110", "home", 110)
    settings("home125", "home", 125)
    result.extend([("source125_open", "invoke", "studio.source", None),
                   ("source125_bottom", "scroll-percent", "source.notes", None),
                   ("source125_top", "scroll-percent", "source.notes", None),
                   ("source125_close", "invoke", "source.action.back", None)])
    settings("studio110", "studio", 110)
    result.extend([("source110_open", "invoke", "studio.source", None),
                   ("source110_close", "invoke", "source.action.back", None)])
    settings("studio100", "studio", 100)
    result.append(("source100_open", "invoke", "studio.source", None))
    return result


def verify(path, exe, bank, commit, *, require_main_window=False):
    path = Path(path)
    if path.name != "check.json": path /= "check.json"
    root = path.parent
    report = parse_json(path.read_bytes())
    require(report.get("schema") == SCHEMA and re.fullmatch(r"[0-9a-f]{40}", commit),
            "text-scale source/schema")
    require(report.get("passed") is True and report.get("cleanup_errors") == []
            and all(report.get(k) is False for k in FLAGS), "text-scale unsupported success claim")
    main_bound = origin(root, report, exe, bank, commit)
    require(report.get("fonts") == font_files(exe), "text-scale renderer font bytes differ")
    require(not require_main_window or main_bound, "text-scale Portable requires main-window binding")
    require([r.get("file") for r in report.get("source_files", [])] == list(sources()),
            "text-scale source closure")
    for row in report["source_files"]:
        raw = (ROOT / row["file"]).read_bytes()
        require(len(raw) == row.get("bytes") and digest(raw) == row.get("sha256"),
                "text-scale source bytes: " + row["file"])
    require(checked(root, report.get("fixture", {})) == fixture_bytes()
            and report.get("fixture_after_sha256") == digest(fixture_bytes()), "text-scale input changed")
    owners = report.get("processes", [])
    require([r.get("label") for r in owners] == ["home", "document", "restart"]
            and all(r.get("ci") is True and type(r.get("pid")) is int and r["pid"] > 0
                    and type(r.get("hwnd")) is int and r["hwnd"] > 0 for r in owners),
            "text-scale owned process coverage")
    require(report.get("clean_exits") == 3 and report.get("process_exits") == [
        dict(label=r["label"], pid=r["pid"], code=0) for r in owners], "text-scale clean exits")
    lines = checked(root, report.get("transcript", {})).splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    commands = report.get("commands", [])
    require(1 <= len(commands) <= 256 and len(replies) == len(commands)+1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client") == replies[0] and report.get("client_exit") == 0,
            "text-scale real UIA transcript")
    bound, bindings, labels, command_owner, actions = None, 0, set(), {}, []
    for i, row in enumerate(commands,1):
        require(row.get("ordinal") == i and row.get("label") not in labels
                and row.get("response_bytes") == len(lines[i]) and row.get("response_sha256") == digest(lines[i])
                and replies[i].get("ok") is True, "text-scale command/reply bytes")
        labels.add(row["label"])
        request, op = row.get("request", {}), row.get("request", {}).get("op")
        require(op in ("bind", "snapshot", "invoke", "select", "set-value", "scroll-percent", "quit"),
                "text-scale unexpected operation")
        if op == "bind":
            require(bindings < len(owners), "text-scale extra binding")
            bound = owners[bindings]; bindings += 1
            require(request.get("pid") == bound["pid"] and request.get("hwnd") == bound["hwnd"],
                    "text-scale UIA bind owner")
        command_owner[i] = bound
        if op == "snapshot":
            require(bound is not None, "text-scale unbound snapshot")
            tree(replies[i]["result"], bound["pid"])
        elif op not in ("bind", "quit"):
            actions.append((row["label"], op, request.get("id"), request.get("text") if op == "set-value" else None))
            if op == "scroll-percent":
                require(request.get("horizontal") == -1 and request.get("vertical") ==
                        (100 if row["label"].endswith("_bottom") else 0), "text-scale scroll direction")
    require(bindings == 3 and commands[-1]["request"]["op"] == "quit" and actions == expected_actions(),
            "text-scale visible route sequence")

    observations, captures = report.get("observations", []), report.get("captures", [])
    require([r.get("step") for r in observations] == [s[0] for s in STAGES]
            and [r.get("file") for r in captures] == [s[0]+".png" for s in STAGES if s[4]],
            "text-scale stage/frame coverage")
    frames, glyphs, note_selected, core = {}, {}, None, {}
    capture_by_step = {r["step"]: r for r in captures}
    for index, (row, (step,page,percent,file_percent,captured)) in enumerate(zip(observations,STAGES)):
        owner = owners[0 if index < 5 else 2 if step == "restart_100" else 1]
        command = row.get("command")
        require(type(command) is int and 1 <= command <= len(commands) and command_owner[command] == owner
                and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and commands[command-1]["request"]["op"] == "snapshot"
                and commands[command-1]["label"].startswith(step+"_snapshot_"), "text-scale observation owner/response")
        nodes = tree(replies[command]["result"], owner["pid"])
        geometry(nodes,page,percent)
        scope = {"home":1,"studio":2,"source":3,"appearance":0}[page]
        expected = {"31":percent,"32":percent if scope else 100,"33":scope,
                    "34":125 if page == "appearance" else 0,"35":int(page == "appearance"),
                    "36":int(page == "appearance")}
        require(row.get("appearance") == expected, "text-scale actual applied/draft state")
        values = row.get("values",{})
        require(set(values) == {str(k) for k in METRICS} and all(type(v) is int for v in values.values())
                and values["0"] == values["43"] == 0 and values["30"] == int(page == "source"),
                "text-scale activated transport or different page")
        if page in ("studio","source"):
            require(values["70"] == 10 and values["690"] == 0
                    and values["695"] == 3 and values["697"] == 1,
                    "text-scale synthetic startup document differs")
            document = {k:v for k,v in values.items() if k not in ("30","315")}
            if not core: core = document
            require(document == core, "text-scale changed document/current note")
        setting = row.get("settings",{})
        if file_percent is None:
            require(setting == {"exists":False}, "text-scale cancellation created settings")
        else:
            require(setting.get("exists") is True and checked(root,setting,9) == b"PNAPPR1\0"+bytes((file_percent,)),
                    "text-scale saved/restarted settings bytes")
        if page == "source":
            selected = nodes["source.notes"].get("selection")
            require(isinstance(selected,list) and len(selected) == 1, "text-scale one selected source")
            note_selected = selected if note_selected is None else note_selected
            require(selected == note_selected, "text-scale viewport changed selection")
            wanted = 100 if step == "source_125_scrolled" else 0
            require(nodes["source.notes"]["scroll"]["vertical_percent"] == wanted
                    and nodes[selected[0]]["offscreen"] == bool(wanted), "text-scale viewport restoration")
        if not captured:
            require(row.get("layout") is None, "text-scale uncaptured layout receipt")
            continue
        capture = capture_by_step[step]
        require(capture.get("step") == step and capture.get("command") == command
                and capture.get("pid") == owner["pid"] and capture.get("hwnd") == owner["hwnd"]
                and (capture.get("width"),capture.get("height")) == SIZE and capture.get("dpi") == 96
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes",
                "text-scale capture binding")
        raw = checked(root,capture)
        _,_,rgb = png_pixels(raw,SIZE)
        colors = len(set(zip(rgb[0::3],rgb[1::3],rgb[2::3])))
        require(colors >= 8 and capture.get("colors") == colors, "text-scale flat/stale frame")
        frames[step] = digest(raw)
        if scope:
            require(row.get("layout",{}).get("capture") == step+".png", "text-scale same-paint receipt")
            layout_raw = checked(root,row["layout"])
            glyphs[step] = glyph_contract(layout_raw,nodes,page,percent)
            if page == "studio":
                glyphs[step]["ruler"] = ruler_contract(layout_raw,nodes,percent)
        else:
            require(row.get("layout") is None, "text-scale unsupported panel layout")
    for page in ("home","studio","source"):
        require(len({frames[f"{page}_{p}"] for p in (100,110,125)}) == 3,
                "text-scale comparison frames are identical")
        baseline = glyphs[page+"_100"]
        for percent in (110,125):
            current = glyphs[f"{page}_{percent}"]
            require(set(current["actions"]) == set(baseline["actions"]), "text-scale essential actions disappeared")
            for key, value in current["actions"].items():
                before = baseline["actions"][key]
                require(value["text"] == before["text"] and value["font"] ==
                        [(before["font"][0]*percent+99)//100,before["font"][1]],
                        "text-scale actual font size differs: " + key)
            require(current["header"] == baseline["header"], "text-scale shared header changed")
    return dict(schema=SCHEMA,passed=True,commit=commit,exe_sha256=report["exe_sha256"],
                bank_sha256=report["bank_sha256"],main_window_bound=main_bound,origin=report["origin"],
                observations=len(observations),commands=len(commands),frames=len(frames),clean_exits=3,
                scales=[100,110,125],surfaces=["home","studio","source"],glyph_measurements=glyphs,
                receipt_sha256=digest(path.read_bytes()))


def negative_controls(path,exe,bank,commit):
    path = Path(path)
    if path.name != "check.json": path /= "check.json"
    verify(path,exe,bank,commit)
    original = parse_json(path.read_bytes())
    rows = [original["fixture"],original["transcript"],*original["captures"],
            original["parent_proof"] if original["main_window_bound"] else original["focused_inputs"]]
    rows += [r[k] for r in original["observations"] for k in ("layout","settings")
             if isinstance(r.get(k),dict) and "file" in r[k]]
    files = {r["file"]:checked(path.parent,r) for r in rows}
    results = []
    with tempfile.TemporaryDirectory(prefix="pianino-text-scale-reader-") as directory:
        for case in ("clipped_action","missing_hud_label","clipped_hud_label","wrong_scale",
                     "missing_performance_label","clipped_assist_label","wrong_adaptation_caption",
                     "overlapping_actions","cancel_created_settings","wrong_owner","wrong_origin"):
            root = Path(directory)/case; root.mkdir()
            for name,raw in files.items(): (root/name).write_bytes(raw)
            report = copy.deepcopy(original)
            studio_cases = ("missing_hud_label","clipped_hud_label","missing_performance_label",
                            "clipped_assist_label","wrong_adaptation_caption")
            if case in ("clipped_action","wrong_scale",*studio_cases):
                row = report["observations"][5 if case in studio_cases else 4]["layout"]
                layout = parse_json(files[row["file"]])
                if case == "wrong_scale": layout["text_scale"] = 110
                elif case == "missing_hud_label":
                    layout["labels"] = [r for r in layout["labels"] if r["text"] != "HUD"]
                elif case == "missing_performance_label":
                    layout["labels"] = [r for r in layout["labels"] if r["text"] != "Majestic / MP3"]
                elif case == "wrong_adaptation_caption":
                    next(r for r in layout["labels"] if r["text"] == "Адаптация")["text"] = "Игра / вокал"
                else:
                    target = {"clipped_hud_label":"HUD","clipped_assist_label":"Assist (ПК)"}.get(
                        case, "Открыть композицию")
                    label = next(r for r in layout["labels"] if r["text"] == target)
                    label["natural"][0] = label["position"][2]+1
                raw = (json.dumps(layout,ensure_ascii=False)+"\n").encode()
                (root/row["file"]).write_bytes(raw); row.update(bytes=len(raw),sha256=digest(raw))
            elif case == "overlapping_actions":
                row=report["transcript"]
                lines=files[row["file"]].splitlines(keepends=True)
                command=report["observations"][0]["command"]
                reply=parse_json(lines[command])
                nodes=reply["result"]["nodes"]
                old=next(n for n in nodes if n["automation_id"]=="home.open")
                moved=next(n for n in nodes if n["automation_id"]=="home.new")
                moved["bounds"]=old["bounds"]
                lines[command]=(json.dumps(reply,ensure_ascii=False)+"\n").encode()
                report["commands"][command-1].update(response_bytes=len(lines[command]),response_sha256=digest(lines[command]))
                raw=b"".join(lines); (root/row["file"]).write_bytes(raw)
                row.update(bytes=len(raw),sha256=digest(raw))
            elif case == "cancel_created_settings":
                report["observations"][2]["settings"] = report["observations"][4]["settings"]
            elif case == "wrong_owner":
                report["observations"][5]["command"] = report["observations"][0]["command"]
            else: report["main_window_bound"] = not report["main_window_bound"]
            (root/"check.json").write_text(json.dumps(report,ensure_ascii=False)+"\n",encoding="utf-8")
            try: verify(root,exe,bank,commit)
            except (ValueError,AssertionError,KeyError) as error:
                results.append(dict(case=case,rejected=True,reason=str(error)))
            else: raise ValueError("text-scale reader accepted negative control: "+case)
    return results


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for key in ("path","exe","bank","commit"): parser.add_argument(key)
    parser.add_argument("--require-main-window",action="store_true")
    parser.add_argument("--negative-controls",action="store_true")
    args=parser.parse_args()
    result=verify(args.path,args.exe,args.bank,args.commit,require_main_window=args.require_main_window)
    if args.negative_controls: result["negative_controls"]=negative_controls(args.path,args.exe,args.bank,args.commit)
    print(json.dumps(result,ensure_ascii=False))


if __name__ == "__main__": main()
