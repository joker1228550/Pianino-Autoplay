"""Regression for the real Portable metadata growth seen in native 93eadf7."""
import json
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
from package_portable import build_metadata  # noqa: E402


class PortableMetadataTests(unittest.TestCase):
    def test_many_layout_rows_fit_without_losing_any_values(self):
        value = {"version": "3.18.7", "release_accepted": False,
                 "layout": [[{"control": "Название", "x": i, "y": 5, "width": 64, "height": 20}
                             for i in range(90)] for _ in range(6)]}
        pretty = (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        self.assertGreater(len(pretty), 64 << 10)
        raw = build_metadata(value)
        self.assertLessEqual(len(raw), 64 << 10)
        self.assertEqual(json.loads(raw), value)
        self.assertTrue(raw.endswith(b"\n"))

    def test_member_bound_is_retained_at_its_exact_boundary(self):
        # JSON object overhead for {"x":"..."} and the final LF is nine bytes.
        self.assertEqual(len(build_metadata({"x": "a" * ((64 << 10) - 9)})), 64 << 10)
        with self.assertRaisesRegex(ValueError, "64 KiB"):
            build_metadata({"x": "a" * ((64 << 10) - 8)})


if __name__ == "__main__":
    unittest.main()
