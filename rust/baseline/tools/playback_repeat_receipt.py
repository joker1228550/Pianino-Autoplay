"""Read retained native evidence of ordinary Studio repeat, without running PE.

The clocked CI sink exercises the production worker and natural drain. This is
not evidence of physical audio, external game input, or a new training policy.
"""
from collections import Counter
from hashlib import sha256
from pathlib import Path
import re
import struct

from accessibility_receipt import parse_json, require
from browser_receipt import png_pixels
from preparation_settings_receipt import legacy_bytes as old_review

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.playback-repeat.native.v1"
SUBDIR = "playback-repeat"
PANEL_CLASS = "Pianino.Neon.Playback.Settings"
PANEL_CAPTION = "Pianino Studio · Повтор прослушивания"
QUERY = "повтор прослушивания"
PROFILE_ON = b"PNPLAY1\0\x01"
PROFILE_OFF = b"PNPLAY1\0\x00"
CORRUPT = b"future playback schema\n"
SENTINEL = b"owned playback writer\n"
REVIEW_ON = old_review().replace(b"LoopEnabled=absent\n", b"LoopEnabled=review:true\n")
REVIEW_OFF = REVIEW_ON.replace(b"LoopEnabled=review:true\n", b"LoopEnabled=review:false\n")


def midi(events):
    body = bytes(events) + b"\0\xff\x2f\0"
    return b"MThd" + struct.pack(">IHHH", 6, 0, 1, 100) + b"MTrk" + struct.pack(">I", len(body)) + body


# Source frames use the ordinary default MIDI tempo: 500000 us, PPQN 100.
MIDI_A = midi((0,144,60,90,10,128,60,0,90,144,64,90,20,128,64,0,
               80,144,67,90,20,128,67,0))
MIDI_B = midi((0,144,72,90,20,128,72,0,60,144,76,90,20,128,76,0))
WHOLE = (0, 74970)
MIDDLE = (7350, 52920)
REPLACED = (0, 48510)
HOLD_MS = 1900
PLAYER_KEYS = tuple(range(740, 748))
EXTRA_KEYS = (16, 30, 43, 60, 70, 71, 83, 120, 132, 133, 134, 135, 136, 137, 139,
              190, 210, 211, 212, 214, 215, 216, 219, 748, 749)
PANEL_LABELS = (201,202,203,204,205,206,207,208,1001,1003,1004,1005,1006,1011,1013,1015,1016)
BUTTONS = (1001,1003,1004,1005,1006)
BUTTON_BOUNDS = {1001:[20,196,640,28],1003:[154,320,190,38],1004:[502,320,158,38],
                 1005:[356,320,134,38],1006:[20,320,122,38]}
SOURCE_FILES = (
    *("rust/crates/neon/src/" + name for name in (
        "main.rs", "lib.rs", "runtime.rs", "runtime/repeat_tests.rs", "win.rs", "win/playback.rs",
        "playback_settings.rs", "playback_settings/tests.rs", "win/playback_settings.rs",
        "win/playback_settings/theme.rs", "desktop_settings.rs", "desktop_settings/disk.rs",
        "legacy_settings.rs", "shortcuts.rs", "shortcut_bindings.rs", "win/shortcuts.rs",
        "canvas.rs", "canvas/shortcuts.rs", "canvas/source.rs", "canvas/source/selection.rs",
        "canvas/music.rs", "canvas/playlist.rs", "canvas/accessibility.rs", "layer.rs",
        "accessibility.rs", "accessibility/text.rs", "win/accessibility.rs",
        "win/accessibility/ffi.rs", "win/accessibility/provider.rs", "win/accessibility/provider/text.rs",
        "win/accessibility/actions.rs", "win/accessibility/scene.rs", "win/native_checkboxes.rs",
        "win/source.rs", "win/writing.rs", "win/document.rs", "win/document/loading.rs",
        "win/game.rs", "notes.rs", "notes/selection.rs", "notes/loading.rs", "notes/tracks.rs", "notes/pad.rs",
        "notes/pad/accessibility.rs", "library.rs", "queue.rs", "win/music.rs", "win/playlist.rs",
        "training.rs", "desk.rs",
    )),
    *("rust/crates/preview/src/" + name for name in ("lib.rs", "window.rs", "practice.rs", "bank.rs")),
    "rust/crates/output/src/lib.rs", "rust/crates/output/tests/transport.rs",
    *("rust/crates/midi/src/" + name for name in ("lib.rs", "editor.rs", "mix.rs", "project_file.rs")),
    *("rust/baseline/tools/" + name for name in (
        "playback_repeat_window.py", "playback_repeat_receipt.py", "playback_repeat_tests.py",
        "desktop_settings_window.py", "desktop_settings_receipt.py",
        "browser_window.py", "browser_receipt.py", "browser_lifecycle.py", "recognition_window.py",
        "accessibility_window.py", "accessibility_receipt.py", "accessibility_fixture.py",
        "accessibility_client.cs", "accessibility_client.ps1", "preparation_settings_receipt.py",
        "check_window.ps1",
    )),
    ".github/scripts/rust_candidate_receipt.py",
)


