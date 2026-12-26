"""Portable hostile controls and producer contract replay; no native receipt."""
import ast
from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace
import unittest

from accessibility_receipt import require
from duplicate_groups_receipt import ACTIONS, BOUNDARIES, CRITERIA, PREFIX, PROCESS, command_contract, observation_order, source_index, stale_refusal, surface
from test_metadata_details_receipt import index


def commands():
    result, observations = [], []
    for label, request in ACTIONS.items():
        request = deepcopy(request)
        if request["op"] == "bind": request.update(pid=11, hwnd=12)
        result.append(dict(label=label, request=request))
        for step, boundary in BOUNDARIES.items():
            if boundary == label:
                result.append(dict(label=step+"-snapshot-0", request=dict(op="snapshot")))
                observations.append(dict(step=step, command=len(result)))
    return result, observations


def control(name=""):
    return dict(name=name, control_type=50000, patterns=[10000], enabled=True, offscreen=False, focused=True)


def overview():
    return {PREFIX+"back": control("К списку"), PREFIX+"group.1": control("Группа 1 · 2 записей · Original nine-note exercise"),
        PREFIX+"status": dict(control_type=50020, name="Проверено 2 · Групп 1 · В группах 2 · Пропущено 1", help="Сравнение всей библиотеки независимо от фильтра."),
        PREFIX+"row.2": dict(name="№45 · ZZ corrupt local fixture · invalid source")}


def members(rows):
    nodes = {PREFIX+"back": control("К группам"), PREFIX+"status": dict(control_type=50020, name="Группа 1 · 2 записей", help=CRITERIA)}
    for row in rows[:2]:
        nodes[PREFIX+"member."+str(row["id"])] = dict(control_type=50020, patterns=[],
            name=f'№{row["id"]} · {row["title"]} · mid', help=f'Файл: {row["path"]}. Сведения на момент проверки.')
    return nodes


