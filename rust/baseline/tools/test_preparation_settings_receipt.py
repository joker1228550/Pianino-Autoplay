"""Pure negative controls for a receipt, never native preparation evidence."""
from copy import deepcopy
import unittest

from preparation_settings_receipt import POINTER_POINTS, POINTER_SEQUENCE, pointer_contract


def fixture():
    rows = []
    for ordinal, (launch, action) in enumerate(POINTER_SEQUENCE, 1):
        x, y = POINTER_POINTS[action]
        point = x | y << 16
        rows.append(dict(ordinal=ordinal, launch=launch, action=action,
            pid=4240 + launch, hwnd=1000 + launch, **{"class":"Pianino.Neon.Preview.M1"},
            client=[880, 520], dpi=96, visible=True, enabled=True, frame=0, audition=0,
            point=[x, y], dispatch="PostMessageW", physical=False,
            messages=[dict(message=message, wp=flag, lp=point, queued=True)
                      for message, flag in ((0x200, 0), (0x201, 1), (0x202, 0))]))
    return rows


class PointerReceipt(unittest.TestCase):
    def test_complete_three_launch_sequence_has_eight_explicit_panel_opens(self):
        rows = fixture()
        self.assertEqual(pointer_contract(rows), 12)
        self.assertEqual(sum(row["action"] == "preparation" for row in rows), 8)

    def test_rejects_missing_repeated_or_reordered_pointer_actions(self):
        rows = fixture()
        for changed in (None, rows[:-1], rows + [rows[-1]], [rows[1], rows[0], *rows[2:]]):
            with self.subTest(changed=changed is None), self.assertRaises(ValueError):
                pointer_contract(changed)

    def test_rejects_sent_input_owner_changes_active_playback_and_changed_geometry(self):
        changes = (("dispatch", "SendMessageTimeoutW"), ("physical", True),
                   ("pid", 9000), ("hwnd", 9999), ("launch", 2), ("ordinal", True),
                   ("class", "Foreign.Window"), ("client", [880, 521]), ("dpi", 120),
                   ("visible", False), ("enabled", False), ("enabled", 1),
                   ("frame", 1), ("audition", 1), ("point", [416, 313]))
        for key, value in changes:
            rows = fixture()
            rows[2][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                pointer_contract(rows)
        rows = fixture()
        for row in rows:
            if row["launch"] == 2:
                row["pid"] = rows[0]["pid"]
        with self.assertRaises(ValueError):
            pointer_contract(rows)

    def test_rejects_missing_duplicate_partial_or_unqueued_button_pairs(self):
        messages = fixture()[2]["messages"]
        changes = [messages[:-1], messages + [messages[-1]],
                   [messages[0], messages[2], messages[1]]]
        for key, value in (("message", 0x203), ("wp", True), ("lp", 0),
                           ("queued", False), ("queued", 1)):
            changed = deepcopy(messages)
            changed[1][key] = value
            changes.append(changed)
        for changed in changes:
            rows = fixture()
            rows[2]["messages"] = changed
            with self.subTest(messages=changed), self.assertRaises(ValueError):
                pointer_contract(rows)


if __name__ == "__main__":
    unittest.main()