def library_files():
    index = bytearray(b"PNMUSIC5PNMUSIC1" + struct.pack("<QII", 3, 2, 0))
    result = {}
    queue = bytearray(b"PNQUEUE1" + struct.pack("<IQQBB", 2, 0, 0, 0, 0))
    for ident, raw in ((1, MIDI_A), (2, MIDI_B)):
        digest = sha256(raw).digest()
        title = ("Повтор A" if ident == 1 else "Повтор B").encode()
        path = f"pn-import-1-1-0/{digest.hex()}.mid"
        encoded = path.encode()
        index += struct.pack("<QB", ident, 0) + digest + struct.pack("<I", len(title)) + title
        index += struct.pack("<I", len(encoded)) + encoded
        queue += struct.pack("<Q", ident) + digest + bytes((100,))
        result[path] = raw
    result["music.pnlib"] = bytes(index) + sha256(index).digest()
    result["queue.pnq"] = bytes(queue) + sha256(queue).digest()
    return result


FILES = {"source-a.mid":MIDI_A, "source-b.mid":MIDI_B, "review-on.v1":REVIEW_ON,
         "review-off.v1":REVIEW_OFF, "saved-on.v1":PROFILE_ON, "saved-off.v1":PROFILE_OFF,
         "competing-off.v1":PROFILE_OFF, "corrupt.v1":CORRUPT, "writer.v1":SENTINEL,
         "queue-before.pnq":library_files()["queue.pnq"],
         "library-before.pnlib":library_files()["music.pnlib"]}

PANEL_EXPECTED = {
    "legacy_review":(0,0,0,0,0,0), "keyboard_on":(1,0,1,0,0,0),
    "uia_off":(0,0,0,0,0,0), "modal_refused":(0,0,0,0,0,0),
    "legacy_draft":(1,0,1,1,0,0), "save_ready":(0,0,0,0,0,0),
    "save_draft":(1,0,1,1,0,0), "save_refused":(1,0,1,1,0,1),
    "saved_on":(1,1,0,0,1,0), "range_settings":(0,0,0,0,0,0),
    "range_draft":(1,0,1,0,0,0), "range_saved":(1,1,0,0,1,0),
    "reset_ready":(1,1,0,0,0,0), "reset_draft":(0,1,1,0,0,0),
    "source_ready":(1,1,0,0,0,0), "source_draft":(1,1,0,1,0,0),
    "source_refused":(1,1,0,1,0,1), "cas_ready":(1,1,0,0,0,0),
    "cas_draft":(0,1,1,0,0,0), "cas_refused":(0,1,1,0,0,1),
    "corrupt_ready":(-1,-1,0,0,0,1), "corrupt_refused":(-1,-1,0,0,0,1),
}
STEPS = (
    "defaults", "data_menu", "legacy_review", "keyboard_on", "uia_off", "modal_refused", "legacy_draft", "cancelled",
    "save_ready", "save_draft", "save_refused", "saved_on", "before_start",
    "whole_started", "whole_cycle_one", "duplicate_start", "whole_paused", "whole_pause_held",
    "whole_resumed", "whole_cycle_two", "default_changed_live", "whole_cycle_three",
    "stop_requested", "whole_stopped", "whole_stop_held", "off_started", "off_finished", "off_held",
    "range_settings", "range_draft", "range_saved", "middle_selected", "range_started", "range_cycle_one",
    "range_paused", "range_pause_held", "range_resumed", "range_cycle_two", "selection_changed",
    "all_started", "all_cycle_one", "range_stopped", "replacement_started", "replacement_stopped", "replacement_ready",
    "document_replaced", "replacement_held", "restart_no_autoplay", "restart_held",
    "reset_ready", "reset_draft", "reset_cancelled", "source_ready", "source_draft", "source_refused",
    "cas_ready", "cas_draft", "cas_refused", "corrupt_ready", "corrupt_refused", "corrupt_cancelled",
    "queue_ready", "queue_first", "queue_second", "queue_finished", "queue_held", "queue_closed",
    "training_ready", "training_started", "training_finished", "training_held",
)
FRAMES = {
    "data-menu.png":("data_menu",880,520), "legacy-draft.png":("legacy_draft",680,430), "whole-cycle.png":("whole_cycle_one",880,520),
    "selected-cycle.png":("range_cycle_one",880,520), "source-refused.png":("source_refused",680,430),
    "corrupt-settings.png":("corrupt_ready",680,430),
}