class DuplicateGroupControls(unittest.TestCase):
    def test_actions_are_complete_and_bound_to_their_actual_observations(self):
        rows, observations = commands(); command_contract(rows); observation_order(rows, observations)
        for change in ("skip", "reorder", "payload", "snapshot"):
            bad = deepcopy(rows)
            if change == "skip": bad = [row for row in bad if row["label"] != "stale-visit"]
            elif change == "reorder": bad[2], bad[3] = bad[3], bad[2]
            elif change == "payload": next(row for row in bad if row["label"] == "open-group")["request"]["id"] = PREFIX+"group.2"
            else: next(row for row in bad if row["label"] == "members-snapshot-0")["label"] = "groups-snapshot-1"
            with self.subTest(change=change), self.assertRaises(ValueError): command_contract(bad)
        bad = deepcopy(observations); bad[2]["command"] = bad[3]["command"]
        with self.assertRaises(ValueError): observation_order(rows, bad)

    def test_overview_requires_whole_library_counts_and_corrupt_source(self):
        rows = source_index(index()); surface(overview(), "groups", rows)
        for identity, field, value in ((PREFIX+"status", "name", "Проверено 1 · Групп 0"),
                (PREFIX+"status", "help", "Только текущий фильтр"), (PREFIX+"row.2", "name", "Нет ошибок"),
                (PREFIX+"group.1", "control_type", 50007)):
            bad = overview(); bad[identity][field] = value
            with self.subTest(identity=identity, field=field), self.assertRaises(ValueError): surface(bad, "groups", rows)

    def test_members_retain_original_paths_identity_and_readonly_semantics(self):
        rows = source_index(index()); surface(members(rows), "members", rows)
        for field, value in (("name", "№44 · Wrong · mid"), ("help", "Replacement path"),
                             ("patterns", [10000]), ("control_type", 50000)):
            bad = members(rows); bad[PREFIX+"member.43"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): surface(bad, "members", rows)
        bad = members(rows); bad[PREFIX+"member.45"] = dict(bad[PREFIX+"member.43"])
        with self.assertRaises(ValueError): surface(bad, "members", rows)

    def test_group_navigation_exposes_criteria_and_hides_parent_commands(self):
        rows = source_index(index())
        bad = members(rows); bad[PREFIX+"status"]["help"] = "Одинаковые названия"
        with self.assertRaises(ValueError): surface(bad, "members", rows)
        for parent in ("library.song.43", "library.action.remove", "library.context.play"):
            bad = overview(); bad[parent] = control()
            with self.subTest(parent=parent), self.assertRaises(ValueError): surface(bad, "groups", rows)
        bad = overview(); bad[PREFIX+"group.1"]["focused"] = False
        with self.assertRaises(ValueError): surface(bad, "returned-groups", rows)

    def test_return_retains_filter_selection_and_original_index(self):
        rows = source_index(index())
        nodes = {"library.action.arrange": control(), "library.action.duplicates": control(), "library.song.43": control(),
            "library.search": dict(value="Original nine"), "library.list": dict(selection=["library.song.43"])}
        surface(nodes, "final-library", rows)
        for identity, field, value in (("library.search", "value", ""), ("library.list", "selection", ["library.song.44"])):
            bad = deepcopy(nodes); bad[identity][field] = value
            with self.subTest(identity=identity), self.assertRaises(ValueError): surface(bad, "final-library", rows)
        for raw in (index("group"), index(portable=True), index()[:-1]):
            with self.assertRaises(ValueError): source_index(raw)

    def test_comparison_requires_opening_the_actual_actions_surface(self):
        rows = source_index(index())
        nodes = {"library.action.arrange": control(), "library.song.43": control(),
            "library.search": dict(value="Original nine"), "library.list": dict(selection=["library.song.43"])}
        surface(nodes, "filtered", rows)
        with self.assertRaises(ValueError): surface(nodes, "actions-open", rows)
        nodes["library.action.duplicates"] = control()
        surface(nodes, "actions-open", rows)
        with self.assertRaises(ValueError): surface(nodes, "filtered", rows)

    def test_actual_producer_flow_replays_the_reader_contract(self):
        source = ast.parse(Path(__file__).with_name("duplicate_groups_window.py").read_text())
        cls = next(node for node in source.body if isinstance(node, ast.ClassDef) and node.name == "Proof")
        run = next(node for node in cls.body if isinstance(node, ast.FunctionDef) and node.name == "run")
        module = ast.fix_missing_locations(ast.Module(body=[run], type_ignores=[]))
        failure = dict(ok=False, hresult=-2147220991, error="System.Windows.Automation.ElementNotAvailableException")
        scope = dict(PROCESS=PROCESS, PREFIX=PREFIX, stale_refusal=stale_refusal, require=require, time=SimpleNamespace(monotonic=lambda: 0))
        exec(compile(module, "producer-contract", "exec"), scope)
        class Replay:
            def __init__(self):
                self.rows, self.observations, self.keys = [], [], []
                self.midi, self.variant, self.corrupt, self.profile = (Path(n) for n in ("a.mid", "b.mid", "bad.mid", "skill.json"))
                self.music, self.deadline, self.evidence = Path("Music"), 240, {}
                self.client = SimpleNamespace(finish=lambda: self.call("client_quit", "quit"))
            def call(self, label, op, **kwargs):
                kwargs.pop("allow_error", None)
                request = dict(op=op, **kwargs)
                if op in ("invoke", "focus", "select", "set-value"):
                    request.setdefault("text", ""); request.setdefault("number", 0)
                self.rows.append(dict(label=label, request=request))
                return failure if op == "retained-invoke" else dict(ok=True)
            def launch(self, label): self.call(label+"-bind", "bind", pid=11, hwnd=12)
            def invoke(self, label, identity): self.call(label, "invoke", id=identity)
            def observe(self, step):
                self.call(step+"-snapshot-0", "snapshot")
                self.observations.append(dict(step=step, command=len(self.rows)))
            def press(self, label, key): self.keys.append((label, key))
            def shot(self, name): pass
            def retain(self, path, name): pass
            def close(self): pass
        replay = Replay(); scope["run"](replay)
        command_contract(replay.rows); observation_order(replay.rows, replay.observations)
        self.assertEqual(replay.keys, [("keyboard-members", 13), ("keyboard-groups", 27)])
        self.assertTrue(replay.evidence["execution_completed"])


if __name__ == "__main__": unittest.main()
