"""Portable L02 refusal controls. Synthetic cases are not native evidence."""
import ast
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import struct
import time
from types import SimpleNamespace
import unittest

from accessibility_receipt import require
from library_context_receipt import (ACTIONS, CONTEXT, DETAILS, EVENTS, INITIAL_TITLES, LABELS, METRICS, PAGES,
    PROCESS, SET_QUERY, SET_TITLE, STATES, clear_surface, command_contract, decode_index, index_state, input_events, menu_surface, metrics, queue_state,
    stale_refusal, surface)
from r2_personal_assist_inputs import CORRUPT_MIDI, fixture_bytes, variant_bytes
from test_metadata_details_receipt import card, control


def index(favorite=False, portable=False, collection=None, excluded=False):
    magic = b"PNMUSIC1" if collection is None else b"PNMUSIC3"
    raw = bytearray((b"PNMUSIC5" if portable else b"")+magic+struct.pack("<QII", 46, 3, 0))
    for i, source in enumerate((fixture_bytes(), variant_bytes(), CORRUPT_MIDI)):
        raw.extend(struct.pack("<QB", 43+i, favorite and i < 2)+sha256(source).digest())
        path = INITIAL_TITLES[i]+".mid"
        if not portable: path = "C:\\isolated\\Music\\"+path
        for value in (INITIAL_TITLES[i], path):
            encoded = value.encode("utf-8"); raw.extend(struct.pack("<I", len(encoded))+encoded)
    if collection is not None:
        name = SET_TITLE.encode("utf-8")
        raw.extend(struct.pack("<IQIQI", 0, 2, 1, 1, len(name))+name)
        raw.extend(struct.pack("<I", len(collection)))
        for identity in collection: raw.extend(struct.pack("<Q", identity))
        raw.extend(struct.pack("<QQIQI", 1, 0, 1, 43, 0) if excluded else struct.pack("<Q", 0))
    return bytes(raw)+sha256(raw).digest()


def queue(ids):
    raw = bytearray(b"PNQUEUE1"+struct.pack("<IQQBB", len(ids), 0, 0, 0, 0))
    for identity in ids: raw.extend(struct.pack("<Q", identity)+sha256(fixture_bytes()).digest()+bytes([100]))
    return bytes(raw)+sha256(raw).digest()


def resign(raw): return bytes(raw[:-32])+sha256(raw[:-32]).digest()


def menu(state):
    page, selected = state["view"], state["selected"]
    heading, items = PAGES[page]
    single = len(selected) == 1
    disabled = {"locate"} | (set() if single else {"open", "listen", "game"}) if page == "root" else set()
    if page == "edit": disabled = {"move-set", "up", "down"} | ({"number"} if single else {"rename", "cover"})
    if page == "queue" and not state["queue"]: disabled = {"remove-queue"}
    focus = next(item for item in items if item not in disabled)
    nodes = {}
    for item in items:
        label = LABELS.get(item)
        if item == "favorite": label = "Убрать из избранного" if state["favorite"] and set(selected) <= {43, 44} else "В избранное"
        nodes[CONTEXT+item] = dict(control(enabled=item not in disabled), control_type=50000,
            name=label, focused=item == focus, help="Для перемещения сбросьте поиск и фильтры." if item in ("up", "down") else "Команда текущего меню.")
    title = INITIAL_TITLES[selected[0]-43] if single else "Выбрано композиций: 2"
    source = "Источник доступен; версия проверяется при открытии." if single else "Одиночные команды недоступны для группы."
    nodes[CONTEXT+"summary"] = dict(name=heading+". "+title, help=f"Выбрано: {len(selected)}. Проверено пользователем: 0. {source}")
    return nodes


