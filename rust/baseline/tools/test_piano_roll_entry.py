"""R2 entry/readiness controls; synthetic trees are never Windows evidence."""
import ast
from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace
import unittest

import piano_roll_receipt as receipt
from score_fragment_receipt import button


def fixture():
    owners = [dict(label="edit", pid=7, hwnd=17), dict(label="restart", pid=8, hwnd=18)]
    commands, snapshots, command_owner = [], {}, {}
    def add(owner, label, op, **args):
        ordinal = len(commands) + 1
        commands.append(dict(ordinal=ordinal, label=label, request=dict(op=op, **args)))
        command_owner[ordinal] = owner
        return ordinal
    for owner, actions in ((owners[0], (("source_more", "workspace.more"), ("source_open", "studio.source"))),
                           (owners[1], (("recovery_music", "studio.music"),))):
        add(owner, owner["label"] + "_bind", "bind", pid=owner["pid"], hwnd=owner["hwnd"])
        for label, identity in actions:
            ids = ("workspace.more", "studio.source") if identity == "studio.source" else (identity,)
            nodes = {"pianino.studio": dict(bounds=[0, 0, 880, 520], offscreen=False, parent="",
                process_id=owner["pid"], native_window_handle=owner["hwnd"], control_type=50033)}
            for index, key in enumerate(ids):
                nodes[key] = dict(bounds=[100 + index * 100, 200, 80, 30], offscreen=False,
                    parent="pianino.studio", control_type=50000, enabled=True, patterns=[10000])
            ready = label + "_ready_snapshot_0"
            ordinal = add(owner, ready, "snapshot")
            snapshots[ordinal] = (ready, owner, nodes)
            add(owner, label, "invoke", id=identity, text="", number=0)
    return dict(commands=commands, snapshots=snapshots, command_owner=command_owner, owners=owners)


def target(data, label):
    command = next(row for row in data["commands"] if row["label"] == label)
    return command, data["snapshots"][command["ordinal"] - 1]


class EntryReadbackTests(unittest.TestCase):
    def reject(self, change):
        data = fixture()
        change(data)
        with self.assertRaises((ValueError, KeyError, TypeError)):
            receipt.invoke_readiness(**data)

    def test_more_editor_and_restart_library_require_live_targets(self):
        self.assertEqual(receipt.invoke_readiness(**fixture()), 3)

    def test_missing_more_or_reordered_entry_is_rejected(self):
        self.reject(lambda d: d["commands"].remove(target(d, "source_more")[0]))
        self.reject(lambda d: target(d, "source_more")[0].update(label="source_open"))

    def test_legacy_direct_entry_does_not_satisfy_r2_menu(self):
        self.reject(lambda d: target(d, "source_more")[1][2].update(
            {"studio.source": deepcopy(target(d, "source_open")[1][2]["studio.source"])}))

    def test_missing_opened_editor_target_is_rejected(self):
        self.reject(lambda d: target(d, "source_open")[1][2].pop("studio.source"))

    def test_missing_or_other_action_snapshot_is_rejected(self):
        self.reject(lambda d: d["snapshots"].pop(target(d, "source_open")[0]["ordinal"] - 1))
        def other(d):
            ordinal = target(d, "source_open")[0]["ordinal"] - 1
            _, owner, nodes = d["snapshots"][ordinal]
            d["snapshots"][ordinal] = ("previous_ready_snapshot_0", owner, nodes)
        self.reject(other)

    def test_other_process_or_hwnd_is_rejected(self):
        self.reject(lambda d: target(d, "source_open")[1][2]["pianino.studio"].update(process_id=8))
        self.reject(lambda d: target(d, "source_open")[1][2]["pianino.studio"].update(native_window_handle=18))
        self.reject(lambda d: d["command_owner"].update({target(d, "source_open")[0]["ordinal"]: d["owners"][1]}))

    def test_disabled_hidden_or_noninvoke_target_is_rejected(self):
        for change in (dict(enabled=False), dict(offscreen=True), dict(patterns=[]), dict(control_type=50020)):
            with self.subTest(change=change):
                self.reject(lambda d: target(d, "source_open")[1][2]["studio.source"].update(change))

    def test_request_wire_fields_are_exact_including_integer_zero(self):
        for change in (dict(text="other"), dict(number=1), dict(number=False), dict(extra=True)):
            with self.subTest(change=change):
                self.reject(lambda d: target(d, "source_open")[0]["request"].update(change))
        self.reject(lambda d: target(d, "source_open")[0]["request"].pop("text"))
        self.reject(lambda d: target(d, "source_open")[0]["request"].pop("number"))

    def test_recovery_must_enter_library_on_the_second_owned_process(self):
        self.reject(lambda d: target(d, "recovery_music")[0].update(label="recovery_other"))
        self.reject(lambda d: d["commands"].remove(target(d, "recovery_music")[0]))

    def test_actual_producer_never_invokes_an_unavailable_target(self):
        method = self.producer_invoke()
        calls = []
        subject = SimpleNamespace(snapshot=lambda label, check: check({}), owned=lambda: None,
                                  call=lambda *args, **kwargs: calls.append((args, kwargs)))
        with self.assertRaises(ValueError):
            method(subject, "source_open", "studio.source")
        self.assertEqual(calls, [])

    def test_actual_producer_does_not_retry_a_failed_invoke(self):
        method = self.producer_invoke()
        _, (_, _, nodes) = target(fixture(), "source_open")
        calls, reads = [], []
        def read(label, check):
            reads.append(label)
            return check(nodes)
        def fail(*args, **kwargs):
            calls.append((args, kwargs))
            raise ValueError("retained action failure")
        subject = SimpleNamespace(snapshot=read, owned=lambda: None, call=fail)
        with self.assertRaisesRegex(ValueError, "retained action failure"):
            method(subject, "source_open", "studio.source")
        self.assertEqual(reads, ["source_open_ready"])
        self.assertEqual(calls, [(("source_open", "invoke"), dict(id="studio.source"))])

    @staticmethod
    def producer_invoke():
        # Import only this controller method: importing the native Win32 module
        # would require a Windows host and would not make this a native test.
        path = Path(__file__).with_name("piano_roll_window.py")
        module = ast.parse(path.read_text())
        cls = next(node for node in module.body if isinstance(node, ast.ClassDef) and node.name == "Proof")
        method = next(node for node in cls.body if isinstance(node, ast.FunctionDef) and node.name == "invoke")
        scope = dict(button=button)
        exec(compile(ast.Module(body=[method], type_ignores=[]), str(path), "exec"), scope)
        return scope["invoke"]


if __name__ == "__main__":
    unittest.main()