def checked(root, row, maximum=8*1024*1024):
    require(isinstance(row, dict), "repeat file descriptor missing")
    name = row.get("file")
    require(isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9_.-]+", name)
            and name not in (".",".."), "unsafe repeat evidence path")
    path = root/name
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= maximum,
            "missing/large repeat evidence: " + name)
    data = path.read_bytes()
    require(type(row.get("bytes")) is int and row["bytes"] == len(data)
            and row.get("sha256") == sha256(data).hexdigest(), "repeat evidence identity: " + name)
    return data


def integer_map(value, keys, context):
    require(isinstance(value, dict) and set(value) == {str(k) for k in keys}
            and all(type(v) is int for v in value.values()), "repeat integer shape: " + context)


def subset(value, expected, context):
    require(all(value.get(str(k)) == v for k,v in expected.items()), "repeat state differs: " + context)


def same_run(first, last, *, paused=False):
    require(first["741"] > 0 and all(first[k] == last[k] for k in ("741","742","745","746")),
            "repeat changed its captured run/configuration/range")
    require(last["743"] >= first["743"], "repeat completion counter went backwards")
    if paused:
        require(all(first[k] == last[k] for k in ("743","747")) and last["740"] in (3,4,5),
                "paused/stopped/finished repeat advanced")


def panel_state(row, expected, pid, owner):
    panel = row.get("panel")
    require(isinstance(panel, dict) and type(panel.get("hwnd")) is int and panel["hwnd"] > 0
            and panel["hwnd"] != owner and panel.get("pid") == pid and panel.get("owner_hwnd") == owner,
            "repeat panel ownership differs")
    require(panel.get("class") == PANEL_CLASS and panel.get("caption") == PANEL_CAPTION
            and panel.get("client") == [680,430] and panel.get("dpi") == 96
            and panel.get("visible") is True and panel.get("owner_enabled") is False,
            "repeat modal geometry/state differs")
    integer_map(panel.get("values"), range(1,11), "panel")
    corrupt = expected[0] == -1
    want = dict(zip((3,4,5,7,8,9), expected))
    want.update({1:1,2:int(not corrupt),6:int(not corrupt),10:96})
    subset(panel["values"], want, row["step"])
    labels = panel.get("labels")
    require(isinstance(labels, dict) and set(labels) == {str(i) for i in PANEL_LABELS}
            and all(isinstance(v,str) and 0 < len(v) <= 4096 for v in labels.values()),
            "repeat visible labels missing")
    require(labels["1001"] == "Повтор прослушивания" and labels["1003"] == "Прежнее → черновик"
            and labels["1004"] == "Сохранить" and labels["1005"] == "Отмена" and labels["1006"] == "Сбросить"
            and labels["1011"] == {-1:"Недоступно",0:"Выключен",1:"Включён"}[expected[1]],
            "repeat displayed setting/buttons differ")
    require(panel.get("child_pids") == {str(i):pid for i in PANEL_LABELS}
            and panel.get("bounds") == {str(i):v for i,v in BUTTON_BOUNDS.items()}
            and panel.get("enabled") == {str(i):(i==1005 or not corrupt) for i in BUTTONS},
            "repeat controls are foreign/disabled/misplaced")
    handles=panel.get("child_hwnds",{})
    require(set(handles)=={str(i) for i in PANEL_LABELS} and len(set(handles.values()))==len(PANEL_LABELS)
            and all(type(v) is int and v>0 and v not in (owner,panel["hwnd"]) for v in handles.values()),
            "repeat native child handles missing/aliased")
    require(panel.get("check") == max(0,expected[0]), "native repeat checkbox differs")
    require(panel.get("style",0) & 15 == 3, "repeat checkbox lost its standard auto-checkbox style")
    hints = {"save_refused":"playback-settings.v1.writing", "source_refused":"Прежние настройки изменились",
             "cas_refused":"уже изменились", "corrupt_ready":"повреждён", "corrupt_refused":"повреждён"}
    if row["step"] in hints:
        require(hints[row["step"]] in labels["1015"], "repeat refusal is not visible")


def parent_regressions(main):
    require(main.get("schema") == "pianino.m1.window.v1" and main.get("passed") is True
            and main.get("closed_cleanly") is True, "repeat requires completed ordinary parent proof")
    checks = main.get("review",{}).get("checks",[])
    for wanted in (dict(step="Four clean repeats",metric=16,index=0,value=4),
                   dict(step="Only two hits in final repeat",metric=1,index=0,value=2)):
        require(sum(row == wanted for row in checks) == 1, "parent ladder regression missing")
    require(main.get("queue",{}).get("clean_exits") == 4
            and main.get("queue",{}).get("natural_transition_ms",0) > 0,
            "parent independent queue regression missing")