def library(state):
    nodes = {"pianino.studio": dict(bounds=[17, 23, 880, 520]), "library.search": dict(value=".mid", focused=state.get("focus") == "library.search"),
        "library.list": dict(multiple_selection=True, selection=["library.song."+str(i) for i in state["selected"]]),
        "library.action.details": control(), "library.action.remove": dict(control(), name="Убрать?" if state.get("confirm") else "Убрать",
            focused=state.get("focus") == "library.action.remove")}
    for i in (43, 44, 45):
        nodes["library.song."+str(i)] = dict(control(10010), focused=state.get("focus") == "library.song."+str(i),
            bounds=[53, 221+(i-43)*40, 700, 32])
    return nodes


def clear_nodes(state):
    spec = state["clear"]
    if state["view"] in ("sets", "set-name"):
        nodes = {"library.set.back": control(), "library.set.save": control()}
        if state["view"] == "set-name":
            nodes["library.set.name"] = dict(value=spec["name"])
            nodes["library.set.save"]["enabled"] = bool(spec["name"])
        elif state["collection"] is not None:
            nodes.update({"library.set.row.1": control(), "library.set.open": control()})
        return nodes
    nodes = {"library.search": dict(value=spec["query"]),
        "library.list": dict(selection=["library.song."+str(identity) for identity in state["selected"]]),
        "library.action.arrange": control()}
    for identity in spec["rows"]: nodes["library.song."+str(identity)] = control(10010)
    if spec["arranging"]:
        nodes["library.action.clear"] = dict(control(), name="Подтвердить" if spec["confirmation"] else "Очистить список…")
        nodes["library.action.restore"] = control(enabled=state["excluded"] and spec["set_id"] == 1)
        nodes["screen.status"] = dict(name=
            "Исключить из подборки показанные записи (1)? Скрытые записи, библиотека и файлы сохранятся. Доступна отмена.")
    return nodes


def recipe():
    parsed = ast.parse(Path(__file__).with_name("library_context_window.py").read_text(encoding="utf-8"))
    cls = next(node for node in parsed.body if isinstance(node, ast.ClassDef) and node.name == "Proof")
    cls.body = [node for node in cls.body if isinstance(node, ast.FunctionDef) and node.name in ("run", "invoke")]
    context = dict(PersonalProof=object, PROCESS=PROCESS, CONTEXT=CONTEXT, DETAILS=DETAILS, SET_TITLE=SET_TITLE, SET_QUERY=SET_QUERY,
                   stale_refusal=stale_refusal, require=require, time=time)
    exec(compile(ast.Module(body=[cls], type_ignores=[]), "<L02 action recipe>", "exec"), context)
    class Recipe(context["Proof"]):
        def __init__(self):
            self.commands, self.rows, self.snapshots = [], [], {}
            self.evidence = dict(owned_keys=[], owned_pointer=[], owned_context=[], processes=[])
            self.deadline = float("inf")
            self.midi = self.variant = self.corrupt = self.profile = None
            self.client = SimpleNamespace(finish=lambda: self.call("client_quit", "quit"))
        def call(self, label, op, **args):
            args.pop("allow_error", None)
            if op in ("invoke", "focus", "select", "add-selection", "set-value"):
                args.setdefault("text", ""); args.setdefault("number", 0)
            self.commands.append(dict(ordinal=len(self.commands)+1, label=label, request=dict(op=op, **args)))
            return dict(ok=False, error="System.Windows.Automation.ElementNotAvailableException", hresult=-2147220991) if op == "retained-invoke" else dict(ok=True, result=True)
        def launch(self, label):
            self.label = label
            number = PROCESS.index(label)
            self.pid, self.hwnd = 71+number, 171+number
            self.evidence["processes"].append(dict(label=label, pid=self.pid, hwnd=self.hwnd))
            self.call(label+"-bind", "bind", pid=self.pid, hwnd=self.hwnd)
        def observe(self, step):
            self.call(step+"-snapshot-0", "snapshot")
            self.rows.append(dict(step=step, command=len(self.commands)))
            self.nodes = library(STATES[step])
            self.snapshots[len(self.commands)] = self.nodes
        def event(self, step):
            return dict(step=step, process=self.label, pid=self.pid, hwnd=self.hwnd, command=len(self.commands), physical=False)
        def press(self, step, key):
            self.evidence["owned_keys"].append(dict(self.event(step), key=key,
                messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]))
        def keyboard_context(self, step):
            self.evidence["owned_context"].append(dict(self.event(step), messages=[[0x7b, self.hwnd, -1]]))
        def right_click(self, step, identity):
            bounds = self.nodes[identity]["bounds"]
            point = [int(bounds[0]+bounds[2]/2-17), int(bounds[1]+bounds[3]/2-23)]
            packed = point[0] | (point[1] << 16)
            self.evidence["owned_pointer"].append(dict(self.event(step), target=identity, basis=self.rows[-1]["step"],
                point=point, bounds=bounds, size=[880, 520], messages=[[0x200, 0, packed], [0x204, 2, packed], [0x205, 0, packed]]))
        def owned(self): pass
        def shot(self, name): pass
        def close(self): pass
        def retain(self, path, name): pass
    recording = Recipe(); recording.run()
    recording.evidence.update(commands=recording.commands, observations=recording.rows)
    return recording


