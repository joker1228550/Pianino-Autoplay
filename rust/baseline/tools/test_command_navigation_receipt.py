"""Mutation controls for K01 evidence; these fixtures do not claim a Windows run."""
from copy import deepcopy
import unittest

from command_navigation_receipt import (ACTIONS, BOUNDARIES, CLEAR, CLOSE, DIRTY_REASON,
    NOTES, OPEN, PROCESS, RESULT, STEPS, VERSIONS, categories_surface, command_contract, destination_surface,
    input_contract, observation_order, returned, search_surface)


def action(label, op, ident):
    request = dict(op=op)
    if op == "bind":
        request.update(pid=7, hwnd=17)
    elif op == "keep":
        request.update(id=ident, key="old-notes-open")
    elif op == "retained-invoke":
        request.update(key="old-notes-open")
    elif op != "quit":
        request.update(id=ident, text=("версии" if label == "versions-query" else "ноты")
                       if op == "set-value" else "", number=1.25 if op == "range" else 0)
    return dict(label=label, request=request)


def ordered():
    commands, rows, at = [], [], 0
    for step in STEPS:
        target = next(i for i, row in enumerate(ACTIONS) if row[0] == BOUNDARIES[step])
        while at <= target:
            commands.append(action(*ACTIONS[at])); at += 1
        commands.append(dict(label=step + "-snapshot-0", request=dict(op="snapshot")))
        rows.append(dict(step=step, command=len(commands)))
    commands.extend(action(*row) for row in ACTIONS[at:])
    return commands, rows


def button(enabled=True):
    return dict(control_type=50000, patterns=[10000], enabled=enabled, offscreen=False)


def search(query="ноты", title=NOTES, enabled=True):
    nodes = {key: button() for key in (CLEAR, CLOSE)}
    nodes.update({"controls.find": dict(control_type=50004, patterns=[10002], value=query,
        value_readonly=False, enabled=True, offscreen=False, focused=True),
        OPEN: dict(button(enabled), name="Открыть: " + title,
            help="Студия → " + title + ". " + (DIRTY_REASON if not enabled else "Открыть экран.")),
        RESULT: dict(control_type=50020, offscreen=False, name=title + " · Студия → " + title)})
    return nodes


def editor():
    return dict(saved_bindings=[113, 114, 115], draft_bindings=[113, 114, 115],
        preferences={str(key): key for key in
            (121, 123, 124, 126, 127, 128, 130, 132, 134, 135, 136, 137, 138, 139)})


def input_fixture():
    commands, sequence = ordered()
    rows = {row["step"]: row for row in sequence}
    owner = dict(pid=7, hwnd=17)
    nodes = {"pianino.studio": dict(bounds=[100, 80, 880, 520]),
             OPEN: dict(bounds=[140, 180, 200, 32])}
    keys = [dict(step=step, key=key, process=PROCESS, pid=7, hwnd=17,
        command=rows[before]["command"], physical=False,
        messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]])
        for step, key, before in (("versions-enter", 13, "stale-refused"),
                                 ("versions-escape", 27, "versions-open"))]
    pointer = [dict(label="notes-pointer", id=OPEN, point=[140, 116], pid=7, hwnd=17,
        command=rows["notes-focused"]["command"], physical=False,
        messages=[[0x200, 0], [0x201, 1], [0x202, 0]])]
    return dict(commands=commands, owned_keys=keys, pointer=pointer), rows, {
        rows["notes-focused"]["command"]: nodes}, owner


