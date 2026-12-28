"""Native transport controls; fake API responses do not claim Windows execution."""
import ctypes as C
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from browser_window import MAIN_CLASS, Win32, WindowMessageError
from desktop_settings_window import Proof


class Clock:
    def __init__(self):
        self.now = 0.0

    def monotonic(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


def failure(message=0x8152, key=695, *, part=0, code=1460, hwnd=456):
    return WindowMessageError(hwnd, message, key, part, code, 1500)


def proof(replies):
    value = Proof.__new__(Proof)
    value.hwnd = 456
    value.process = SimpleNamespace(pid=123, poll=Mock(return_value=None))
    value.waiting_for, value.expected, value.evidence = "test", {}, {}
    owner = dict(pid=123, tid=17, name=MAIN_CLASS)

    def pid(hwnd, destination):
        destination._obj.value = owner["pid"]
        return owner["tid"]

    def class_name(hwnd, destination, length):
        destination.value = owner["name"]
        return len(owner["name"])

    value.ui = SimpleNamespace(message=Mock(side_effect=replies),
                               is_window=Mock(return_value=True),
                               pid=pid, class_name=class_name)
    return value, owner


class Transport(unittest.TestCase):
    def native(self, replies):
        value = Win32.__new__(Win32)
        value.P, value.I = C.c_size_t, C.c_ssize_t
        value.send = Mock(side_effect=replies)
        return value

    def test_zero_is_not_a_timeout_without_the_actual_timeout_error(self):
        for code in (0, 5, 1400, 1460):
            with self.subTest(code=code), patch.object(C, "set_last_error", create=True) as reset, \
                    patch.object(C, "get_last_error", return_value=code, create=True):
                value = self.native([0])
                with self.assertRaises(WindowMessageError) as result:
                    value.message(456, 0x8152, 695)
                error = result.exception
                self.assertEqual(error.error_code, code)
                self.assertEqual(error.timed_out, code == 1460)
                self.assertEqual((error.hwnd, error.message, error.wp, error.lp),
                                 (456, 0x8152, 695, 0))
                reset.assert_called_once_with(0)
                self.assertEqual(value.send.call_count, 1)

    def test_success_keeps_zero_and_signed_native_results(self):
        for result in (0, -1, 3):
            def send(*args):
                args[-1]._obj.value = C.c_size_t(result).value
                return 1
            with self.subTest(result=result), patch.object(C, "set_last_error", create=True), \
                    patch.object(C, "get_last_error", create=True) as get:
                value = self.native(send)
                self.assertEqual(value.message(456, 0x8152, 695), result)
                get.assert_not_called()

    def test_capture_budget_still_sends_exactly_once(self):
        with patch.object(C, "set_last_error", create=True):
            value = self.native([1])
            value.message(456, 0x815a, timeout_ms=8000)
        self.assertEqual(value.send.call_count, 1)
        self.assertEqual(value.send.call_args.args[1:6], (0x815a, 0, 0, 2, 8000))

    def test_invalid_budgets_never_send(self):
        value = self.native([1])
        for budget in (0, -1, 8001, 1.5, True):
            with self.subTest(budget=budget), self.assertRaisesRegex(ValueError, "bounded"):
                value.message(456, 0x815a, timeout_ms=budget)
        value.send.assert_not_called()


class Readiness(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        for name, replacement in (("monotonic", self.clock.monotonic), ("sleep", self.clock.sleep)):
            patcher = patch("desktop_settings_window.time." + name, replacement)
            patcher.start()
            self.addCleanup(patcher.stop)

    def test_transient_read_does_not_replay_the_predicate_or_its_action(self):
        value, _ = proof([failure(), 3])
        action = Mock()

        def prepared():
            action()
            return value.metric(695) == 3

        value.wait(prepared, "initial document", 20)
        action.assert_called_once_with()
        self.assertEqual(value.ui.message.call_count, 2)
        self.assertTrue(all(call.args == (456, 0x8152, 695, 0)
                            for call in value.ui.message.call_args_list))
        row, = value.evidence["diagnostic_message_failures"]
        self.assertEqual((row["pid"], row["tid"], row["win32_error"], row["retry_sent"]),
                         (123, 17, 1460, True))
        self.assertIsNone(value._read_deadline)

    def test_sound_read_is_bounded_and_scalar_result_remains_authoritative(self):
        value, _ = proof([failure(0x8153, 80), 0])
        value.wait(lambda: value.sound(80) == 0, "closed sound")
        self.assertEqual(value.ui.message.call_count, 2)
        self.assertEqual(value.ui.message.call_args.args, (456, 0x8153, 80, 0))

    def test_three_timeouts_stop_the_read_without_a_fourth_attempt(self):
        value, _ = proof([failure()] * 4)
        with self.assertRaises(WindowMessageError):
            value.wait(lambda: value.metric(695) == 3, "initial document", 20)
        self.assertEqual(value.ui.message.call_count, 3)
        self.assertEqual([r["retry_sent"] for r in value.evidence["diagnostic_message_failures"]],
                         [True, True, False])

    def test_generic_denied_invalid_and_mismatched_failures_are_not_retried(self):
        for error in (failure(code=0), failure(code=5), failure(code=1400),
                      failure(hwnd=789), failure(key=697), failure(message=0x100),
                      ValueError("malformed evidence")):
            value, _ = proof([error, 3])
            with self.subTest(error=error), self.assertRaises(ValueError):
                value.wait(lambda: value.metric(695) == 3, "initial document")
            self.assertEqual(value.ui.message.call_count, 1)

    def test_foreign_or_dead_window_fails_before_any_read(self):
        for change in (lambda v, o: o.update(pid=999), lambda v, o: o.update(tid=0),
                       lambda v, o: o.update(name="ForeignClass"),
                       lambda v, o: setattr(v.ui.is_window, "return_value", False),
                       lambda v, o: setattr(v.process.poll, "return_value", 1)):
            value, owner = proof([3])
            change(value, owner)
            with self.subTest(change=change), self.assertRaises(ValueError):
                value.wait(lambda: value.metric(695) == 3, "initial document")
            value.ui.message.assert_not_called()

    def test_owner_change_after_timeout_or_success_never_passes(self):
        for timed_out in (False, True):
            value, owner = proof([])

            def send(*args, **kwargs):
                owner["tid"] += 1
                if timed_out:
                    raise failure()
                return 3

            value.ui.message.side_effect = send
            with self.subTest(timed_out=timed_out), self.assertRaisesRegex(ValueError, "owner changed"):
                value.wait(lambda: value.metric(695) == 3, "initial document")
            self.assertEqual(value.ui.message.call_count, 1)

    def test_actual_deadline_bounds_native_send_and_is_never_restarted(self):
        value, _ = proof([])

        def send(*args, **kwargs):
            self.assertGreater(kwargs["timeout_ms"], 0)
            self.assertLessEqual(kwargs["timeout_ms"], 125)
            self.clock.now += .125
            raise failure()

        value.ui.message.side_effect = send
        with self.assertRaises(WindowMessageError):
            value.wait(lambda: value.metric(695) == 3, "short existing deadline", .125)
        self.assertEqual(value.ui.message.call_count, 1)
        self.assertEqual(self.clock.now, .125)

    def test_late_success_is_not_accepted(self):
        value, _ = proof([])

        def send(*args, **kwargs):
            self.clock.now += 2
            return 3

        value.ui.message.side_effect = send
        with self.assertRaisesRegex(ValueError, "after deadline"):
            value.wait(lambda: value.metric(695) == 3, "deadline", 1)
        self.assertEqual(value.ui.message.call_count, 1)

    def test_changed_functional_expectation_still_times_out(self):
        value, _ = proof([])
        value.ui.message.side_effect = None
        value.ui.message.return_value = 2
        with self.assertRaisesRegex(AssertionError, "timeout: initial document"):
            value.wait(lambda: value.metric(695) == 3, "initial document", .1)
        self.assertLessEqual(self.clock.now, .1)
        self.assertNotIn("diagnostic_message_failures", value.evidence)

    def test_hold_release_and_keyboard_actions_remain_single_sends(self):
        for operation, error in ((lambda v: v.metric(690, 1), failure(key=690, part=1)),
                                 (lambda v: v.key(13), failure(0x100, 13, part=1))):
            value, _ = proof([error, 1])
            with self.subTest(operation=operation), self.assertRaises(WindowMessageError):
                value.wait(lambda: operation(value), "single action")
            self.assertEqual(value.ui.message.call_count, 1)
            self.assertNotIn("diagnostic_message_failures", value.evidence)

    def test_reads_outside_wait_keep_the_original_single_send(self):
        value, _ = proof([failure(), 3])
        with self.assertRaises(WindowMessageError):
            value.metric(695)
        value.ui.message.assert_called_once_with(456, 0x8152, 695, 0)

    def test_nested_wait_keeps_and_restores_the_outer_deadline(self):
        value, _ = proof([3])
        value._read_deadline = .125
        value.wait(lambda: value.metric(695) == 3, "nested", 20)
        self.assertLessEqual(value.ui.message.call_args.kwargs["timeout_ms"], 125)
        self.assertEqual(value._read_deadline, .125)


class Capture(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.value, self.owner = proof([])
        self.value.work, self.value.output, self.value.size = self.root, self.root, (16, 16)
        self.value.evidence["captures"] = []
        self.raw = b"".join(bytes((i % 8, 40, 180 + i % 8, 0)) for i in range(256))

    def files(self):
        (self.root / "direct.bgra").write_bytes(self.raw)
        (self.root / "submitted.bgra").write_bytes(self.raw)

    def test_one_successful_native_completion_binds_actual_new_pixels(self):
        self.files()  # A prior capture cannot be used for this request.

        def send(*args, **kwargs):
            self.assertFalse((self.root / "direct.bgra").exists())
            self.assertFalse((self.root / "submitted.bgra").exists())
            self.files()
            return 1

        self.value.ui.message.side_effect = send
        self.value.capture("frame.png")
        self.value.ui.message.assert_called_once_with(456, 0x815a, timeout_ms=8000)
        request, = self.value.evidence["capture_requests"]
        self.assertEqual((request["requests"], request["native_result"], request["completed"]),
                         (1, 1, True))
        self.assertEqual(len(self.value.evidence["captures"]), 1)
        self.assertTrue((self.root / "frame.png").is_file())

    def test_files_after_timeout_or_refusal_do_not_prove_completion(self):
        for response in (failure(0x815a, 0), failure(0x815a, 0, code=0), 0):
            self.value.evidence["capture_requests"] = []
            self.value.ui.message.reset_mock()

            def send(*args, **kwargs):
                self.files()
                if isinstance(response, Exception):
                    raise response
                return response

            self.value.ui.message.side_effect = send
            with self.subTest(response=response), self.assertRaises(ValueError):
                self.value.capture("frame.png")
            self.assertEqual(self.value.ui.message.call_count, 1)
            self.assertFalse(self.value.evidence["capture_requests"][0]["completed"])
            self.assertFalse((self.root / "frame.png").exists())
            self.assertEqual(self.value.evidence["captures"], [])

    def test_owner_change_during_capture_cannot_publish_an_image(self):
        def send(*args, **kwargs):
            self.files()
            self.owner["tid"] += 1
            return 1

        self.value.ui.message.side_effect = send
        with self.assertRaisesRegex(ValueError, "owner changed"):
            self.value.capture("frame.png")
        self.assertFalse((self.root / "frame.png").exists())
        self.assertEqual(self.value.ui.message.call_count, 1)

    def test_native_success_still_requires_equal_complete_pixels(self):
        for changed in (b"short", bytes(len(self.raw))):
            def send(*args, **kwargs):
                self.files()
                (self.root / "submitted.bgra").write_bytes(changed)
                return 1

            self.value.ui.message.side_effect = send
            with self.subTest(changed=len(changed)), self.assertRaisesRegex(ValueError, "differs"):
                self.value.capture("frame.png")
            self.assertFalse((self.root / "frame.png").exists())
            self.assertEqual(self.value.evidence["captures"], [])


if __name__ == "__main__":
    unittest.main()
