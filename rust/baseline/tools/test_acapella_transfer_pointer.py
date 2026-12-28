"""Owned transfer-route controls using synthetic reads, never native evidence."""
from copy import deepcopy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock

from acapella_transfer_receipt import POINTER_SEQUENCE, SCHEMA, pointer_contract
from test_midi_import_settings_receipt import load_dispatch, proof_fixture
from test_studio_action_point import bound_fixture

PROCESSES = [4241, 4242, 4243, 4244]


def fixture(root):
    rows = []
    for ordinal, (launch, action) in enumerate(POINTER_SEQUENCE, 1):
        # Different legal positions prove that the reader follows the live
        # button's retained bounds rather than substituting another constant.
        x, y = 580 + ordinal, 175
        packed = x | y << 16
        row = dict(ordinal=ordinal, launch=launch, action=action,
            pid=PROCESSES[launch - 1], hwnd=1000 + launch,
            **{"class": "Pianino.Neon.Preview.M1"}, client=[880, 520], dpi=96,
            visible=True, enabled=True, frame=0, audition=0, point=[x, y],
            dispatch="PostMessageW", physical=False,
            messages=[dict(message=message, wp=flag, lp=packed, queued=True)
                      for message, flag in ((0x200, 0), (0x201, 1), (0x202, 0))])
        rows.append(bound_fixture(root, row, SCHEMA, "studio.music", (x, y)))
    return rows


class TransferPointer(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def test_all_five_opens_bind_four_processes_and_the_current_music_button(self):
        self.assertEqual(pointer_contract(fixture(self.root), PROCESSES, self.root), 5)

    def test_old_coordinate_cannot_satisfy_the_retained_read(self):
        rows = fixture(self.root)
        for index in range(len(rows)):
            changed = deepcopy(rows)
            changed[index]["point"] = [512, 175]
            for message in changed[index]["messages"]:
                message["lp"] = 512 | 175 << 16
            with self.subTest(index=index), self.assertRaises(ValueError):
                pointer_contract(changed, PROCESSES, self.root)

    def test_reused_read_foreign_owner_and_partial_dispatch_are_refused(self):
        rows = fixture(self.root)
        changes = (("preparation", rows[0]["preparation"]), ("pid", 4241),
                   ("hwnd", 1001), ("messages", rows[1]["messages"][:-1]),
                   ("dispatch", "SendMessageW"), ("frame", 1), ("audition", 1))
        for key, value in changes:
            changed = deepcopy(rows)
            changed[1][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                pointer_contract(changed, PROCESSES, self.root)

    def test_dispatch_uses_current_bounds_and_sends_only_one_queued_pair(self):
        proof, _ = proof_fixture()
        proof.evidence["schema"] = SCHEMA
        reference = dict(file="fixture-only-retained-read")
        prepare = Mock(return_value=([588, 175], reference))
        load_dispatch(prepare)(proof, "library")
        prepare.assert_called_once_with(1001, 4241, "studio.music", proof.output, SCHEMA, 1)
        packed = 588 | 175 << 16
        self.assertEqual(proof.ui.posted, [(1001, message, flag, packed)
            for message, flag in ((0x200, 0), (0x201, 1), (0x202, 0))])
        self.assertEqual(proof.evidence["pointers"][0]["preparation"], reference)


if __name__ == "__main__":
    unittest.main()