def verify(path, exe, commit):
    path = Path(path)
    root = path.parent if path.name == "check.json" else path if path.name == SUBDIR else path/SUBDIR
    receipt = root/"check.json"
    require(receipt.is_file() and not receipt.is_symlink() and receipt.stat().st_size <= 1024*1024,
            "repeat receipt missing/large")
    report = parse_json(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}",commit), "repeat source identity differs")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "repeat EXE differs")
    main_raw = (root.parent/"window-check.json").read_bytes()
    main = parse_json(main_raw)
    require(report.get("main_window_bound") is True and report.get("main_window_sha256") == sha256(main_raw).hexdigest()
            and all(report.get(k)==main.get(k) for k in ("commit","exe_sha256","bank_sha256","midi_sha256")),
            "repeat is not bound to its parent build")
    parent_regressions(main)
    require(report.get("passed") is True and report.get("clean_exits") == 3
            and report.get("fixture_clocked_output") is True, "repeat scenario incomplete")
    for field in ("physical_input","physical_sound","physical_game","narrator_manual","production_acceptance",
                  "diagnostic_only","forced_completion","queued_worker_race_claim"):
        require(report.get(field) is False, "repeat claim exceeds bounded scope: " + field)
    sources = report.get("source_files")
    require(isinstance(sources,list) and [r.get("file") for r in sources] == list(SOURCE_FILES),
            "repeat source closure differs")
    for row in sources:
        require(row.get("sha256") == sha256((ROOT/row["file"]).read_bytes()).hexdigest(),
                "repeat frozen source changed: " + row["file"])
    processes = report.get("processes")
    require(isinstance(processes,list) and [p.get("label") for p in processes] == ["ordinary","restart","training"],
            "repeat process coverage differs")
    require(len({p.get("pid") for p in processes}) == 3 and all(type(p.get("pid")) is int and p["pid"] > 0
            and type(p.get("hwnd")) is int and p["hwnd"] > 0 for p in processes), "repeat owned processes missing")
    require(report.get("process_exits") == [dict(label=p["label"],pid=p["pid"],code=0) for p in processes],
            "repeat process exit evidence differs")
    owners = {p["label"]:p for p in processes}
    files = report.get("files",[])
    require([r.get("file") for r in files] == list(FILES), "repeat retained file coverage differs")
    for row in files:
        require(checked(root,row) == FILES[row["file"]], "repeat fixture/profile bytes differ: " + row["file"])
    rows = report.get("observations")
    require(isinstance(rows,list) and [r.get("step") for r in rows] == list(STEPS), "repeat observation coverage/order differs")
    indexed = {row["step"]:row for row in rows}
    previous = -1
    for row in rows:
        step = row["step"]
        label = "ordinary" if STEPS.index(step) < STEPS.index("restart_no_autoplay") else "restart"
        if step.startswith("training_"):
            label = "training"
        owner = owners[label]
        require(row.get("process") == label and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"],
                "repeat observation escaped owned window")
        require(type(row.get("ms")) is int and previous <= row["ms"] < 240000, "repeat observation clock differs")
        previous = row["ms"]
        for name in ("player","audition"):
            integer_map(row.get(name),PLAYER_KEYS,name)
        integer_map(row.get("values"),EXTRA_KEYS,step)
        require(row["values"]["749"] == int(step in ("corrupt_ready","corrupt_refused","corrupt_cancelled")),
                "repeat unexpected settings error")
        require(row.get("source_a_sha256") == sha256(MIDI_A).hexdigest()
                and row.get("source_b_sha256") == sha256(MIDI_B).hexdigest(), "repeat edited fixture MIDI")
        require(row.get("owner_enabled") is (step not in PANEL_EXPECTED), "repeat modal owner state differs")
        if step in PANEL_EXPECTED:
            panel_state(row,PANEL_EXPECTED[step],owner["pid"],owner["hwnd"])
            require(row["player"]["740"] in (0,4,5) and row["player"]["744"]==0
                    and all(v==-1 for v in row["audition"].values()), "repeat settings activated output")
        else:
            require(row.get("panel") is None, "unexpected repeat settings panel")
    verify_states(indexed)
    verify_transcript(root,report,indexed,owners)
    verify_actions(report,indexed,owners)
    captures = report.get("captures",[])
    require([r.get("file") for r in captures] == list(FRAMES), "repeat actual frame coverage differs")
    for row in captures:
        step,w,h = FRAMES[row["file"]]
        observation = indexed[step]
        hwnd = observation["panel"]["hwnd"] if observation["panel"] else observation["hwnd"]
        require(row.get("step") == step and row.get("pid") == observation["pid"] and row.get("hwnd") == hwnd
                and row.get("width") == w and row.get("height") == h and row.get("dpi") == 96,
                "repeat frame is detached from current observation")
        expected = "PrintWindow/owned native repeat settings" if observation["panel"] else "WM_PRINTCLIENT/owned destination; exact submitted bytes"
        require(row.get("capture") == expected, "repeat capture provenance differs")
        width,height,rgb = png_pixels(checked(root,row),frame_size=(w,h))
        colors = Counter(zip(rgb[0::3],rgb[1::3],rgb[2::3]))
        require((width,height)==(w,h) and len(colors)>=16 and sum(v for c,v in colors.items() if max(c)>150)>=100,
                "repeat frame is blank")
    require(len({r["sha256"] for r in captures}) == len(FRAMES), "repeat states reused a screenshot")
    return dict(passed=True,commit=commit,main_window_bound=True,native_acceptance=True,
        receipt_sha256=sha256(receipt.read_bytes()).hexdigest(),
        source_files=len(sources),observations=len(rows),commands=len(report["commands"]),
        clean_exits=3,captures=len(captures),ordinary_cycles=indexed["whole_cycle_three"]["player"]["743"],
        selected_cycles=indexed["range_cycle_two"]["audition"]["743"],
        whole_bounds=list(WHOLE),selected_bounds=list(MIDDLE),saved_default_only=True,
        restart_no_autoplay=True,queue_independent=True,training_independent=True,parent_ladder_passes=4,
        fixture_clocked_output=True,physical_sound=False,physical_game=False,production_acceptance=False)


