"""Seek geometry regressions; synthetic UIA dictionaries are not native proof."""
from copy import deepcopy
import unittest

from manual_feedback_window import seek_points


def nodes():
    return {
        "pianino.studio": dict(enabled=True, offscreen=False, bounds=[28, 51, 880, 520]),
        "studio.seek": dict(enabled=True, offscreen=False, focusable=True,
                            control_type=50015, parent="pianino.studio", patterns=[10003],
                            range_readonly=False, bounds=[296, 440, 520, 29]),
    }


class ManualSeekGeometry(unittest.TestCase):
    def test_r2_sidebar_keeps_actual_half_quarter_and_eighth_positions(self):
        current = nodes()
        self.assertEqual(seek_points(current, [28, 51, 880, 520]),
                         dict(half=[528, 403], quarter=[402, 403], eighth=[339, 403]))
        self.assertNotEqual(seek_points(current, [28, 51, 880, 520])["half"][0], 440)
        # The same reader follows a legacy Studio without a sidebar.
        current["studio.seek"]["bounds"] = [120, 440, 696, 29]
        self.assertEqual(seek_points(current, [28, 51, 880, 520]),
                         dict(half=[440, 403], quarter=[270, 403], eighth=[185, 403]))

    def test_screen_origin_never_becomes_a_client_input_coordinate(self):
        current = nodes()
        for item in current.values():
            item["bounds"][0] += 1920
            item["bounds"][1] += 250
        self.assertEqual(seek_points(current, [1948, 301, 880, 520]),
                         dict(half=[528, 403], quarter=[402, 403], eighth=[339, 403]))

    def test_unowned_disabled_hidden_or_changed_scale_seek_is_refused(self):
        for key, value in (("enabled", False), ("offscreen", True), ("focusable", False),
                           ("control_type", 50000), ("parent", "other"), ("patterns", []),
                           ("range_readonly", True), ("bounds", [901, 440, 520, 29]),
                           ("bounds", [296, 440, 520, 58]),
                           ("bounds", [296.5, 440, 520, 29])):
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                current = deepcopy(nodes())
                current["studio.seek"][key] = value
                seek_points(current, [28, 51, 880, 520])
        with self.assertRaisesRegex(ValueError, "physical client"):
            seek_points(nodes(), [29, 51, 880, 520])


if __name__ == "__main__":
    unittest.main()
