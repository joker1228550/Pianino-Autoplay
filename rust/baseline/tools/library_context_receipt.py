"""Independent L02 menu transcript, owned input, source and storage readback.

This receipt establishes native application messages and UIA behavior only.
It does not claim physical input, audible Listen, or complete R2 acceptance.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from metadata_details_receipt import (FLAGS, INITIAL_TITLES, button, card_surface, digest,
    ordinary_launch_args, source_binding as metadata_sources)
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import ROOT, checked_binary, source_tree, skill_bytes
from versions_resume_receipt import capture_pixels, owned_surface, source_state, stale_refusal

SCHEMA = "pianino.library-context.native.v1"
CONTEXT, DETAILS = "library.context.", "library.details."
PROCESS = ("context-first", "context-reopened", "context-clear-reopened")
SET_TITLE = "Проверка показанного списка"
SET_QUERY = "Original nine-note exercise"
CAPTURES = {"context-group-edit-880x520.png": "group-edit", "context-persisted-group-880x520.png": "restart-menu"}
METRICS = (190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 230, 231, 232, 233, 234, 235, 236, 263,
           240, 241, 242, 244, 245, 246, 261, 262, 267, 268, 269,
           210, 211, 212, 213, 214, 215, 219, 220, 221, 222, 223)
EXTRA_SOURCES = tuple("rust/crates/neon/src/" + name for name in (
    "win/music/context.rs", "win/accessibility/music_context.rs", "canvas/music/context.rs", "win/playlist.rs",
    "win/playlist/reader.rs", "win/accessibility/playlist.rs", "canvas/playlist.rs", "queue.rs",
    "queue/transaction.rs", "queue_work.rs", "win/document.rs", "win/document/loading.rs", "win/workspace.rs",
    "collection.rs", "collection/tests.rs", "library.rs", "win/music/sets.rs", "canvas/sets.rs")) + tuple(
    "rust/baseline/tools/" + name for name in ("library_context_window.py", "library_context_receipt.py", "test_library_context_receipt.py")) + (
    "rust/baseline/tools/fixtures/c12-library-clear-observation.json",)


def source_binding(commit):
    rows = metadata_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted L02 source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def decode_index(raw):
    require(type(raw) is bytes and 56 <= len(raw) <= 16384 and sha256(raw[:-32]).digest() == raw[-32:],
            "L02 library checksum/bounds")
    body, at = raw[:-32], 0
    def take(count):
        nonlocal at
        require(0 <= count <= len(body) - at, "L02 truncated index")
        value, at = body[at:at+count], at+count
        return value
    def number(fmt): return struct.unpack("<"+fmt, take(struct.calcsize("<"+fmt)))[0]
    def text(): return take(number("I")).decode("utf-8", "strict")
    portable = body.startswith(b"PNMUSIC5")
    if portable: take(8)
    header = take(8)
    require(header in (b"PNMUSIC1", b"PNMUSIC3") and (number("Q"), number("I"), number("I")) == (46, 3, 0),
            "L02 menu changed library records/metadata format")
    rows = []
    for identity in (43, 44, 45):
        ident, favorite, source = number("Q"), number("B"), take(32).hex()
        require(ident == identity and favorite in (0, 1), "L02 ordered identity/favorite")
        rows.append(dict(id=ident, favorite=bool(favorite), digest=source, title=text(), path=text()))
    collection, excluded = None, False
    if header == b"PNMUSIC3":
        require((number("I"), number("Q"), number("I"), number("Q")) == (0, 2, 1, 1)
                and text() == SET_TITLE, "L03 changed unrelated metadata or collection identity")
        count = number("I")
        require(count <= 2, "L03 unexpected collection size")
        collection = tuple(number("Q") for _ in range(count))
        require(collection in ((), (43, 44), (44,)), "L03 changed hidden collection memberships")
        undo = number("Q")
        if undo:
            require(undo == 1 and (number("Q"), number("I"), number("Q"), number("I")) == (0, 1, 43, 0),
                    "L03 undo does not own exactly the shown original record")
            excluded = True
    require(at == len(body), "L02 unexpected index content")
    return dict(portable=portable, rows=rows, collection=collection, excluded=excluded)


def index_state(raw, initial, favorite, collection=None, excluded=False):
    parsed, seed = decode_index(raw), decode_index(initial)
    require(type(favorite) is bool, "L02 unexpected favorite stage")
    if not favorite: require(raw == initial, "L02 navigation wrote the library")
    require(parsed["collection"] == collection and parsed["excluded"] is excluded,
            "L03 shown-list clear changed a hidden member or its undo")
    for index, row in enumerate(parsed["rows"]):
        original = seed["rows"][index]
        path, old = PureWindowsPath(row["path"]), PureWindowsPath(original["path"])
        resolved = path if path.is_absolute() else old.parent / path
        require(old.is_absolute() and ".." not in path.parts and resolved == old
                and (path.is_absolute() or parsed["portable"])
                and row["title"] == original["title"] == INITIAL_TITLES[index]
                and row["favorite"] is (favorite and index < 2)
                and row["digest"] == original["digest"] == digest((fixture_bytes(), variant_bytes(), CORRUPT_MIDI)[index]),
                "L02 menu affected a different record or source")
    return parsed


def queue_state(raw, ids):
    require(type(raw) is bytes and len(raw) == 62+41*len(ids) and raw[:8] == b"PNQUEUE1"
            and sha256(raw[:-32]).digest() == raw[-32:], "L02 queue envelope/checksum")
    require(struct.unpack_from("<IQQBB", raw, 8) == (len(ids), 0, 0, 0, 0), "L02 menu started/reordered queue transport")
    for number, identity in enumerate(ids):
        offset = 30+41*number
        require(identity == 43 and struct.unpack_from("<Q", raw, offset)[0] == identity
                and raw[offset+8:offset+40].hex() == digest(fixture_bytes()) and raw[offset+40] == 100,
                "L02 queue source identity/speed differs")


LABELS = {"open": "Открыть в Студии", "listen": "Прослушать", "game": "Игра и MP3  ›",
    "queue": "Очередь прослушивания  ›", "edit": "Изменить  ›", "locate": "Найти исходный файл…",
    "remove": "Убрать из моей музыки…", "close": "Закрыть меню", "rename": "Переименовать…",
    "number": "Нумерованные названия…", "tags": "Теги  ›", "move-set": "Перенести в подборку…",
    "verify": "Отметить «Проверено»", "cover": "Обложка…", "up": "Переместить выше",
    "down": "Переместить ниже", "details": "Сведения…", "back": "‹ Назад",
    "add-tags": "Добавить теги…", "remove-tags": "Убрать теги…", "replace-tags": "Заменить теги…",
    "insert": "Играть следующими", "append": "Добавить в конец", "remove-queue": "Убрать из очереди",
    "show-queue": "Открыть очередь и длительность"}
PAGES = {"root": ("Действия с композицией", ("open", "listen", "game", "queue", "favorite", "edit", "locate", "remove", "close")),
    "edit": ("Изменить", ("rename", "number", "tags", "move-set", "verify", "cover", "up", "down", "details", "back", "close")),
    "tags": ("Теги", ("add-tags", "remove-tags", "replace-tags", "back", "close")),
    "queue": ("Очередь прослушивания", ("insert", "append", "remove-queue", "show-queue", "back", "close"))}


def menu_surface(nodes, state):
    page, selected = state["view"], state["selected"]
    heading, items = PAGES[page]
    require({key for key in nodes if key.startswith(CONTEXT)} == {CONTEXT+name for name in (*items, "summary")}
            and not any(key.startswith(("library.action.", "library.song.", DETAILS, "playlist.")) or key in ("library.list", "library.search")
                        for key in nodes), "L02 menu exposes hidden/replaced controls")
    single = len(selected) == 1
    disabled = set()
    if page == "root": disabled = {"locate"} | (set() if single else {"open", "listen", "game"})
    if page == "edit": disabled = {"move-set", "up", "down"} | ({"number"} if single else {"rename", "cover"})
    if page == "queue" and (not single or not state["queue"]): disabled = {"remove-queue"}
    expected_focus = next(item for item in items if item not in disabled)
    for item in items:
        node = button(nodes, CONTEXT+item, enabled=item not in disabled)
        name = LABELS.get(item)
        if item == "favorite": name = "Убрать из избранного" if state["favorite"] and set(selected) <= {43, 44} else "В избранное"
        require(node.get("control_type") == 50000 and node.get("name") == name and node.get("focused") is (item == expected_focus)
                and type(node.get("help")) is str and bool(node["help"]), "L02 menu label/focus/help differs: " + item)
        if item in ("up", "down"):
            require("сбросьте поиск и фильтры" in node["help"], "L02 filtered reordering has no visible explanation")
    title = INITIAL_TITLES[selected[0]-43] if single else "Выбрано композиций: 2"
    source = "Источник доступен; версия проверяется при открытии." if single else "Одиночные команды недоступны для группы."
    summary = nodes[CONTEXT+"summary"]
    require(summary.get("name") == heading+". "+title and summary.get("help") ==
            f"Выбрано: {len(selected)}. Проверено пользователем: 0. {source}", "L02 source/selection/review summary differs")


def surface(nodes, state):
    view = state["view"]
    if state.get("clear") is not None:
        clear_surface(nodes, state)
        return
    if view in PAGES:
        menu_surface(nodes, state); return
    require(not any(key.startswith(CONTEXT) for key in nodes), "L02 menu remained after leaving its visit")
    if view == "home":
        button(nodes, "home.music"); return
    if view == "field":
        card_surface(nodes, dirty=False, checked_count=0, titles=(INITIAL_TITLES[0],), tags=[], field="title", value=state["value"])
        return
    if view == "playlist":
        button(nodes, "playlist.back")
        button(nodes, "playlist.play", enabled=False)
        require(not any(key.startswith(("library.song.", "library.action.", "playlist.song.")) for key in nodes)
                and nodes.get("playlist.list", {}).get("selection") == [], "L02 removed queue retained a row or library command")
        return
    button(nodes, "library.action.details")
    require(view == "library" and not any(key.startswith((DETAILS, "playlist.")) for key in nodes)
            and nodes.get("library.search", {}).get("value") == ".mid"
            and nodes.get("library.list", {}).get("multiple_selection") is True
            and sorted(nodes["library.list"].get("selection", [])) == ["library.song."+str(i) for i in state["selected"]],
            "L02 lost selected group/filter on return")
    if state.get("focus"):
        require(nodes.get(state["focus"], {}).get("focused") is True, "L02 Escape did not restore previous focus")
    require(button(nodes, "library.action.remove").get("name") == ("Убрать?" if state.get("confirm") else "Убрать"),
            "L02 deletion confirmation changed or survived cancellation")


def clear_surface(nodes, state):
    spec = state["clear"]
    require(not any(key.startswith((CONTEXT, DETAILS, "playlist.")) for key in nodes),
            "L03 clear flow retained an unrelated modal owner")
    if state["view"] in ("sets", "set-name"):
        button(nodes, "library.set.back")
        require("library.list" not in nodes and "library.search" not in nodes,
                "L03 collection picker exposed covered library controls")
        if state["view"] == "set-name":
            require(nodes.get("library.set.name", {}).get("value") == spec["name"],
                    "L03 collection name draft differs")
            button(nodes, "library.set.save", enabled=bool(spec["name"]))
        else:
            button(nodes, "library.set.save")
            if state["collection"] is not None:
                button(nodes, "library.set.row.1")
                button(nodes, "library.set.open")
        return
    require(state["view"] == "clear-library" and nodes.get("library.search", {}).get("value") == spec["query"]
            and {key for key in nodes if key.startswith("library.song.")} ==
                {"library.song."+str(identity) for identity in spec["rows"]}
            and sorted(nodes.get("library.list", {}).get("selection", [])) ==
                ["library.song."+str(identity) for identity in state["selected"]],
            "L03 shown-list filter, hidden member or selected row differs")
    button(nodes, "library.action.arrange")
    if spec["arranging"]:
        require(button(nodes, "library.action.clear").get("name") ==
                ("Подтвердить" if spec["confirmation"] else "Очистить список…"),
                "L03 clear confirmation label differs")
        button(nodes, "library.action.restore", enabled=state["excluded"] and spec["set_id"] == 1)
        if spec["confirmation"]:
            require(nodes.get("screen.status", {}).get("name") ==
                    "Исключить из подборки показанные записи (1)? Скрытые записи, библиотека и файлы сохранятся. Доступна отмена.",
                    "L03 confirmation does not describe the exact visible subset")


# The expected sequence is deliberately independent of Proof.run().
ACTIONS, BOUNDARIES, STATES, EVENTS = {}, {}, {}, {}
def action(label, op="invoke", identity=None, *, text="", key=None):
    request = dict(op=op)
    if identity is not None: request["id"] = identity
    if op in ("invoke", "select", "add-selection", "focus", "set-value"): request.update(text=text, number=0)
    if key is not None: request["key"] = key
    ACTIONS[label] = request
def state(step, view, *, favorite=False, selected=(43, 44), current=44, queue=None, queue_phase=0, focus=None, value=None,
          confirm=False, clear=None, collection=None, excluded=False):
    STATES[step] = dict(view=view, favorite=favorite, selected=selected, current=current, queue=queue, queue_phase=queue_phase,
                       focus=focus, value=value, confirm=confirm, clear=clear, collection=collection, excluded=excluded)
    BOUNDARIES[step] = next(reversed(ACTIONS))
def event(step, kind, before, target, basis=None):
    EVENTS[step] = dict(kind=kind, before=before, target=target, basis=basis)

action(PROCESS[0]+"-bind", "bind"); state("home", "home")
action("open-library", identity="home.music")
action("filter", "set-value", "library.search", text=".mid")
action("select-first", "select", "library.song.43"); action("mark-second", "add-selection", "library.song.44")
action("focus-search", "focus", "library.search"); state("group-ready", "library", focus="library.search")
action("keep-base", "keep", "library.action.favorite", key="base-favorite")
event("apps-group", "key", "keep-base", 0x5d); state("group-root", "root")
action("stale-base", "retained-invoke", key="base-favorite"); state("base-refused", "root")
action("keep-root", "keep", CONTEXT+"favorite", key="root-favorite")
action("group-edit", identity=CONTEXT+"edit"); state("group-edit", "edit")
action("group-tags", identity=CONTEXT+"tags"); state("group-tags", "tags")
action("tags-back", identity=CONTEXT+"back"); state("group-edit-returned", "edit")
action("edit-back", identity=CONTEXT+"back"); state("group-root-returned", "root")
action("stale-root", "retained-invoke", key="root-favorite"); state("submenu-refused", "root")
event("escape-group", "key", "@submenu-refused", 27); state("group-escaped", "library", focus="library.search")
event("pointer-member", "pointer", "@group-escaped", "library.song.44", "group-escaped"); state("group-pointer", "root")
action("keep-pointer", "keep", CONTEXT+"remove", key="pointer-remove")
action("group-favorite", identity=CONTEXT+"favorite"); state("group-favorited", "library", favorite=True, focus="library.song.44")
event("pointer-other", "pointer", "@group-favorited", "library.song.45", "group-favorited")
state("single-pointer", "root", favorite=True, selected=(45,), current=45)
action("stale-pointer", "retained-invoke", key="pointer-remove"); state("row-refused", "root", favorite=True, selected=(45,), current=45)
event("escape-single", "key", "@row-refused", 27); state("single-escaped", "library", favorite=True, selected=(45,), current=45, focus="library.song.45")
ONE = dict(favorite=True, selected=(43,), current=43)
action("select-metadata", "select", "library.song.43"); state("single-ready", "library", focus="library.song.43", **ONE)
event("context-keyboard", "context", "@single-ready", -1); state("single-keyboard", "root", **ONE)
action("single-edit", identity=CONTEXT+"edit"); state("single-edit", "edit", **ONE)
action("rename", identity=CONTEXT+"rename"); state("rename-editor", "field", value=INITIAL_TITLES[0], **ONE)
action("rename-input", "set-value", DETAILS+"value", text="Не сохранять"); state("rename-value", "field", value="Не сохранять", **ONE)
action("cancel-rename", identity=DETAILS+"back"); action("cancel-details", identity=DETAILS+"back"); state("rename-cancelled", "library", **ONE)
event("apps-queue", "key", "@rename-cancelled", 0x5d); state("queue-root", "root", **ONE)
action("queue-menu", identity=CONTEXT+"queue"); state("queue-menu", "queue", **ONE)
action("append", identity=CONTEXT+"append"); state("queue-added", "library", queue=(43,), **ONE)
event("apps-remove-queue", "key", "@queue-added", 0x5d); state("queued-root", "root", queue=(43,), **ONE)
action("queued-menu", identity=CONTEXT+"queue"); state("queued-menu", "queue", queue=(43,), **ONE)
action("remove-queue", identity=CONTEXT+"remove-queue"); state("queue-removed", "playlist", queue=(), **ONE)
QUEUE_CLOSED = dict(ONE, queue=(), queue_phase=0)
action("queue-back", identity="playlist.back"); state("queue-returned", "library", **QUEUE_CLOSED)
event("apps-remove-record", "key", "@queue-returned", 0x5d); state("remove-root", "root", **QUEUE_CLOSED)
action("request-remove", identity=CONTEXT+"remove"); state("remove-confirmation", "library", confirm=True, focus="library.action.remove", **QUEUE_CLOSED)
event("cancel-remove", "key", "@remove-confirmation", 27); state("remove-cancelled", "library", **QUEUE_CLOSED)
action(PROCESS[1]+"-bind", "bind"); state("restart-home", "home", favorite=True, queue=())
action("restart-library", identity="home.music"); action("restart-filter", "set-value", "library.search", text=".mid")
action("restart-first", "select", "library.song.43"); action("restart-second", "add-selection", "library.song.44")
state("restart-selected", "library", favorite=True, queue=())
event("apps-restart", "key", "@restart-selected", 0x5d); state("restart-menu", "root", favorite=True, queue=())
event("escape-restart", "key", "@restart-menu", 27); state("restart-returned", "library", favorite=True, queue=(), focus="library.song.44")

def clear_state(step, view="clear-library", *, collection=None, excluded=False, query="nine-note", rows=(43, 44),
                selected=(43,), current=43, set_id=0, arranging=False, confirmation=False, name=""):
    state(step, view, favorite=True, selected=selected, current=current, queue=(), collection=collection, excluded=excluded,
          clear=dict(query=query, rows=rows, set_id=set_id, arranging=arranging, confirmation=confirmation, name=name))

action("clear-pair-filter", "set-value", "library.search", text="nine-note"); clear_state("clear-pair")
action("clear-open-sets", identity="library.action.sets"); clear_state("clear-picker", "sets")
action("clear-save-set", identity="library.set.save"); clear_state("clear-name", "set-name")
action("clear-set-name", "set-value", "library.set.name", text=SET_TITLE); clear_state("clear-named", "set-name", name=SET_TITLE)
action("clear-create-set", identity="library.set.save"); clear_state("clear-set-saved", "sets", collection=(43, 44))
action("clear-enter-set", identity="library.set.open"); clear_state("clear-set-open", collection=(43, 44), query="", set_id=1)
action("clear-single-filter", "set-value", "library.search", text=SET_QUERY)
action("clear-actions", identity="library.action.arrange")
clear_state("clear-filtered", collection=(43, 44), query=SET_QUERY, rows=(43,), set_id=1, arranging=True)
action("clear-request", identity="library.action.clear")
clear_state("clear-confirmation", collection=(43, 44), query=SET_QUERY, rows=(43,), set_id=1, arranging=True, confirmation=True)
action("clear-confirm", identity="library.action.clear")
clear_state("clear-applied", collection=(44,), excluded=True, query=SET_QUERY, rows=(), selected=(), current=0, set_id=1, arranging=True)
action("clear-show-hidden", "set-value", "library.search", text="")
clear_state("clear-hidden-retained", collection=(44,), excluded=True, query="", rows=(44,), selected=(44,), current=44, set_id=1, arranging=True)
action(PROCESS[2]+"-bind", "bind"); state("clear-restart-home", "home", favorite=True, queue=(), collection=(44,), excluded=True)
action("clear-restart-library", identity="home.music")
clear_state("clear-restart-library", collection=(44,), excluded=True, query="", rows=(43, 44, 45))
action("clear-restart-sets", identity="library.action.sets")
clear_state("clear-restart-picker", "sets", collection=(44,), excluded=True, query="", rows=(43, 44, 45))
action("clear-restart-open", identity="library.set.open")
clear_state("clear-restart-set", collection=(44,), excluded=True, query="", rows=(44,), selected=(44,), current=44, set_id=1)
action("clear-restart-actions", identity="library.action.arrange")
clear_state("clear-restart-actions", collection=(44,), excluded=True, query="", rows=(44,), selected=(44,), current=44, set_id=1, arranging=True)
action("clear-undo", identity="library.action.restore")
clear_state("clear-restored", collection=(43, 44), query="", selected=(44,), current=44, set_id=1, arranging=True)
action("client_quit", "quit")
STEPS = tuple(STATES)


def command_contract(commands, observations):
    require([row.get("label") for row in commands if row.get("request", {}).get("op") != "snapshot"] == list(ACTIONS),
            "L02 native action sequence differs")
    attempts, previous = {}, None
    for ordinal, row in enumerate(commands, 1):
        label, request = row["label"], row["request"]
        require(row.get("ordinal") == ordinal, "L02 command ordinal differs")
        if request.get("op") == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in STATES
                    and int(match[2]) == attempts.get(match[1], 0) < 20 and previous == BOUNDARIES[match[1]],
                    "L02 snapshot/action boundary differs")
            attempts[match[1]] = int(match[2])+1
        else:
            expected = ACTIONS[label]
            if expected["op"] == "bind":
                require(set(request) == {"op", "pid", "hwnd"} and request["op"] == "bind"
                        and all(type(request[key]) is int and request[key] > 0 for key in ("pid", "hwnd")), "L02 bind payload")
            else:
                require(request == expected and ("number" not in request or type(request["number"]) is int), "L02 command payload differs: "+label)
            previous = label
    require([row.get("step") for row in observations] == list(STEPS), "L02 observations reordered/omitted")
    previous = 0
    for row in observations:
        step, ordinal = row["step"], row["command"]
        require(type(ordinal) is int and previous < ordinal <= len(commands)
                and commands[ordinal-1]["label"].startswith(step+"-snapshot-")
                and not any(command["label"].startswith(step+"-snapshot-") for command in commands[ordinal:]),
                "L02 observation is not its final exact snapshot")
        previous = ordinal


def transcript(report, root):
    commands = report["commands"]
    command_contract(commands, report["observations"])
    lines = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    require(len(lines) == len(commands)+1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "L02 actual UIA transcript")
    current, snapshots, kept = None, {}, {}
    for command, reply, line in zip(commands, replies[1:], lines[1:]):
        label, request = command["label"], command["request"]
        require(command["response_bytes"] == len(line) and command["response_sha256"] == digest(line), "L02 transcript bytes/order")
        op, result = request["op"], reply.get("result")
        if op == "snapshot" and not reply.get("ok"):
            stale_refusal(reply); continue
        if op == "retained-invoke":
            require(kept.get(request["key"], {}).get("retained_invoke") is True, "L02 refused command was never captured")
            stale_refusal(reply); continue
        require(reply.get("ok") is True, "L02 native operation failed: "+label)
        if op == "bind":
            current = next((owner for owner in report["processes"] if owner["pid"] == request["pid"] and owner["hwnd"] == request["hwnd"]), None)
            require(current is not None and result.get("process_id") == current["pid"] and result.get("native_window_handle") == current["hwnd"], "L02 actual HWND binding")
        elif op == "snapshot":
            require(current is not None, "L02 unbound snapshot")
            snapshots[command["ordinal"]] = tree(result, current["pid"])
            owned_surface(snapshots[command["ordinal"]], current)
        elif op == "keep":
            require(current is not None and result.get("process_id") == current["pid"] and result.get("automation_id") == request["id"]
                    and result.get("enabled") is True, "L02 retained provider changed")
            kept[request["key"]] = result
        else:
            require(result is True, "L02 operation did not apply")
    return snapshots


def input_events(report, snapshots):
    by_step = {row["step"]: row for row in report["observations"]}
    commands = {row["label"]: row for row in report["commands"]}
    owners = {row["label"]: row for row in report["processes"]}
    fields = {"key": "owned_keys", "pointer": "owned_pointer", "context": "owned_context"}
    for kind, field in fields.items():
        events = report.get(field)
        expected = [(step, value) for step, value in EVENTS.items() if value["kind"] == kind]
        require(type(events) is list and [row.get("step") for row in events] == [step for step, _ in expected], "L02 owned input inventory")
        for row, (step, value) in zip(events, expected):
            before = value["before"]
            ordinal = by_step[before[1:]]["command"] if before.startswith("@") else commands[before]["ordinal"]
            owner = owners[PROCESS[1] if step in ("apps-restart", "escape-restart") else PROCESS[0]]
            require(row.get("command") == ordinal and row.get("physical") is False
                    and all(row.get(key) == owner[key] for key in ("pid", "hwnd")) and row.get("process") == owner["label"], "L02 input ownership/boundary")
            if kind == "key":
                key = value["target"]
                require(row.get("key") == key and row.get("messages") == [[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]], "L02 keyboard messages differ")
            elif kind == "context":
                require(row.get("messages") == [[0x7b, owner["hwnd"], -1]], "L02 standard keyboard context request differs")
            else:
                basis = by_step[value["basis"]]
                nodes = snapshots[basis["command"]]
                target = nodes[value["target"]]
                x, y, width, height = target["bounds"]
                origin = nodes["pianino.studio"]["bounds"]
                point = [int(x+width/2-origin[0]), int(y+height/2-origin[1])]
                packed = point[0] | (point[1] << 16)
                require(row.get("basis") == value["basis"] and row.get("target") == value["target"]
                        and row.get("bounds") == target["bounds"] and target.get("offscreen") is False
                        and row.get("size") == [880, 520] and row.get("point") == point
                        and all(0 <= v < size for v, size in zip(point, (880, 520)))
                        and row.get("messages") == [[0x200, 0, packed], [0x204, 2, packed], [0x205, 0, packed]],
                        "L02 right click was not on the captured owned row")


def metrics(values, state):
    require(set(values) == {str(key) for key in METRICS} and all(type(value) is int for value in values.values()), "L02 metric inventory")
    if state["view"] == "home":
        require(values["190"] == values["210"] == 0 and all(value == -1 for key, value in values.items() if key not in ("190", "210")), "L02 Home retained open library")
        return
    if state.get("clear") is not None:
        spec = state["clear"]
        picker = state["view"] in ("sets", "set-name")
        expected = {190: 1, 191: 3, 192: len(spec["rows"]), 193: len(state["selected"]),
            194: spec["rows"].index(state["current"]) if spec["rows"] else 0, 263: state["current"],
            195: 2, 196: 0, 197: 0, 198: 0, 199: int(state["view"] == "set-name"),
            # Metric 233 is the selected record's tag count; with no
            # visible/selected record it reports absent (-1), not zero tags.
            230: 0, 231: 0, 232: 0, 233: 0 if spec["rows"] else -1, 234: 0, 235: 0, 236: 0,
            240: int(picker), 241: int(state["view"] == "set-name"), 242: int(state["collection"] is not None),
            244: len(state["collection"]) if picker and state["collection"] is not None else -1,
            245: int(spec["set_id"] != 0), 246: int(state["excluded"]), 261: int(spec["arranging"]),
            262: int(spec["confirmation"]), 267: spec["set_id"],
            268: int(state["excluded"] and spec["set_id"] == 1), 269: int(spec["confirmation"])}
        require(all(values[str(key)] == value for key, value in expected.items()),
                "L03 clear changed its collection, shown count, undo or editor state")
    else:
        require(values["190"] == 1 and values["191"] == values["192"] == 3 and values["193"] == len(state["selected"])
                and values["194"] == state["current"]-43 and values["263"] == state["current"]
                and values["195"] == (2 if state["favorite"] else 0)
                and values["198"] == values["197"] == values["234"] == values["232"] == values["233"] == values["236"] == 0
                and values["230"] == values["231"] == values["199"] == int(state["view"] == "field")
                and values["235"] == int(state["view"] == "field"), "L02 library selection/filter/draft differs")
    require(values["210"] == int(state["view"] == "playlist") and values["211"] == len(state["queue"] or ())
            and values["212"] == values["213"] == values["219"] == values["223"] == 0
            and values["215"] == state["queue_phase"]
            and [values[str(k)] for k in (220, 221, 222)] == ([43, 0, 0] if state["queue"] else [0, 0, 0]), "L02 menu started or changed unrelated queue transport")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root/"check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("source_files") == source_binding(commit) and report.get("execution_completed") is True
            and report.get("synthetic_bank") is True and report.get("clean_exits") == 3 and report.get("cleanup_errors") == []
            and "failure" not in report and all(report.get(key) is False for key in FLAGS)
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 240000, "L02 source/completion/scope")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    inventory = {"focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
                 "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json"}
    inventory.update("index-"+step+".pnlib" for step in STATES)
    inventory.update("queue-"+step+".pnq" for step, state in STATES.items() if state["queue"] is not None)
    require(set(files) == inventory and len(files) == len(report["files"]), "L02 retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes(), "L02 changed music/profile sources")
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("midi_sha256") == digest(fixture_bytes()) and inputs.get("bank_sha256") == BANK_SHA256
            and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE, "L02 binary/input binding")
    checked_binary(root.parent/"bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent/"bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, launches = report.get("processes", []), report.get("launch_attempts", [])
    require([row.get("label") for row in owners] == list(PROCESS) and len(launches) == 3
            and len({owner["pid"] for owner in owners}) == 3, "L02/L03 three real processes")
    for owner, launch in zip(owners, launches):
        ordinary_launch_args(owner["args"], owners[0]["args"])
        require(launch.get("args") == owner["args"] and launch.get("pid") == owner["pid"] and launch.get("label") == owner["label"]
                and launch.get("ci_bank_fixture") == CI_BANK_FIXTURE, "L02 process launch differs")
    require(report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in owners], "L02 process exits")
    snapshots = transcript(report, root)
    input_events(report, snapshots)
    rows = report["observations"]
    by_step = {}
    for row in rows:
        step = row["step"]; state = STATES[step]; by_step[step] = row
        require(row["command"] in snapshots and row.get("size") == [880, 520], "L02 missing actual snapshot")
        nodes = snapshots[row["command"]]
        owner = next(owner for owner in owners if owner["label"] == row["process"])
        require(row["pid"] == owner["pid"] and row["hwnd"] == owner["hwnd"], "L02 observation owner")
        geometry(nodes, [880, 520]); source_state(rows[0], row); surface(nodes, state)
        index_state(files["index-"+step+".pnlib"], files["index-home.pnlib"], state["favorite"], state["collection"], state["excluded"])
        require(row.get("queue_exists") is (state["queue"] is not None), "L02 queue existence changed")
        if state["queue"] is not None: queue_state(files["queue-"+step+".pnq"], state["queue"])
        metrics(row["context_metrics"], state)
    baseline = files["index-clear-set-open.pnlib"]
    require(all(files["index-"+step+".pnlib"] == baseline for step in
                ("clear-filtered", "clear-confirmation", "clear-restored")),
            "L03 preview wrote the index or restart Undo did not restore exact bytes")
    cleared = files["index-clear-applied.pnlib"]
    require(cleared != baseline and all(files["index-"+step+".pnlib"] == cleared for step in
                ("clear-hidden-retained", "clear-restart-home", "clear-restart-library", "clear-restart-picker",
                 "clear-restart-set", "clear-restart-actions")),
            "L03 shown-only exclusion did not survive ordinary restart")
    require([row.get("file") for row in report["captures"]] == list(CAPTURES), "L02 capture inventory")
    for capture in report["captures"]:
        row = by_step[CAPTURES[capture["file"]]]
        require(capture.get("step") == row["step"] and capture.get("command") == row["command"]
                and capture.get("pid") == row["pid"] and capture.get("capture_hwnd") == row["hwnd"], "L02 capture owner/boundary")
        capture_pixels(checked(root, capture), capture)
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"], native_processes=3,
        apps_and_context_message=True, right_click_selected_group=True, right_click_other_row=True,
        stale_base_submenu_and_row_commands_refused=True, escape_restores_focus=True,
        group_favorite_persisted=True, rename_cancel_preserved=True, queue_append_and_remove=True,
        record_remove_confirmation_cancelled=True, source_files_preserved=True,
        filtered_collection_clear_preserves_hidden=True, restart_undo_restores_exact_collection=True,
        menu_navigation_silent=True, native_shift_f10=False, audible_listen_verified=False, captures=2, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path); parser.add_argument("commit"); parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = verify(args.root, args.commit)
    raw = json.dumps(result, ensure_ascii=False, indent=2)+"\n"
    if args.output:
        with args.output.open("w", encoding="utf-8", newline="\n") as output: output.write(raw)
    print(raw, end="")


if __name__ == "__main__": main()