def verify_states(rows):
    # Observed runs and elapsed time, not button clicks, establish completion.
    subset(rows["data_menu"]["values"],{120:1,133:0,134:13,139:0},"direct Data menu")
    for step in ("defaults","cancelled","before_start","restart_no_autoplay","restart_held","reset_cancelled","training_ready"):
        row = rows[step]
        subset(row["player"],{740:0,741:0,742:0,743:0,744:0,745:0,746:0 if step=="training_ready" else WHOLE[1],747:0},step)
        require(all(v == -1 for v in row["audition"].values()), "startup created an audition")
    for step in ("defaults","cancelled"):
        require(rows[step]["profile_sha256"] is None and rows[step]["values"]["748"] == 0, "Cancel created repeat profile")
    on = sha256(PROFILE_ON).hexdigest()
    off = sha256(PROFILE_OFF).hexdigest()
    for step in ("saved_on","before_start","range_saved","restart_no_autoplay","restart_held","reset_cancelled",
                 "source_refused","queue_ready","queue_finished","queue_held","training_ready","training_held"):
        require(rows[step]["profile_sha256"] == on and rows[step]["values"]["748"] == 1, "repeat saved-on persistence differs")
    for step in ("default_changed_live","whole_cycle_three","whole_stopped","whole_stop_held","off_finished","off_held","cas_refused"):
        require(rows[step]["profile_sha256"] == off and rows[step]["values"]["748"] == 0, "repeat saved-off persistence differs")
    for step in ("corrupt_ready","corrupt_refused","corrupt_cancelled"):
        require(rows[step]["profile_sha256"] == sha256(CORRUPT).hexdigest() and rows[step]["values"]["748"] == -1,
                "repeat corrupt bytes changed")
    require(rows["save_refused"]["profile_sha256"] is None and rows["save_refused"].get("writer_sha256") == sha256(SENTINEL).hexdigest(),
            "failed repeat save overwrote profile/foreign writer")
    for before,after in (("save_draft","save_refused"),("source_draft","source_refused"),("cas_draft","cas_refused")):
        require(rows[before]["panel"]["values"]["9"] == 0 and rows[after]["panel"]["values"]["9"] == 1,
                "repeat negative action inherited stale error")
    for prefix,part,bounds,counts in (("whole","player",WHOLE,("one","two","three")),
                                    ("range","audition",MIDDLE,("one","two")),
                                    ("all","audition",WHOLE,("one",))):
        start = rows[prefix+"_started"]
        value = start[part]
        subset(value,{740:2,742:1,743:0,744:1,745:bounds[0],746:bounds[1]},prefix+" start")
        require(value["741"] > 0, "repeat start has no captured Run")
        for count,word in enumerate(counts,1):
            row = rows[prefix+"_cycle_"+word]
            same_run(value,row[part])
            subset(row[part],{740:2,743:count,744:1},prefix+" natural cycle")
            require(row["ms"]-start["ms"] >= count*(bounds[1]-bounds[0])*1000//44100-300,
                    "repeat cycle appeared before the captured audio could drain")
    for prefix,part in (("whole","player"),("range","audition")):
        before,held,resumed = (rows[prefix+suffix] for suffix in ("_paused","_pause_held","_resumed"))
        subset(before[part],{740:3,744:1},prefix+" pause")
        same_run(before[part],held[part],paused=True)
        require(held["ms"]-before["ms"]>=220,"repeat pause hold too short")
        same_run(before[part],resumed[part])
        subset(resumed[part],{740:2,744:1},prefix+" resume")
    same_run(rows["whole_cycle_one"]["player"],rows["duplicate_start"]["player"])
    same_run(rows["whole_cycle_two"]["player"],rows["default_changed_live"]["player"])
    require(rows["default_changed_live"]["player"]["742"] == 1 and rows["default_changed_live"]["player"]["744"] == 1,
            "live repeat adopted new defaults")
    request = rows["stop_requested"]["player"]
    require(request["744"]==0 and request["740"] in (4,7),"Stop did not disarm immediately")
    same_run(rows["whole_cycle_three"]["player"],request)
    same_run(rows["whole_stopped"]["player"],rows["whole_stop_held"]["player"],paused=True)
    subset(rows["whole_stop_held"]["player"],{740:4,744:0},"Stop hold")
    for first,last in (("whole_stopped","whole_stop_held"),("off_finished","off_held"),
                       ("document_replaced","replacement_held"),("restart_no_autoplay","restart_held"),
                       ("queue_finished","queue_held"),("training_finished","training_held")):
        require(rows[last]["ms"]-rows[first]["ms"]>=HOLD_MS,"repeat no-autoplay hold too short")
    require(rows["off_started"]["player"]["741"] > request["741"], "explicit new Start reused cancelled run")
    for prefix in ("off","training"):
        start,finish,held = (rows[prefix+suffix]["player"] for suffix in ("_started","_finished","_held"))
        subset(start,{740:2,742:0,743:0,744:0},prefix+" once start")
        same_run(start,finish)
        subset(finish,{740:5,742:0,743:1,744:0},prefix+" once finish")
        same_run(finish,held,paused=True)
    for step,mask,count in (("middle_selected",2,1),("selection_changed",7,3)):
        subset(rows[step]["values"],{30:1,43:0,60:count,83:mask},step)
        require(all(v == -1 for v in rows[step]["audition"].values()), "selection edit left stale audition")
    require(all(v == -1 for v in rows["range_stopped"]["audition"].values()), "range Stop left old output")
    for step in ("document_replaced","replacement_held"):
        subset(rows[step]["player"],{740:0,741:0,742:0,743:0,744:0,745:0,746:REPLACED[1],747:0},step)
        subset(rows[step]["values"],{70:2,71:72,43:0,748:1},step)
    replacement=rows["replacement_started"]["player"]
    subset(replacement,{740:2,742:1,743:0,744:1,745:WHOLE[0],746:WHOLE[1]},"replacement starts a live run")
    require(replacement["741"]>rows["off_finished"]["player"]["741"],"replacement did not start a new run")
    same_run(replacement,rows["replacement_stopped"]["player"])
    require(rows["replacement_stopped"]["player"]["744"]==0
            and rows["replacement_stopped"]["player"]["740"] in (4,7),"replacement did not cancel old repeat")
    same_run(replacement,rows["replacement_ready"]["player"])
    subset(rows["replacement_ready"]["player"],{740:4,743:0,744:0,747:0},"replacement fully stopped")
    require(rows["replacement_ready"].get("window_title")=="Pianino Studio | M1 | Stopped",
            "replacement did not wait for the ordinary owner to publish Stopped")
    for step,phase,current in (("queue_ready",0,0),("queue_first",2,1),("queue_second",2,2),
                               ("queue_finished",5,2),("queue_held",5,2)):
        subset(rows[step]["values"],{210:1,211:2,212:current,215:phase,216:0,219:0,748:1},step)
        subset(rows[step]["player"],{740:0,741:0,742:0,743:0,744:0,747:0},step+" studio isolation")
    require(rows["queue_second"]["ms"]-rows["queue_first"]["ms"]>=1400,"queue did not advance naturally")
    require(rows["queue_finished"]["ms"]-rows["queue_second"]["ms"]>=800,"queue did not finish naturally")


