"""Refusal controls for clear evidence; synthetic data does not assert a native run."""
from copy import deepcopy
import unittest

from clear_document_receipt import (ACTIONS, BOUNDARIES, CANCEL, CONFIRM, PROCESS, STEPS,
    command_contract, confirmation, digest, input_contract, observation_order, recovery_payload)


def action(label, op, ident):
    request = dict(op=op)
    if op == "bind":
        request.update(pid=7, hwnd=17)
    elif op == "keep":
        request.update(id=ident, key="old-clear-confirm")
    elif op == "retained-invoke":
        request.update(key="old-clear-confirm")
    elif op != "quit":
        request.update(id=ident, text="", number=1.25 if op == "range" else 0)
    return dict(label=label, request=request)


def ordered():
    commands, rows, at = [], [], 0
    for step in STEPS:
        target = next(i for i, row in enumerate(ACTIONS) if row[0] == BOUNDARIES[step])
        while at <= target:
            commands.append(action(*ACTIONS[at]))
            at += 1
        commands.append(dict(label=step + "-snapshot-0", request=dict(op="snapshot")))
        rows.append(dict(step=step, command=len(commands)))
    commands.extend(action(*row) for row in ACTIONS[at:])
    return commands, rows


def inputs():
    commands, sequence = ordered()
    rows = {row["step"]: row for row in sequence}
    keys = [dict(step=step, key=key, process=PROCESS, pid=7, hwnd=17,
        command=rows[before]["command"], physical=False,
        messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]])
        for step, key, before in (("cancel-enter", 13, "cancel-focused"),
            ("cancel-escape", 27, "stale-refused"), ("confirm-enter", 13, "confirm-focused"))]
    pointer = [dict(step="outside-pointer", point=[4, 100], pid=7, hwnd=17,
        command=rows["final-confirmation"]["command"], physical=False,
        messages=[[0x200, 0], [0x201, 1], [0x202, 0]])]
    return dict(commands=commands, owned_keys=keys, pointer=pointer), rows, dict(pid=7, hwnd=17)


def surface():
    result = {ident: dict(control_type=50000, patterns=[10000], enabled=True, offscreen=False)
              for ident in (CONFIRM, CANCEL)}
    result["studio.clear.status"] = dict(name="Файлы библиотеки сохранятся", patterns=[])
    return result


def version(payload=b"retained exercise", reason=2):
    title = "Партия".encode()
    header = (b"PNRCOV01" + (1).to_bytes(8, "little") + (123).to_bytes(8, "little")
        + len(payload).to_bytes(4, "little") + bytes([reason]) + bytes.fromhex(digest(payload))
        + len(title).to_bytes(2, "little") + title)
    return header + bytes.fromhex(digest(header)) + payload


class ClearDocumentControls(unittest.TestCase):
    def test_confirmation_exposes_only_enabled_cancel_and_confirm(self):
        confirmation(surface())
        for ident in (CONFIRM, CANCEL):
            for field, value in (("enabled", False), ("offscreen", True), ("patterns", [])):
                bad = surface()
                bad[ident][field] = value
                with self.subTest(ident=ident, field=field), self.assertRaises(ValueError):
                    confirmation(bad)
        for ident in ("studio.play", "workspace.more", "unexpected.action"):
            bad = surface()
            bad[ident] = deepcopy(bad[CONFIRM])
            with self.subTest(ident=ident), self.assertRaises(ValueError): confirmation(bad)

    def test_preservation_explanation_is_required(self):
        bad = surface()
        del bad["studio.clear.status"]
        with self.assertRaises(ValueError): confirmation(bad)

    def test_hidden_confirm_or_play_and_provider_rebinding_are_rejected(self):
        commands, _ = ordered()
        command_contract(commands)
        for label, key, value in (("focus-confirm", "op", "invoke"),
            ("first-open", "id", "studio.play"), ("keep-old-confirm", "key", "fresh-provider"),
            ("stale-confirm", "key", "fresh-provider"), ("cue", "number", True)):
            bad = deepcopy(commands)
            next(row for row in bad if row["label"] == label)["request"][key] = value
            with self.subTest(label=label, key=key), self.assertRaises(ValueError): command_contract(bad)
        bad = deepcopy(commands)
        bad.insert(-1, action("hidden-confirm", "invoke", CONFIRM))
        with self.assertRaises(ValueError): command_contract(bad)

    def test_snapshot_reuse_and_action_boundary_substitution_are_rejected(self):
        commands, rows = ordered()
        observation_order(rows, commands)
        for target, source in (("cleared", "confirm-focused"), ("first-confirmation", "final-confirmation")):
            bad = deepcopy(rows)
            next(row for row in bad if row["step"] == target)["command"] = next(row for row in bad if row["step"] == source)["command"]
            with self.subTest(target=target), self.assertRaises(ValueError): observation_order(bad, commands)
        bad = deepcopy(commands)
        ordinal = next(row for row in rows if row["step"] == "cleared")["command"]
        bad.insert(ordinal - 1, action("hidden-confirm", "invoke", CONFIRM))
        with self.assertRaises(ValueError): observation_order(rows, bad)

    def test_keyboard_requires_exact_owned_messages_at_observed_focus(self):
        report, rows, owner = inputs()
        input_contract(report, rows, owner)
        for field, value in (("hwnd", 19), ("pid", 9), ("physical", True),
            ("command", rows["final-confirmation"]["command"]), ("messages", []), ("key", 32)):
            bad = deepcopy(report)
            bad["owned_keys"][-1][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): input_contract(bad, rows, owner)

    def test_keyboard_interval_rejects_hidden_operation(self):
        report, rows, owner = inputs()
        report["commands"][rows["cleared"]["command"] - 1] = action("hidden-confirm", "invoke", CONFIRM)
        with self.assertRaises(ValueError): input_contract(report, rows, owner)

    def test_outside_pointer_cannot_be_replaced_with_button_activation(self):
        report, rows, owner = inputs()
        for field, value in (("point", [500, 300]), ("hwnd", 19), ("messages", [])):
            bad = deepcopy(report)
            bad["pointer"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): input_contract(bad, rows, owner)

    def test_recovery_refuses_truncation_corruption_wrong_reason_and_empty_project(self):
        raw = version()
        self.assertEqual(recovery_payload(raw), b"retained exercise")
        for data in (raw[:-1], raw + b"x", b"broken!!" + raw[8:], raw[:-1] + b"X",
                     raw[:40] + bytes([raw[40] ^ 1]) + raw[41:], version(reason=1), version(payload=b"")):
            with self.subTest(bytes=len(data)), self.assertRaises(ValueError): recovery_payload(data)


if __name__ == "__main__":
    unittest.main()
