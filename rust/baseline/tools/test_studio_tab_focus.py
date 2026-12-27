"""Bootstrap contract controls; mocked channels are never native proof."""
import io
import json
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import patch

from accessibility_window import Client
from studio_tab_focus import (CLIENT_COMMAND_LIMIT, MAX_UIA_COMMANDS, TARGET,
                              focus_of, start_client)


class Child:
    def __init__(self):
        self.pid, self.returncode = 4242, None
        self.stdin = io.BytesIO()
        self.stdout = io.BytesIO((json.dumps(Client.ready_message) + "\n").encode())

    def poll(self):
        return self.returncode

    def kill(self):
        self.returncode = -9

    def wait(self, timeout):
        return self.returncode


class TabFocus(unittest.TestCase):
    def test_bootstrap_uses_budget_accepted_by_python_and_managed_channel(self):
        script = Path(__file__).with_name("accessibility_client.ps1").read_text(encoding="utf-8")
        allowed = re.search(r"ValidateSet\(([^)]+)\).*\$MaxCommands", script)
        self.assertIsNotNone(allowed)
        limits = tuple(int(value) for value in allowed.group(1).split(","))
        self.assertIn(CLIENT_COMMAND_LIMIT, limits)
        self.assertGreaterEqual(CLIENT_COMMAND_LIMIT, MAX_UIA_COMMANDS)
        with tempfile.TemporaryDirectory() as folder, \
                patch("accessibility_window.subprocess.Popen", return_value=Child()) as spawn:
            evidence = dict(commands=[])
            client = start_client(Path(folder), evidence)
            try:
                self.assertTrue(evidence["client_startup"]["ready"])
                self.assertEqual(client.command_limit, CLIENT_COMMAND_LIMIT)
                args = spawn.call_args.args[0]
                self.assertEqual(args[args.index("-MaxCommands") + 1], str(CLIENT_COMMAND_LIMIT))
                self.assertEqual(evidence["bounds"]["tabs"], 34)
                self.assertEqual(evidence["bounds"]["maximum_commands"], 702)
            finally:
                client.cleanup()

    def test_old_664_budget_is_rejected_before_spawning_a_channel(self):
        with tempfile.TemporaryDirectory() as folder, \
                patch("accessibility_window.subprocess.Popen") as spawn:
            with self.assertRaisesRegex(ValueError, "command budget"):
                Client(Path(folder), dict(commands=[]), startup_timeout=45, command_limit=664)
            spawn.assert_not_called()

    def test_only_unambiguous_enabled_visible_play_can_end_the_tab_search(self):
        play = dict(enabled=True, offscreen=False, focusable=True, control_type=50000,
                    patterns=[10000], focused=True)
        self.assertEqual(focus_of({TARGET: play}), TARGET)
        for field, value in (("enabled", False), ("offscreen", True), ("focusable", False),
                             ("control_type", 50020), ("patterns", [])):
            with self.subTest(field=field), self.assertRaises(ValueError):
                focus_of({TARGET: dict(play, **{field: value})})
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            focus_of({TARGET: play, "studio.pause": dict(focused=True)})

    def test_rehearsal_verification_requires_its_own_enabled_keyboard_target(self):
        verify = dict(enabled=True, offscreen=False, focusable=True, control_type=50000,
                      patterns=[10000], focused=False)
        pedal = dict(focused=True, control_type=50002, patterns=[10015])
        nodes = {"rehearsal.verify": verify, "rehearsal.pedal": pedal}
        self.assertEqual(focus_of(nodes, "rehearsal.verify"), "rehearsal.pedal")
        nodes["rehearsal.pedal"]["focused"] = False
        nodes["rehearsal.verify"]["focused"] = True
        self.assertEqual(focus_of(nodes, "rehearsal.verify"), "rehearsal.verify")
        for field, value in (("enabled", False), ("offscreen", True), ("focusable", False),
                             ("control_type", 50002), ("patterns", [])):
            with self.subTest(field=field), self.assertRaises(ValueError):
                focus_of({"rehearsal.verify": dict(verify, **{field: value})},
                         "rehearsal.verify")
        for target in (TARGET, "rehearsal.record", "rehearsal.pedal"):
            with self.subTest(target=target), self.assertRaises(ValueError):
                focus_of(nodes, target)


if __name__ == "__main__":
    unittest.main()