def verify_transcript(root, report, rows, owners):
    raw = checked(root,report.get("transcript"))
    lines = raw.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    commands = report.get("commands")
    require(replies and replies[0] == dict(ready=True,apartment="MTA",api="System.Windows.Automation"),"repeat UIA client missing")
    require(isinstance(commands,list) and 1<=len(commands)<=256 and len(lines)==len(commands)+1,"repeat UIA transcript count differs")
    by_label = {}
    for i,command in enumerate(commands,1):
        label,request = command.get("label"),command.get("request",{})
        require(isinstance(label,str) and label not in by_label and command.get("ordinal")==i
                and command.get("response_bytes")==len(lines[i])
                and command.get("response_sha256")==sha256(lines[i]).hexdigest(),"repeat UIA result identity differs")
        by_label[label]=(request,replies[i])
        require(request.get("op") in ("bind","bind-native-settings","invoke","focus","toggle","set-value","node","quit"),
                "unexpected repeat UIA operation")
        if label in ("modal_main_refused","corrupt_toggle_refused"):
            require(replies[i].get("ok") is False and replies[i].get("hresult")==-2147220992,
                    "repeat disabled UIA action was not refused")
        else:
            require(replies[i].get("ok") is True,"repeat UIA command failed")
    require(commands[-1]["request"]==dict(op="quit") and report.get("client_exit")==0,"repeat UIA client did not finish")
    require({label for label in by_label if label.endswith("_checkbox")}=={step+"_checkbox" for step in PANEL_EXPECTED},
            "unexpected unbound repeat checkbox observation")
    for label,owner in owners.items():
        require(by_label["bind_"+label][0]==dict(op="bind",hwnd=owner["hwnd"],pid=owner["pid"]),"repeat UIA main binding differs")
    for step in PANEL_EXPECTED:
        row = rows[step]
        command = row.get("uia_command")
        require(type(command) is int and 1<=command<=len(commands)
                and commands[command-1]["label"]==step+"_checkbox", "repeat panel detached from UIA node")
        request,reply=by_label[step+"_checkbox"]
        require(request==dict(op="node",id="1001"),"repeat checkbox observation operation differs")
        node=reply["result"]
        require(node.get("automation_id")=="1001" and node.get("process_id")==row["pid"]
                and node.get("framework")=="Win32" and node.get("control_type")==50002
                and node.get("name")=="Повтор прослушивания" and node.get("toggle")==row["panel"]["check"]
                and node.get("enabled") == row["panel"]["enabled"]["1001"] and 10015 in node.get("patterns",[]),
                "repeat UIA checkbox/native state differs")
        origin=row["panel"].get("client_origin")
        require(isinstance(origin,list) and len(origin)==2 and all(type(v) is int for v in origin)
                and node.get("bounds")==[origin[0]+20,origin[1]+196,640,28],"repeat UIA checkbox bounds differ")
    for label,identity in (("keyboard_tab_focus","1006"),("data_menu_node","controls.open-playback")):
        request,reply=by_label[label]
        require(request==dict(op="node",id=identity),"repeat focus/menu observation differs")
        node=reply["result"]
        require(node.get("automation_id")==identity and node.get("process_id")==owners["ordinary"]["pid"]
                and node.get("enabled") is True and node.get("offscreen") is False,"repeat focus/menu target unavailable")
        if label=="keyboard_tab_focus":
            require(node.get("focused") is True,"native Tab did not reach Reset")
        else:
            require(node.get("name")=="Повтор прослушивания" and 10000 in node.get("patterns",[]),
                    "direct Data repeat control is not invokable")
            origin=rows["data_menu"].get("client_origin")
            require(isinstance(origin,list) and len(origin)==2 and all(type(v) is int for v in origin)
                    and node.get("bounds")==[origin[0]+275,origin[1]+250,280,38],"direct Data repeat geometry differs")
    expected = action_contract(owners,rows)
    actual = [(c["label"],c["request"]) for c in commands if not c["label"].endswith("_checkbox")]
    require(actual==expected,"repeat UIA actions/order differ")


