"""Independent L04→L06 native readback, including exact sidecar and preview pixels."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import subprocess
import zlib

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from metadata_details_receipt import (INITIAL_TITLES, button, card_surface, digest, index_state,
    library_surface, ordinary_launch_args, source_binding as metadata_sources)
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import FLAGS as PERSONAL_FLAGS, ROOT, checked_binary, source_tree, skill_bytes
from versions_resume_receipt import capture_pixels, owned_surface, source_state, stale_refusal

SCHEMA = "pianino.cover-details.native.v1"
PROCESS = ("cover-details-first", "cover-details-reopened")
COVER, DETAILS = "library.cover.", "library.details."
TITLE = "Черновик названия"
LINK = "https://example.invalid/cover.png"
FLAGS = (*PERSONAL_FLAGS, "transport_started", "user_profile_modified", "native_manual_narrator",
         "system_clipboard_used", "online_request_sent")
METRICS = (190, 191, 192, 193, 198, 230, 235, 263, 295, 298, 301, 302, 304)
CAPTURES = {"cover-file-preview-880x520.png": "file-preview", "cover-hide-preview-880x520.png": "hide-preview"}
EXTRA_SOURCES = tuple("rust/crates/neon/src/"+name for name in (
    "win/music/covers.rs", "win/music/covers/accessibility.rs", "win/music/covers/online.rs", "win/accessibility/covers.rs",
    "canvas/covers.rs", "canvas/covers/online.rs", "bundle/covers.rs", "bundle/covers/tests.rs", "win/music/codec.rs",
    "win/music/codec/wic.rs", "win/music/codec/tests.rs", "win/document.rs", "network.rs")) + tuple(
    "rust/baseline/tools/"+name for name in ("cover_details_window.py", "cover_details_receipt.py", "test_cover_details_receipt.py"))


def source_binding(commit):
    rows = metadata_sources(commit)
    names = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name not in names:
            raw = (ROOT/name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit+":"+name], cwd=ROOT), "uncommitted L06 source: "+name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            names.add(name)
    return rows


def bitmap():
    """A solid red, one-pixel codec fixture; no external artwork."""
    return b"BM" + struct.pack("<IHHI", 58, 0, 0, 54) + struct.pack("<IiiHHIIIIII", 40, 1, 1, 1, 24, 0, 4, 0, 0, 0, 0) + b"\0\0\xff\0"


def normalized_pixel(raw):
    require(24 <= len(raw) <= 8192 and raw.startswith(b"\x89PNG\r\n\x1a\n"), "L06 invalid normalized PNG")
    at, size, payload, ended = 8, None, bytearray(), False
    while at + 12 <= len(raw):
        length = struct.unpack_from(">I", raw, at)[0]
        kind, data = raw[at+4:at+8], raw[at+8:at+8+length]
        require(at+12+length <= len(raw), "L06 truncated PNG")
        require(zlib.crc32(kind+data) & 0xffffffff == struct.unpack_from(">I", raw, at+8+length)[0], "L06 PNG CRC")
        at += length+12
        if kind == b"IHDR":
            require(size is None and len(data) == 13, "L06 PNG header order")
            width, height, depth, color, compression, filtering, interlace = struct.unpack(">IIBBBBB", data)
            require((width, height, depth, compression, filtering, interlace) == (1, 1, 8, 0, 0, 0)
                    and color in (2, 6), "L06 normalized pixel dimensions/format")
            size = 3 if color == 2 else 4
        elif kind == b"IDAT":
            require(size is not None, "L06 PNG payload before header")
            payload.extend(data)
        elif kind == b"IEND":
            require(not data and at == len(raw), "L06 PNG trailing data")
            ended = True; break
        else:
            require(kind[0] & 0x20 and size is not None, "L06 unsupported PNG critical chunk")
    require(ended and payload and size is not None, "L06 incomplete PNG")
    stream = zlib.decompressobj()
    pixels = stream.decompress(bytes(payload), size+2)
    require(len(pixels) == size+1 and stream.eof and not stream.unused_data and not stream.unconsumed_tail
            and pixels[0] <= 4, "L06 PNG scanline bounds")
    # For one pixel, every filter's left/upper predictors are zero.
    require(pixels[1:4] == b"\xff\0\0" and (size == 3 or pixels[4] == 255), "L06 normalized fixture changed color/alpha")


def cover_choice(raw, mode):
    require(mode in ("manual", "hidden") and 81 <= len(raw) <= 8300 and raw[:8] == b"PNCOVER1"
            and raw[8:16] == struct.pack("<Q", 43) and raw[16:48] == sha256(fixture_bytes()).digest()
            and sha256(raw[:-32]).digest() == raw[-32:], "L06 cover identity/checksum")
    if mode == "hidden": require(raw[48:-32] == b"\x02", "L06 hidden sidecar contains a different choice")
    else:
        require(raw[48] == 1, "L06 file choice is not manual")
        normalized_pixel(raw[49:-32])


def cover_surface(nodes, current, candidate, dirty, title=TITLE):
    require(not any(key.startswith((DETAILS, "library.action.", "library.song.", COVER+"online.")) for key in nodes),
            "L06 hidden parent/online actions exposed")
    for name in ("file", "clipboard", "hide", "automatic", "archive", "search", "link", "cancel"):
        button(nodes, COVER+name)
    button(nodes, COVER+"apply", enabled=dirty)
    def description(mode): return {"auto": ("Авто", "нет"), "manual": ("Вручную", "есть"), "hidden": ("Скрыта", "нет")}[mode]
    a, b = description(current); c, d = description(candidate)
    require(nodes.get(COVER+"current", {}).get("name") == f"Сохранённая обложка: {a}. Изображение: {b}."
            and nodes.get(COVER+"preview", {}).get("name") == f"Предпросмотр обложки: {c}. Изображение: {d}. {'Есть неприменённый выбор' if dirty else 'Выбор не изменён'}.", "L06 current/candidate state differs")
    require(nodes.get(COVER+"summary", {}).get("name") == "Обложка композиции: "+title
            and "Черновик сведений сохранён. Обложка применяется отдельно." in nodes[COVER+"summary"].get("help", ""),
            "L06 lost metadata parent/source title")
    require("Отмена сведений не отменит эту обложку." in nodes[COVER+"apply"].get("help", ""), "L06 save scope unclear")


def online_surface(nodes, direct, value):
    require(not any(key.startswith(DETAILS) for key in nodes) and COVER+"apply" not in nodes
            and "library.action.details" not in nodes, "L06 online view exposed hidden actions")
    count = 1 if direct else 3
    for index in range(count):
        node = button(nodes, COVER+f"online.field.{index}", 10002)
        require(node.get("value") == (value if index == 0 else "") and node.get("value_readonly") is False,
                "L06 actual online ValuePattern differs")
    button(nodes, COVER+"online.submit", enabled=bool(value))
    button(nodes, COVER+"online.cancel")
    button(nodes, COVER+"online.choose", enabled=False)
    require(not any(key.startswith(COVER+"online.result.") for key in nodes), "L06 unexpectedly fetched search results")
    if direct:
        button(nodes, COVER+"online.direct"); button(nodes, COVER+"online.page")
        require(COVER+"online.field.1" not in nodes, "L06 link view has stale search fields")


ACTIONS, BOUNDARIES, STATES = {}, {}, {}
def action(label, op="invoke", identity=None, *, text="", key=None, step=None, view=None, persisted=None):
    require(label not in ACTIONS, "duplicate L06 recipe label")
    request = dict(op=op)
    if identity is not None: request["id"] = identity
    if op in ("invoke", "focus", "select", "set-value"): request.update(text=text, number=0)
    if key is not None: request["key"] = key
    if op == "retained-set-value": request["text"] = text
    ACTIONS[label] = request
    if step is not None:
        BOUNDARIES[step] = label; STATES[step] = dict(view=view, persisted=persisted)

def metadata(dirty=False, field=None, value=None): return ("metadata", dirty, field, value)
def cover(current="auto", candidate="auto", dirty=False, title=TITLE): return ("cover", current, candidate, dirty, title)

action(PROCESS[0]+"-bind", "bind", step="home", view=("home",))
action("open-library", identity="home.music")
action("filter", "set-value", "library.search", text=".mid")
action("select-first", "select", "library.song.43", step="selected", view=("library",))
action("open-details", identity="library.action.details", step="metadata-open", view=metadata())
action("edit-title", identity=DETAILS+"title", step="title-editor", view=metadata(field="title", value=INITIAL_TITLES[0]))
action("type-title", "set-value", DETAILS+"value", text=TITLE, step="title-value", view=metadata(field="title", value=TITLE))
action("keep-parent-value", "keep", DETAILS+"value", key="parent-value")
action("apply-title-draft", identity=DETAILS+"title", step="draft-ready", view=metadata(True))
action("keep-parent-save", "keep", DETAILS+"save", key="parent-save")
action("open-cover", identity=DETAILS+"cover", step="cover-first", view=cover())
action("stale-parent-value", "retained-set-value", key="parent-value", text="MUST NOT APPLY")
action("stale-parent-save", "retained-invoke", key="parent-save", step="parent-refused", view=cover())
action("preview-file", identity=COVER+"file", step="file-preview", view=cover(candidate="manual", dirty=True))
action("keep-cover-apply", "keep", COVER+"apply", key="cover-apply")
action("replace-candidate", identity=COVER+"hide")
action("stale-cover-apply", "retained-invoke", key="cover-apply", step="candidate-refused", view=cover(candidate="hidden", dirty=True))
action("preview-file-again", identity=COVER+"file", step="file-again", view=cover(candidate="manual", dirty=True))
action("cancel-file", identity=COVER+"cancel", step="file-cancelled", view=metadata(True))
action("open-paste-cover", identity=DETAILS+"cover", step="cover-paste", view=cover())
action("preview-clipboard", identity=COVER+"clipboard", step="clipboard-preview", view=cover(candidate="manual", dirty=True))
action("focus-clipboard-cancel", "focus", COVER+"cancel", step="clipboard-cancelled", view=metadata(True))
action("open-search-cover", identity=DETAILS+"cover", step="cover-search", view=cover())
action("open-search", identity=COVER+"search", step="search-open", view=("online", False, TITLE))
action("type-search", "set-value", COVER+"online.field.0", text="Original fixture", step="search-value", view=("online", False, "Original fixture"))
action("keep-search-value", "keep", COVER+"online.field.0", key="search-value")
action("cancel-search", identity=COVER+"online.cancel")
action("open-link", identity=COVER+"link", step="link-open", view=("online", True, ""))
action("stale-search-value", "retained-set-value", key="search-value", text="MUST NOT APPLY", step="link-refused", view=("online", True, ""))
action("type-link", "set-value", COVER+"online.field.0", text=LINK, step="link-value", view=("online", True, LINK))
action("cancel-link", identity=COVER+"online.cancel", step="link-cancelled", view=cover())
action("preview-save-file", identity=COVER+"file", step="save-preview", view=cover(candidate="manual", dirty=True))
action("save-cover", identity=COVER+"apply", step="cover-saved", view=metadata(True), persisted="manual")
action("cancel-metadata", identity=DETAILS+"back", step="metadata-cancelled", view=("library",), persisted="manual")
action("open-second-details", identity="library.action.details", step="second-metadata", view=metadata(), persisted="manual")
action("open-stored-cover", identity=DETAILS+"cover", step="stored-cover", view=cover("manual", "manual", title=INITIAL_TITLES[0]), persisted="manual")
action("preview-hide", identity=COVER+"hide", step="hide-preview", view=cover("manual", "hidden", True, INITIAL_TITLES[0]), persisted="manual")
action("save-hidden-cover", identity=COVER+"apply", step="hidden-saved", view=metadata(), persisted="hidden")
action("leave-hidden-details", identity=DETAILS+"back", step="hidden-return", view=("library",), persisted="hidden")
action(PROCESS[1]+"-bind", "bind", step="restart-home", view=("home",), persisted="hidden")
action("restart-library", identity="home.music")
action("restart-filter", "set-value", "library.search", text=".mid")
action("restart-select", "select", "library.song.43", step="restart-selected", view=("library",), persisted="hidden")
action("restart-details", identity="library.action.details", step="restart-metadata", view=metadata(), persisted="hidden")
action("restart-cover", identity=DETAILS+"cover", step="restart-cover", view=cover("hidden", "hidden", title=INITIAL_TITLES[0]), persisted="hidden")
action("client_quit", "quit")
STEPS = tuple(BOUNDARIES)


def surface(nodes, state):
    view = state["view"]
    if view[0] == "home": button(nodes, "home.music")
    elif view[0] == "library": library_surface(nodes, marked=(43,))
    elif view[0] == "cover": cover_surface(nodes, *view[1:])
    elif view[0] == "online": online_surface(nodes, *view[1:])
    else:
        _, dirty, field, value = view
        card_surface(nodes, dirty=dirty, checked_count=0, titles=(TITLE if dirty else INITIAL_TITLES[0],), tags=[], field=field, value=value)
        require(not any(key.startswith(COVER) for key in nodes), "L06 child remained over metadata")
        if field is None: button(nodes, DETAILS+"cover")


def command_contract(commands, rows):
    require([row["label"] for row in commands if row["request"]["op"] != "snapshot"] == list(ACTIONS), "L06 native action order")
    attempts, previous = {}, None
    for row in commands:
        label, request = row["label"], row["request"]
        if request["op"] == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(match is not None and match[1] in STATES and request == dict(op="snapshot")
                    and int(match[2]) == attempts.get(match[1], 0) < 20 and previous == BOUNDARIES[match[1]], "L06 snapshot boundary")
            attempts[match[1]] = int(match[2])+1
        else:
            expected = ACTIONS[label]
            require(request["op"] == expected["op"], "L06 changed operation")
            if request["op"] == "bind":
                require(set(request) == {"op", "pid", "hwnd"} and all(type(request[k]) is int and request[k] > 0 for k in ("pid", "hwnd")), "L06 bind payload")
            else: require(request == expected and ("number" not in request or type(request["number"]) is int), "L06 action payload")
            previous = label
    require([row["step"] for row in rows] == list(STEPS), "L06 observation order")
    last = 0
    for row in rows:
        step, ordinal = row["step"], row["command"]
        require(type(ordinal) is int and last < ordinal <= len(commands), "L06 reused observation")
        entry = commands[ordinal-1]
        prior = [r["label"] for r in commands[:ordinal-1] if r["request"]["op"] != "snapshot"]
        require(entry["request"] == dict(op="snapshot") and entry["label"].startswith(step+"-snapshot-")
                and not any(r["label"].startswith(step+"-snapshot-") for r in commands[ordinal:]) and prior[-1] == BOUNDARIES[step], "L06 moved observation")
        last = ordinal


def preview_pixels(raw, nodes, current_red, candidate_red):
    _, _, rgb = png_pixels(raw, (880, 520))
    ox, oy, _, _ = nodes["pianino.studio"]["bounds"]
    for identity, red in ((COVER+"current", current_red), (COVER+"preview", candidate_red)):
        x, y, w, h = nodes[identity]["bounds"]
        left, top, right, bottom = round(x-ox)+10, round(y-oy)+10, round(x+w-ox)-10, round(y+h-oy)-10
        require(0 <= left < right <= 880 and 0 <= top < bottom <= 520, "L06 preview capture bounds")
        count = sum(rgb[(row*880+col)*3:(row*880+col)*3+3] == b"\xff\0\0" for row in range(top, bottom) for col in range(left, right))
        ratio = count / ((right-left)*(bottom-top))
        require(ratio > .8 if red else ratio < .01, "L06 current/candidate pixels were not distinct")


def verify(root, commit):
    root = Path(root); report = parse_json((root/"check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("source_files") == source_binding(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 2 and report.get("cleanup_errors") == [] and "failure" not in report
            and report.get("synthetic_bank") is True and report.get("fixture_file_picker") is True and report.get("fixture_clipboard") is True
            and report.get("fixture_clocked_output") is True and report.get("picker_environment_fixture") is True
            and 0 < report.get("elapsed_ms", 0) <= 240000 and all(report.get(key) is False for key in FLAGS), "L06 source/completion/scope")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    inventory = {"focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json", "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json", "cover-fixture.bmp"}
    inventory.update("index-"+step+".pnlib" for step in STEPS)
    inventory.update("cover-"+step+".pncover" for step in STEPS if STATES[step]["persisted"])
    require(len(files) == len(report["files"]) and set(files) == inventory, "L06 retained inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes() and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["cover-fixture.bmp"] == bitmap(), "L06 source/profile/codec fixture changed")
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("midi_sha256") == digest(fixture_bytes())
            and inputs.get("synthetic_bank") is True and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and inputs.get("network_inputs") is False, "L06 binary inputs")
    checked_binary(root.parent/"bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent/"bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners = report["processes"]
    require([o["label"] for o in owners] == list(PROCESS) and len({o["pid"] for o in owners}) == 2 and len(report["launch_attempts"]) == 2
            and report["process_exits"] == [dict(label=o["label"], pid=o["pid"], code=0) for o in owners], "L06 process ownership/exits")
    for owner, launch in zip(owners, report["launch_attempts"]):
        require(launch["pid"] == owner["pid"] and launch["args"] == owner["args"] and launch["label"] == owner["label"]
                and launch["ci_bank_fixture"] == CI_BANK_FIXTURE, "L06 ordinary launch")
        ordinary_launch_args(owner["args"], owners[0]["args"])
    commands, observations = report["commands"], report["observations"]
    command_contract(commands, observations)
    lines = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    require(len(replies) == len(commands)+1 and replies[0] == report["client"] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client_exit") == 0, "L06 actual MTA transcript")
    owner, snapshots, retained = None, {}, {}
    for ordinal, (command, reply, line) in enumerate(zip(commands, replies[1:], lines[1:]), 1):
        require(command["ordinal"] == ordinal and command["response_bytes"] == len(line) and command["response_sha256"] == digest(line), "L06 response transcript binding")
        request, result = command["request"], reply.get("result")
        op = request["op"]
        if op.startswith("retained-"):
            require(request["key"] in retained and retained[request["key"]].get("retained_value" if op == "retained-set-value" else "retained_invoke") is True,
                    "L06 stale provider not captured alive")
            stale_refusal(reply)
        elif op == "snapshot" and not reply.get("ok"): stale_refusal(reply)
        else:
            require(reply.get("ok") is True, "L06 actual action failed")
            if op == "bind":
                owner = next((o for o in owners if o["pid"] == request["pid"] and o["hwnd"] == request["hwnd"]), None)
                require(owner is not None and result.get("process_id") == owner["pid"] and result.get("native_window_handle") == owner["hwnd"], "L06 bind response")
            elif op == "snapshot":
                require(owner is not None, "L06 unbound snapshot")
                snapshots[ordinal] = tree(result, owner["pid"]); owned_surface(snapshots[ordinal], owner)
            elif op == "keep":
                require(owner is not None and result.get("process_id") == owner["pid"] and result.get("automation_id") == request["id"] and result.get("enabled") is True,
                        "L06 retained wrong element")
                retained[request["key"]] = result
            else: require(result is True, "L06 action not applied")
    by_step = {}
    for row in observations:
        step = row["step"]; state = STATES[step]; nodes = snapshots[row["command"]]
        owner = next(o for o in owners if o["label"] == row["process"])
        require(row["pid"] == owner["pid"] and row["hwnd"] == owner["hwnd"] and row["size"] == [880, 520], "L06 observation owner")
        geometry(nodes, [880, 520]); source_state(observations[0], row); surface(nodes, state)
        parsed = index_state(files["index-"+step+".pnlib"], files["index-home.pnlib"], "initial")
        source_path = parsed["rows"][0]["path"]
        if state["view"][0] in ("cover", "online"):
            require(nodes[COVER+"summary"].get("help", "").startswith("Исходный файл: "+source_path+". "),
                    "L06 source path changed under the retained draft")
        elif state["view"][0] == "metadata":
            require(nodes[DETAILS+"summary"].get("help", "").endswith("Имя исходного файла: "+source_path),
                    "L06 parent source path changed after return")
        values = row["cover_metrics"]
        require(set(values) == {str(k) for k in METRICS} and all(type(v) is int for v in values.values()), "L06 metric inventory")
        if state["view"][0] != "home":
            require(values["191"] == values["192"] == 3 and values["193"] == 1 and values["263"] == 43 and values["198"] == values["298"] == 0,
                    "L06 changed source selection/filter or left background work")
        name = "cover-"+step+".pncover"
        if state["persisted"]:
            require(row["cover_choice"] == dict(exists=True, name="43-"+digest(fixture_bytes())+".pncover", sha256=digest(files[name])), "L06 cover publication boundary")
            cover_choice(files[name], state["persisted"])
        else: require(row["cover_choice"] == dict(exists=False), "L06 wrote cancelled candidate")
        by_step[step] = (row, nodes)
    focus = next(row for row in commands if row["label"] == "focus-clipboard-cancel")
    owner = owners[0]
    require(report["owned_keys"] == [dict(step="clipboard-cancel", key=27, physical=False, pid=owner["pid"], hwnd=owner["hwnd"], process=owner["label"],
        command=focus["ordinal"], messages=[[0x100, 27, 1], [0x101, 27, 1 | (1 << 30) | (1 << 31)]])], "L06 actual owned Escape")
    require([c["file"] for c in report["captures"]] == list(CAPTURES), "L06 capture inventory")
    for capture in report["captures"]:
        row, nodes = by_step[CAPTURES[capture["file"]]]
        require(capture["step"] == row["step"] and capture["command"] == row["command"] and capture["pid"] == row["pid"] and capture["capture_hwnd"] == row["hwnd"], "L06 capture boundary/owner")
        raw = checked(root, capture); capture_pixels(raw, capture)
        preview_pixels(raw, nodes, row["step"] == "hide-preview", row["step"] == "file-preview")
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"], native_processes=2,
        parent_draft_retained=True, metadata_cancel_preserves_separate_cover=True, stale_parent_candidate_and_online_value_refused=True,
        file_and_clipboard_cancel_preserved=True, owned_escape_return=True, current_and_candidate_pixels_distinct=True,
        hidden_choice_persisted_after_restart=True, no_network_request=True, source_files_preserved=True, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path); parser.add_argument("commit"); parser.add_argument("--output", type=Path)
    args = parser.parse_args(); result = verify(args.root, args.commit)
    raw = json.dumps(result, ensure_ascii=False, indent=2)+"\n"
    if args.output:
        with args.output.open("w", encoding="utf-8", newline="\n") as stream: stream.write(raw)
    print(raw, end="")

if __name__ == "__main__": main()