class LibraryContextControls(unittest.TestCase):
    def test_empty_filtered_view_uses_absent_tags_from_the_retained_native_observation(self):
        path = Path(__file__).with_name("fixtures") / "c12-library-clear-observation.json"
        raw = path.read_bytes()
        self.assertEqual(sha256(raw).hexdigest(),
            "5ed87474ce39370847c07c7f6e21b6c1913cef1be47b1e7e735b8c33e355e850")
        retained = json.loads(raw)
        self.assertEqual(retained["producer"]["commit"], "96c0601567e3867312c0f9f3f3c4760bbaecbcb2")
        self.assertEqual(retained["producer"]["member_sha256"],
            "5dadc13f7cc2d75678a30ea1097538742e24b21ac945048db2b8a9f9ac38827e")
        row = retained["observation"]
        self.assertEqual(row["step"], "clear-applied")
        values = row["context_metrics"]
        self.assertEqual((values["192"], values["233"], values["263"]), (0, -1, 0))
        metrics(values, STATES[row["step"]])
        # No selected row has no tag count. Zero would instead claim an
        # existing selected record with an empty set of tags.
        for key, value in (("233", 0), ("233", 1), ("192", 1), ("263", 44),
                           ("267", 0), ("268", 0), ("246", 0)):
            wrong = dict(values); wrong[key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                metrics(wrong, STATES[row["step"]])

    def test_filtered_collection_index_keeps_the_hidden_member_all_sources_and_exact_undo(self):
        initial = index()
        for portable in (False, True):
            before = index(True, portable, (43, 44))
            after = index(True, portable, (44,), True)
            index_state(before, initial, True, (43, 44))
            decoded = index_state(after, initial, True, (44,), True)
            self.assertEqual(len(decoded["rows"]), 3)
            self.assertEqual(decoded["collection"], (44,))
            self.assertNotEqual(before, after)
            for raw in (index(True, portable, (), True), index(True, portable, (43, 44), True),
                        index(True, portable, (44,), False), index(True, portable), before):
                with self.subTest(portable=portable), self.assertRaises(ValueError):
                    index_state(raw, initial, True, (44,), True)
        after = bytearray(index(True, True, (44,), True))
        # The final undo group owns one removed ID, followed by no added IDs.
        after[-44:-36] = struct.pack("<Q", 44)
        with self.assertRaisesRegex(ValueError, "undo"):
            decode_index(resign(after))

    def test_clear_native_controls_describe_only_the_visible_subset_and_retain_undo(self):
        for step, state in STATES.items():
            if state["clear"] is not None:
                clear_surface(clear_nodes(state), state)
        state = STATES["clear-confirmation"]
        for identity, field, value in (("library.action.clear", "name", "Очистить всю подборку"),
                ("screen.status", "name", "Исключить все записи (2)?"),
                ("library.search", "value", ""), ("library.list", "selection", ["library.song.44"])):
            wrong = clear_nodes(state); wrong[identity][field] = value
            with self.subTest(identity=identity), self.assertRaises(ValueError): clear_surface(wrong, state)
        wrong = clear_nodes(state); wrong["library.song.44"] = control(10010)
        with self.assertRaisesRegex(ValueError, "hidden member"):
            clear_surface(wrong, state)
        state = STATES["clear-restart-actions"]
        wrong = clear_nodes(state); wrong["library.action.restore"]["enabled"] = False
        with self.assertRaises(ValueError): clear_surface(wrong, state)

    def test_clear_metrics_bind_confirmation_to_one_visible_member_and_preserve_library(self):
        state = STATES["clear-confirmation"]
        values = dict.fromkeys(map(str, METRICS), 0)
        values.update({"190": 1, "191": 3, "192": 1, "193": 1, "194": 0, "263": 43,
            "195": 2, "242": 1, "244": -1, "245": 1, "261": 1, "262": 1, "267": 1, "269": 1})
        metrics(values, state)
        for key, value in (("191", 2), ("192", 2), ("269", 2), ("262", 0), ("267", 0),
                           ("196", 1), ("246", 1), ("263", 44)):
            wrong = dict(values); wrong[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): metrics(wrong, state)

    def test_favorite_readback_keeps_exact_other_annotations_and_source_identity(self):
        initial = index()
        index_state(initial, initial, False)
        for portable in (False, True):
            parsed = index_state(index(True, portable), initial, True)
            self.assertEqual([row["favorite"] for row in parsed["rows"]], [True, True, False])
        with self.assertRaises(ValueError): index_state(index(False, True), initial, False)
        with self.assertRaises(ValueError): index_state(index(True), initial, False)
        with self.assertRaises(ValueError): index_state(initial, initial, True)
        raw = index(True)
        for offset in (8, 16, 20, 24, 32, 33):
            changed = bytearray(raw); changed[offset] ^= 1
            with self.subTest(offset=offset), self.assertRaises(ValueError): index_state(resign(changed), initial, True)
        for raw in (initial[:-1], initial+b"extra", b"PNMUSIC1", bytes(16385)):
            with self.assertRaises(ValueError): decode_index(raw)

    def test_queue_append_remove_is_the_exact_original_id_without_playback(self):
        queue_state(queue((43,)), (43,)); queue_state(queue(()), ())
        for raw, expected in ((queue((44,)), (43,)), (queue(()), (43,)), (queue((43,)), ()), (queue((43,))[:-1], (43,))):
            with self.assertRaises(ValueError): queue_state(raw, expected)
        for offset in (12, 20, 28, 29, 30, 38, 70):
            changed = bytearray(queue((43,))); changed[offset] ^= 1
            with self.subTest(offset=offset), self.assertRaises(ValueError): queue_state(resign(changed), (43,))

    def test_group_and_single_menu_have_real_availability_focus_and_no_covered_commands(self):
        for step, state in STATES.items():
            if state["view"] in PAGES: menu_surface(menu(state), state)
        state = STATES["group-edit"]; nodes = menu(state)
        for identity, key, value in (("rename", "enabled", True), ("cover", "enabled", True), ("number", "enabled", False),
                ("up", "help", "Переместить"), ("number", "patterns", []), ("number", "focused", False),
                ("summary", "help", "Источник доступен"), ("number", "name", "Переименовать…")):
            changed = deepcopy(nodes); changed[CONTEXT+identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError): menu_surface(changed, state)
        for hidden in ("library.action.remove", "library.song.43", "library.search", DETAILS+"save", "playlist.play", CONTEXT+"update-open"):
            changed = deepcopy(nodes); changed[hidden] = control()
            with self.subTest(hidden=hidden), self.assertRaises(ValueError): menu_surface(changed, state)

    def test_escape_return_requires_group_filter_focus_and_confirmation_state(self):
        for step in ("group-escaped", "group-favorited", "single-escaped", "remove-confirmation", "remove-cancelled", "restart-returned"):
            state = STATES[step]; nodes = library(state); surface(nodes, state)
        state = STATES["group-escaped"]; nodes = library(state)
        for identity, key, value in (("library.search", "value", ""), ("library.search", "focused", False),
                ("library.list", "selection", ["library.song.44"]), ("library.action.remove", "name", "Убрать?")):
            changed = deepcopy(nodes); changed[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError): surface(changed, state)
        state = STATES["rename-value"]
        nodes = card(dirty=False, checked_count=0, titles=(INITIAL_TITLES[0],), tags=[], field="title", value="Не сохранять")
        surface(nodes, state)
        nodes[DETAILS+"save"] = control()
        with self.assertRaises(ValueError): surface(nodes, state)

    def test_recorded_producer_actions_match_independent_boundary_contract(self):
        recording = recipe()
        command_contract(recording.commands, recording.rows)
        input_events(recording.evidence, recording.snapshots)
        self.assertEqual((len(recording.commands), len(recording.rows)), (len(ACTIONS)+len(STATES), len(STATES)))
        for label, key, value in (("group-favorite", "id", "library.action.remove"), ("append", "id", CONTEXT+"listen"),
                ("stale-pointer", "key", "root-favorite"), ("rename-input", "text", "Сохранить"),
                ("filter", "text", ""), ("mark-second", "number", True)):
            changed = deepcopy(recording.commands)
            next(row for row in changed if row["label"] == label)["request"][key] = value
            with self.subTest(label=label), self.assertRaises(ValueError): command_contract(changed, recording.rows)
        changed = deepcopy(recording.rows); changed[-1]["command"] = changed[-2]["command"]
        with self.assertRaises(ValueError): command_contract(recording.commands, changed)
        changed = deepcopy(recording.commands); changed.insert(-1, deepcopy(changed[-1]))
        with self.assertRaises(ValueError): command_contract(changed, recording.rows)

    def test_owned_input_rejects_other_hwnd_row_point_or_old_boundary(self):
        recording = recipe()
        for field, index, key, value in (("owned_pointer", 0, "target", "library.song.45"),
                ("owned_pointer", 1, "point", [0, 0]), ("owned_pointer", 0, "basis", "group-ready"),
                ("owned_keys", 0, "hwnd", 999), ("owned_keys", 1, "key", 13),
                ("owned_keys", 0, "physical", True), ("owned_keys", 1, "command", 1),
                ("owned_context", 0, "messages", [[0x7b, 171, 0]])):
            changed = deepcopy(recording.evidence); changed[field][index][key] = value
            with self.subTest(field=field, key=key), self.assertRaises(ValueError): input_events(changed, recording.snapshots)

    def test_never_started_queue_back_keeps_ready_and_refuses_playing_or_source_replacement(self):
        for step in ("home", "group-root", "rename-editor", "queue-added", "queue-removed", "queue-returned", "restart-selected"):
            state = STATES[step]
            values = {str(key): -1 if state["view"] == "home" else 0 for key in METRICS}
            if state["view"] == "home": values.update({"190": 0, "210": 0})
            else:
                values.update({"190": 1, "191": 3, "192": 3, "193": len(state["selected"]), "194": state["current"]-43,
                    "263": state["current"], "195": 2 if state["favorite"] else 0, "210": int(state["view"] == "playlist"),
                    "211": len(state["queue"] or ()), "215": state["queue_phase"], "220": 43 if state["queue"] else 0})
                for key in ("230", "231", "199", "235"): values[key] = int(state["view"] == "field")
            metrics(values, state)
            for key, value in (("215", 2), ("263", 44 if state["current"] != 44 else 43), ("212", 43), ("223", 100), ("198", 1)):
                changed = dict(values); changed[key] = value
                with self.subTest(step=step, key=key), self.assertRaises(ValueError): metrics(changed, state)


if __name__ == "__main__": unittest.main()