def action(op, **fields):
    result=dict(op=op,**fields)
    if op in ("focus","invoke","toggle","set-value"):
        result.update(text=fields.get("text",""),number=0)
    return result


def action_contract(owners,rows):
    """Exact cross-process actions; dynamic HWNDs come only from owned observations."""
    expected=[]
    def add(label,op,**fields):
        expected.append((label,action(op,**fields)))
    def bind(label,process):
        add(label,"bind",pid=owners[process]["pid"],hwnd=owners[process]["hwnd"])
    def panel(step,process):
        add(step+"_controls","invoke",id="studio.controls")
        add(step+"_find","invoke",id="controls.find")
        add(step+"_query","set-value",id="controls.find",text=QUERY)
        add(step+"_open","invoke",id="controls.open-playback")
        add(step+"_bind","bind-native-settings",pid=owners[process]["pid"],hwnd=rows[step]["panel"]["hwnd"])
    def close(step,process):
        add(step+"_cancel","invoke",id="1005")
        bind(step+"_main",process)
        add(step+"_close_controls","invoke",id="controls.cancel")
    bind("bind_ordinary","ordinary")
    add("data_controls","invoke",id="studio.controls")
    add("data_find","invoke",id="controls.find")
    add("data_query","set-value",id="controls.find",text=QUERY)
    add("data_exit_search","invoke",id="controls.cancel")
    add("data_group","invoke",id="controls.group.13")
    add("data_menu_node","node",id="controls.open-playback")
    add("data_close","invoke",id="controls.cancel")
    panel("legacy_review","ordinary")
    add("keyboard_focus","focus",id="1001")
    add("keyboard_tab_focus","node",id="1006")
    add("uia_toggle_off","toggle",id="1001")
    bind("modal_main_bind","ordinary")
    add("modal_main_refused","invoke",id="controls.cancel")
    add("modal_panel_bind","bind-native-settings",pid=owners["ordinary"]["pid"],hwnd=rows["legacy_review"]["panel"]["hwnd"])
    add("legacy_import","invoke",id="1003")
    close("legacy","ordinary")
    panel("save_ready","ordinary")
    add("save_import","invoke",id="1003")
    add("blocked_save","invoke",id="1004")
    add("successful_save","invoke",id="1004")
    close("saved","ordinary")
    add("whole_play","invoke",id="studio.play")
    add("off_play","invoke",id="studio.play")
    panel("range_settings","ordinary")
    add("range_toggle","toggle",id="1001")
    add("range_save","invoke",id="1004")
    close("range","ordinary")
    add("source_open","invoke",id="studio.source")
    add("source_pick","invoke",id="source.command.4352")
    add("replacement_play","invoke",id="studio.play")
    bind("bind_restart","restart")
    for step in ("reset_ready","source_ready","cas_ready","corrupt_ready"):
        panel(step,"restart")
        if step=="reset_ready":
            add("reset_draft_action","invoke",id="1006")
            close("reset","restart")
        elif step=="source_ready":
            add("source_import","invoke",id="1003")
            add("changed_source_save","invoke",id="1004")
            close("source","restart")
        elif step=="cas_ready":
            add("cas_toggle","toggle",id="1001")
            add("competing_save","invoke",id="1004")
            close("cas","restart")
        else:
            add("corrupt_toggle_refused","toggle",id="1001")
            add("corrupt_cancel_focus","focus",id="1005")
            close("corrupt","restart")
    add("queue_library","invoke",id="studio.music")
    bind("bind_training","training")
    add("training_play","invoke",id="studio.play")
    add("client_quit","quit")
    return expected