class CommandNavigationControls(unittest.TestCase):
    def test_clear_restores_empty_query_categories_without_inventing_an_open_action(self):
        nodes = search(query="")
        del nodes[OPEN], nodes[RESULT]
        nodes.update({identity: button() for identity in
            ("controls.group.0", "controls.group.1", "controls.bind.0")})
        categories_surface(nodes)
        for ident in ("controls.group.0", "controls.bind.0"):
            bad = deepcopy(nodes); del bad[ident]
            with self.subTest(ident=ident), self.assertRaises(ValueError): categories_surface(bad)
        for ident in (OPEN, RESULT, "source.action.back"):
            bad = deepcopy(nodes); bad[ident] = button()
            with self.subTest(ident=ident), self.assertRaises(ValueError): categories_surface(bad)
        nodes["controls.find"]["value"] = "ноты"
        with self.assertRaises(ValueError): categories_surface(nodes)

    def test_enabled_destination_requires_real_edit_invoke_path_and_result(self):
        search_surface(search(), "ноты", NOTES)
        mutations = (("controls.find", "value", "версии"), ("controls.find", "value_readonly", True),
            (OPEN, "name", "Начать воспроизведение"), (OPEN, "help", NOTES),
            (OPEN, "patterns", []), (RESULT, "control_type", 50000), (RESULT, "offscreen", True),
            (CLEAR, "enabled", False), (CLOSE, "offscreen", True))
        for ident, field, value in mutations:
            bad = search(); bad[ident][field] = value
            with self.subTest(ident=ident, field=field), self.assertRaises(ValueError):
                search_surface(bad, "ноты", NOTES)

    def test_dirty_binding_draft_disables_open_and_explains_that_condition(self):
        nodes = search(enabled=False)
        search_surface(nodes, "ноты", NOTES, False)
        for field, value in (("enabled", True), ("help", "Студия → Ноты и источник")):
            bad = deepcopy(nodes); bad[OPEN][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                search_surface(bad, "ноты", NOTES, False)

    def test_destination_cannot_coexist_with_search_and_requires_enabled_back(self):
        for title, ident in ((NOTES, "source.action.back"), (VERSIONS, "versions.action.back")):
            nodes = {ident: button()}
            destination_surface(nodes, title)
            for wrong in (OPEN, "controls.find"):
                bad = deepcopy(nodes); bad[wrong] = button()
                with self.subTest(title=title, wrong=wrong), self.assertRaises(ValueError):
                    destination_surface(bad, title)
            bad = {ident: button(False)}
            with self.assertRaises(ValueError): destination_surface(bad, title)

    def test_exact_commands_refuse_hidden_start_query_substitution_or_retained_rebinding(self):
        commands, _ = ordered()
        command_contract(commands)
        for label, key, value in (("open-controls", "id", "studio.play"),
            ("versions-query", "text", "ноты"), ("keep-notes-open", "key", "another-provider"),
            ("stale-notes-open", "op", "invoke"), ("cue", "number", True)):
            bad = deepcopy(commands)
            next(row for row in bad if row["label"] == label)["request"][key] = value
            with self.subTest(label=label, key=key), self.assertRaises(ValueError): command_contract(bad)
        bad = deepcopy(commands); bad.insert(-1, action("hidden-start", "invoke", "studio.play"))
        with self.assertRaises(ValueError): command_contract(bad)
        bad = [row for row in commands if row["label"] != "confirm-empty-draft"]
        with self.assertRaises(ValueError): command_contract(bad)

    def test_observations_cannot_reuse_an_old_success_or_cross_a_new_action(self):
        commands, rows = ordered()
        observation_order(rows, commands)
        for index in (2, 10, 16, 21):
            bad = deepcopy(rows); bad[index]["command"] = rows[index - 1]["command"]
            with self.subTest(index=index), self.assertRaises(ValueError): observation_order(bad, commands)
        bad = deepcopy(commands)
        index = rows[STEPS.index("notes-returned")]["command"] - 2
        bad[index]["label"] = "unexpected-navigation"
        with self.assertRaises(ValueError): observation_order(rows, bad)

    def test_child_back_preserves_saved_and_draft_bindings_query_and_selection(self):
        before, after, nodes = editor(), editor(), search()
        returned(before, after, nodes, nodes)
        for key in after["preferences"]:
            bad = deepcopy(after); bad["preferences"][key] += 1
            with self.subTest(key=key), self.assertRaises(ValueError): returned(before, bad, nodes, nodes)
        for key in ("saved_bindings", "draft_bindings"):
            bad = deepcopy(after); bad[key][0] = 0
            with self.subTest(key=key), self.assertRaises(ValueError): returned(before, bad, nodes, nodes)

    def test_return_requires_the_same_actual_focused_provider(self):
        before, after, nodes = editor(), editor(), search()
        for focus in (None, OPEN):
            bad = deepcopy(nodes); bad["controls.find"]["focused"] = False
            if focus: bad[focus]["focused"] = True
            with self.subTest(focus=focus), self.assertRaises(ValueError): returned(before, after, nodes, bad)
        nodes["controls.find"]["focused"] = False
        with self.assertRaises(ValueError): returned(before, after, nodes, nodes)

    def test_enter_escape_are_owned_once_and_bound_to_the_observed_search(self):
        report, rows, snapshots, owner = input_fixture()
        input_contract(report, rows, snapshots, owner)
        for key, value in (("hwnd", 18), ("command", 1), ("physical", True), ("key", 32)):
            bad = deepcopy(report); bad["owned_keys"][0][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): input_contract(bad, rows, snapshots, owner)
        bad = deepcopy(report); bad["owned_keys"].append(bad["owned_keys"][0])
        with self.assertRaises(ValueError): input_contract(bad, rows, snapshots, owner)

    def test_pointer_uses_current_open_bounds_and_the_same_owner(self):
        report, rows, snapshots, owner = input_fixture()
        for key, value in (("pid", 8), ("point", [140, 117]), ("id", "studio.play"), ("command", 1)):
            bad = deepcopy(report); bad["pointer"][0][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): input_contract(bad, rows, snapshots, owner)
        bad = deepcopy(snapshots)
        bad[rows["notes-focused"]["command"]][OPEN]["bounds"][0] = 1000
        with self.assertRaises(ValueError): input_contract(report, rows, bad, owner)


if __name__ == "__main__":
    unittest.main()
