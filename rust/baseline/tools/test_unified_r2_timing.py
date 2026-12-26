"""Model the real R2 producer input recipe; this is not Windows evidence."""
import ast
from pathlib import Path
from types import SimpleNamespace
import unittest

from accessibility_receipt import require
from unified_r2_receipt import HIT_TIMES, OFFER_HIT_TIMES


class Clock:
    def __init__(self, milliseconds):
        self.now = milliseconds / 1000

    def monotonic(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


def producer_methods(clock):
    # Execute the original scheduler and WM_KEYDOWN/WM_KEYUP recipe without
    # importing its Windows-only adapters or copying the method under test.
    source = Path(__file__).with_name("unified_r2_window.py")
    parsed = ast.parse(source.read_text(encoding="utf-8"))
    proof = next(node for node in parsed.body if isinstance(node, ast.ClassDef) and node.name == "Proof")
    methods = [node for node in proof.body if isinstance(node, ast.FunctionDef)
               and node.name in ("strike", "playing_strikes")]
    namespace = dict(time=clock, require=require)
    exec(compile(ast.Module(body=methods, type_ignores=[]), str(source), "exec"), namespace)
    return namespace


class TimedWindow:
    def __init__(self, entered_ms, snapshot_ms):
        self.clock = Clock(entered_ms)
        methods = producer_methods(self.clock)
        self.strike = methods["strike"].__get__(self)
        self.playing_strikes = methods["playing_strikes"].__get__(self)
        self.snapshot_ms = snapshot_ms
        self.running, self.offset = True, 20125
        self.hwnd, self.process = 42, SimpleNamespace(pid=71)
        self.evidence = dict(strikes=[], offer_strikes=[])
        self.inputs, self.snapshots, self.checks = [], [], []
        self.ui = SimpleNamespace(message=self.message)

    def owned(self):
        require(self.hwnd == 42 and self.process.pid == 71, "owned window changed")

    def metric(self, key):
        if key == 57:
            return self.offset
        require(key == 0, "unexpected clock read")
        return int(self.clock.now * 44100)

    def phase(self):
        return "Playing" if self.running else "Ready"

    def wait(self, test, why, seconds):
        self.checks.append((why, seconds))
        require(test(), "actual start or offset not ready")

    def observe(self, step, *, phase, check):
        require(self.phase() == phase and check({}), "invalid Playing observation")
        self.clock.sleep(self.snapshot_ms / 1000)
        self.snapshots.append((step, self.metric(0)))

    def message(self, hwnd, message, key, lparam):
        require(hwnd == self.hwnd, "input escaped its owned window")
        self.inputs.append((message, key, lparam, self.metric(0)))


class TimedInputTests(unittest.TestCase):
    # Exact retained Playing snapshot times and exit frames from native 618.
    # The clock was already advancing when each full tree capture began.
    DELAYS = ((505.352, 28041), (537.9459, 25800))

    def window(self, snapshot_ms, exit_frame):
        return TimedWindow(exit_frame / 44.1 - snapshot_ms, snapshot_ms)

    def test_original_observe_first_sequence_reproduces_the_late_first_input(self):
        for delay, frame in self.DELAYS:
            window = self.window(delay, frame)
            window.observe("playing", phase="Playing", check=lambda _: True)
            window.strike(OFFER_HIT_TIMES[0], offer_take=1)
            actual = window.evidence["offer_strikes"][0]["before_frame"]
            error_ms = actual / 44.1 - 500 - 20.125
            with self.subTest(snapshot_ms=delay):
                self.assertAlmostEqual(actual, frame, delta=1)
                self.assertGreater(error_ms, 35)
        # The retained first take specifically exceeded the 90 ms promotion
        # bound; the product must continue to reject that earned-level claim.
        self.assertGreater(28041 / 44.1 - 500 - 20.125, 90)

    def test_actual_recipe_keeps_three_and_four_input_deadlines_with_slow_snapshot(self):
        for delay, frame in self.DELAYS:
            for times, take in ((HIT_TIMES, None), (OFFER_HIT_TIMES, 1), (OFFER_HIT_TIMES, 2)):
                window = self.window(delay, frame)
                window.playing_strikes("playing", times, offer_take=take)
                rows = window.evidence["strikes" if take is None else "offer_strikes"]
                with self.subTest(snapshot_ms=delay, take=take):
                    self.assertEqual([row["planned_ms"] for row in rows], list(times))
                    self.assertEqual(len(window.snapshots), 1)
                    self.assertEqual(len(window.inputs), 2 * len(times))
                    self.assertEqual(window.checks, [("playing actual clock ready", 20)])
                    self.assertLess(rows[0]["after_frame"], window.snapshots[0][1])
                    self.assertLess(window.snapshots[0][1], rows[1]["before_frame"])
                    for index, row in enumerate(rows):
                        down, up = window.inputs[index*2:index*2+2]
                        self.assertEqual(down[:3], (0x100, 0x54, 1 | (20 << 16)))
                        self.assertEqual(up[:3], (0x101, 0x54, 1 | (20 << 16) | (1 << 30) | (1 << 31)))
                        self.assertLessEqual(row["before_frame"], down[3])
                        self.assertLessEqual(up[3], row["after_frame"])
                        self.assertFalse(row["physical"])
                        self.assertEqual(row.get("take"), take)
                        # Planned attacks are 4 ms ahead of the original
                        # note; retain the confirmed 20.125 ms input offset.
                        error_ms = down[3] / 44.1 - (row["planned_ms"] + 4) - 20.125
                        self.assertLess(abs(error_ms), 35)

    def test_unstarted_clock_or_wrong_offset_never_delivers_owned_input(self):
        for running, offset in ((False, 20125), (True, 0)):
            window = TimedWindow(0, 505.352)
            window.running, window.offset = running, offset
            with self.subTest(running=running, offset=offset), self.assertRaises(ValueError):
                window.playing_strikes("playing", OFFER_HIT_TIMES, offer_take=1)
            self.assertEqual(window.inputs, [])
            self.assertEqual(window.snapshots, [])


if __name__ == "__main__":
    unittest.main()