KEYBOARD = (("keyboard_space",32,"panel",1001),("keyboard_tab",9,"panel",1001),
            ("duplicate_f2",113,"main",0),("whole_pause",114,"main",0),("whole_resume",114,"main",0),
            ("whole_stop",115,"main",0),("selection_back",27,"main",0),("source_back",27,"main",0),
            ("replacement_stop",115,"main",0),("queue_back",27,"main",0),("music_back",27,"main",0))
CLICKS = (("selection_clear",776,312),("selection_middle",55,203),("range_play",427,86),
          ("range_pause",552,86),("range_resume",552,86),("selection_all",776,268),
          ("all_play",427,86),("range_stop",654,86),("queue_open",735,32),("queue_play",780,472))


def verify_actions(report, rows, owners):
    keyboard=report.get("keyboard",[])
    require([(r.get("label"),r.get("key"),r.get("target"),r.get("control_id")) for r in keyboard]==list(KEYBOARD),
            "repeat keyboard route/order differs")
    for row in keyboard:
        process="restart" if row["label"] in ("queue_back","music_back") else "ordinary"
        require(row.get("pid")==owners[process]["pid"] and row.get("main_hwnd")==owners[process]["hwnd"]
                and row.get("physical") is False and row.get("message")==("PostMessage/WM_KEYDOWN/WM_KEYUP" if row["target"]=="panel" else "WM_KEYDOWN/WM_KEYUP"),
                "repeat keyboard escaped its owned process")
        hwnd=rows["legacy_review"]["panel"]["child_hwnds"]["1001"] if row["target"]=="panel" else owners[process]["hwnd"]
        require(row.get("hwnd")==hwnd,"repeat keyboard target HWND differs")
    clicks=report.get("clicks",[])
    require([(r.get("label"),r.get("x"),r.get("y")) for r in clicks]==list(CLICKS),"repeat pointer route/order differs")
    for row in clicks:
        owner=owners["restart" if row["label"].startswith("queue_") else "ordinary"]
        require(row.get("pid")==owner["pid"] and row.get("hwnd")==owner["hwnd"] and row.get("physical") is False,
                "repeat pointer escaped owned window")
    drop=report.get("document_drop")
    require(drop==dict(pid=owners["ordinary"]["pid"],hwnd=owners["ordinary"]["hwnd"],message=0x8157,
                      fixture=1,source_sha256=sha256(MIDI_B).hexdigest(),ordinary_dropfiles=True,
                      ready_observation="replacement_ready",result=1),
            "repeat replacement did not use bounded ordinary document fixture")
    holds=report.get("holds",[])
    expected=(("whole_paused","whole_pause_held",250),("whole_stopped","whole_stop_held",HOLD_MS),
              ("off_finished","off_held",HOLD_MS),("range_paused","range_pause_held",250),
              ("document_replaced","replacement_held",HOLD_MS),("restart_no_autoplay","restart_held",HOLD_MS),
              ("queue_finished","queue_held",HOLD_MS),("training_finished","training_held",HOLD_MS))
    require([(r.get("from"),r.get("to"),r.get("minimum_ms")) for r in holds]==list(expected),"repeat idle/pause hold coverage differs")
    require(all(type(r.get("samples")) is int and 2<=r["samples"]<=160 and r.get("unchanged") is True for r in holds),
            "repeat idle hold did not continuously observe stable state")
