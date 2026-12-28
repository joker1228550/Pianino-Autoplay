"""Version and signed-clock boundaries for independently decoded game archives."""
import copy
import hashlib
import unittest

from attempt_review_receipt import ROOT, SELF_FIXTURE, decode_detail, encode_test_detail


def signed_fixture(mode):
    value = decode_detail((ROOT / SELF_FIXTURE).read_bytes())
    value["snapshot"]["plan"].update(mode=mode, virtual_keys=True)
    value["snapshot"].update(outcome=2, reached_frame=0, reached_before_source=220,
        score=dict(points=0, combo=0, best_combo=0, results=[0, 0, 0, 0, 1]),
        events=[dict(id=1, grade=4, attack_id=None, expected_frame=None, actual_frame=None,
                     actual_before_source=441, expected_pitch=None, actual_pitch=55, error_ms=None)])
    return value


class GameArchiveFormats(unittest.TestCase):
    def test_legacy_unsigned_golden_bytes_remain_exact(self):
        raw = (ROOT / SELF_FIXTURE).read_bytes()
        self.assertEqual(hashlib.sha256(raw).hexdigest(),
                         "635688bbe0997df1b7aed6dac8e45129f070524053ec626a85a74526272874f1")
        self.assertEqual(encode_test_detail(decode_detail(raw)), raw)

    def test_all_signed_versions_remain_explicit(self):
        for mode, magic in ((2, b"PNREVIEW2"), (4, b"PNREVIEW3"), (5, b"PNREVIEW4")):
            with self.subTest(mode=mode):
                value = signed_fixture(mode)
                raw = encode_test_detail(value)
                self.assertEqual(raw[:9], magic)
                decoded = decode_detail(raw)
                self.assertEqual(decoded["snapshot"], value["snapshot"])
                self.assertEqual(encode_test_detail(decoded), raw)

    def test_adaptive_version_also_required_without_negative_events(self):
        value = decode_detail((ROOT / SELF_FIXTURE).read_bytes())
        value["snapshot"]["plan"].update(mode=5, virtual_keys=True)
        raw = encode_test_detail(value)
        self.assertEqual(raw[:9], b"PNREVIEW4")
        self.assertEqual(encode_test_detail(decode_detail(raw)), raw)

    def test_rehashed_version_relabel_cannot_change_game_mode(self):
        for mode in (2, 4, 5):
            raw = encode_test_detail(signed_fixture(mode))
            for version in (1, 2, 3, 4):
                if raw[:9] == f"PNREVIEW{version}".encode():
                    continue
                with self.subTest(mode=mode, version=version):
                    payload = f"PNREVIEW{version}".encode() + raw[9:-32]
                    with self.assertRaises(ValueError):
                        decode_detail(payload + hashlib.sha256(payload).digest())

    def test_adaptive_allows_contiguous_phrases_below_ceiling(self):
        value = signed_fixture(5)
        value["snapshot"]["plan"]["phrases"] = [dict(start=0, end=4, level=0),
                                                  dict(start=4, end=9, level=1)]
        self.assertEqual(decode_detail(encode_test_detail(value))["snapshot"], value["snapshot"])
        for mode in (2, 4):
            bad = copy.deepcopy(value)
            bad["snapshot"]["plan"]["mode"] = mode
            with self.assertRaises(ValueError):
                decode_detail(encode_test_detail(bad))

    def test_adaptive_rejects_phrase_gaps_over_ceiling_and_nonvirtual_mode(self):
        for change in ("gap", "over_ceiling", "nonvirtual", "fragment", "unknown_mode"):
            with self.subTest(change=change):
                value = signed_fixture(5)
                plan = value["snapshot"]["plan"]
                if change == "gap": plan["phrases"] = [dict(start=1, end=9, level=1)]
                elif change == "over_ceiling": plan["phrases"][0]["level"] = 2
                elif change == "nonvirtual": plan["virtual_keys"] = False
                elif change == "fragment": plan["start"] = 1
                else: plan["mode"] = 6
                with self.assertRaises(ValueError):
                    decode_detail(encode_test_detail(value))

    def test_signed_adaptive_clock_cannot_escape_preroll_or_claim_completion(self):
        for field, value in (("reached_before_source", 2_890_095),
                             ("reached_frame", 1), ("outcome", 1)):
            with self.subTest(field=field, value=value):
                bad = signed_fixture(5)
                bad["snapshot"][field] = value
                with self.assertRaises(ValueError):
                    decode_detail(encode_test_detail(bad))

    def test_all_truncations_of_new_signed_archive_are_refused(self):
        raw = encode_test_detail(signed_fixture(5))
        for end in range(len(raw)):
            with self.assertRaises(ValueError):
                decode_detail(raw[:end])


if __name__ == "__main__":
    unittest.main()
