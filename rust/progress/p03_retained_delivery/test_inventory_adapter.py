"""Offline retained-reader controls. No native application or calibration."""
import copy
from pathlib import Path, PurePosixPath, PureWindowsPath
import stat
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "rust/progress/p03_retained_return"))
import receipt
import test_receipt as fixtures
from inventory_adapter import ORIGINAL_RECEIPT_SHA256, _windows_order, original_inventory, windows_inventory


def row(name, size=1):
    return dict(file=name, bytes=size, sha256="a" * 64)


class AdapterContracts(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="pianino-delivery-inventory-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.original = receipt.inventory

    def tearDown(self):
        self.assertIs(receipt.inventory, self.original)

    def test_exact_original_callable_and_source(self):
        self.assertIs(original_inventory(receipt), self.original)
        self.assertEqual(receipt.digest(Path(receipt.__file__).read_bytes()), ORIGINAL_RECEIPT_SHA256)

    def test_mixed_case_relative_order_matches_windows_not_posix(self):
        rows = [row("sandbox/Local/config.bin"), row("sandbox/attempt-review.mid"),
                row("sandbox/output.log"), row("a.png")]
        windows = sorted(rows, key=lambda r: PureWindowsPath(r["file"]))
        posix = sorted(rows, key=lambda r: PurePosixPath(r["file"]))
        self.assertNotEqual(windows, posix)
        self.assertEqual(_windows_order(rows), windows)
        self.assertEqual({r["file"]: r for r in rows}, {r["file"]: r for r in _windows_order(rows)})

    def test_original_file_guards_and_exclusions_run_before_ordering(self):
        (self.root / "Local").mkdir()
        (self.root / "Local/config").write_bytes(b"retained-config")
        (self.root / "attempt.mid").write_bytes(b"synthetic-input")
        (self.root / "native.json").write_bytes(b"excluded-original-report")
        expected = sorted(self.original(self.root, exclude=("native.json",)),
                          key=lambda r: PureWindowsPath(r["file"]))
        with patch.object(receipt, "record", wraps=receipt.record) as hashed:
            with windows_inventory(receipt):
                self.assertEqual(receipt.inventory(self.root, exclude=("native.json",)), expected)
            self.assertEqual(hashed.call_count, 2)
            self.assertNotIn(self.root / "native.json", [call.args[0] for call in hashed.call_args_list])

    def test_original_byte_budget_is_not_bypassed(self):
        path = self.root / "too-large.bin"
        with path.open("wb") as stream:
            stream.truncate((16 << 20) + 1)
        with windows_inventory(receipt):
            with self.assertRaisesRegex(ValueError, "Produced files exceed bounded proof inventory"):
                receipt.inventory(self.root)

    def test_original_reparse_refusal_is_not_bypassed(self):
        path = self.root / "redirected.bin"
        path.write_bytes(b"synthetic")
        old_lstat = Path.lstat

        def observed(item, *args, **kwargs):
            if item == path:
                return SimpleNamespace(st_mode=stat.S_IFREG | 0o600, st_file_attributes=0x400)
            return old_lstat(item, *args, **kwargs)

        with patch.object(Path, "lstat", observed):
            with windows_inventory(receipt):
                with self.assertRaisesRegex(ValueError, "Redirected produced path"):
                    receipt.inventory(self.root)

    def test_duplicate_case_directory_alias_and_file_directory_collisions_refused(self):
        cases = [
            [row("a"), row("a")],
            [row("Local/a"), row("local/b")],
            [row("Local/a"), row("Local/A")],
            [row("file"), row("file/child")],
            [row("file/child"), row("file")],
        ]
        for rows in cases:
            with self.subTest(files=[r["file"] for r in rows]):
                with self.assertRaisesRegex(ValueError, "Duplicate or case-ambiguous"):
                    _windows_order(rows)

    def test_relative_path_aliases_and_windows_qualifiers_refused(self):
        for name in ("", "/x", "C:/x", "C:x", "//server/share", "a\\b", "a//b", "a/./b", "a/../b",
                     "a/stream:ads", "a/trailing.", "a/trailing "):
            with self.subTest(name=name):
                with self.assertRaises(ValueError):
                    _windows_order([row(name)])

    def test_malformed_descriptor_cannot_change_typed_inventory(self):
        for change in (lambda r: r.update(bytes=True), lambda r: r.update(bytes=1.0),
                       lambda r: r.update(sha256="A" * 64), lambda r: r.update(extra=False)):
            value = row("valid")
            change(value)
            with self.subTest(value=value):
                with self.assertRaisesRegex(ValueError, "descriptor differs"):
                    _windows_order([value])

    def test_context_restores_original_after_reader_error(self):
        with self.assertRaisesRegex(RuntimeError, "independent reader refusal"):
            with windows_inventory(receipt):
                raise RuntimeError("independent reader refusal")
        self.assertIs(receipt.inventory, self.original)

    def test_nested_context_refused_without_losing_outer(self):
        with windows_inventory(receipt):
            outer = receipt.inventory
            with self.assertRaisesRegex(ValueError, "Original inventory"):
                with windows_inventory(receipt):
                    self.fail("nested adapter admitted")
            self.assertIs(receipt.inventory, outer)
        self.assertIs(receipt.inventory, self.original)

    def test_changed_adapter_is_refused_and_original_restored(self):
        with self.assertRaisesRegex(ValueError, "changed during readback"):
            with windows_inventory(receipt):
                receipt.inventory = lambda root, **kw: []
        self.assertIs(receipt.inventory, self.original)

    def test_replaced_original_callable_refused(self):
        with patch.object(receipt, "inventory", lambda root, **kw: []):
            with self.assertRaisesRegex(ValueError, "Original inventory callable differs"):
                with windows_inventory(receipt):
                    self.fail("replaced original admitted")

    def test_wrong_source_bytes_refused_before_adaptation(self):
        path = self.root.joinpath(*("rust", "progress", "p03_retained_return", "receipt.py"))
        path.parent.mkdir(parents=True)
        path.write_bytes(Path(receipt.__file__).read_bytes() + b"\n")
        with patch.object(receipt, "__file__", str(path)):
            with self.assertRaisesRegex(ValueError, "Original receipt source bytes differ"):
                with windows_inventory(receipt):
                    self.fail("changed source admitted")


class UnchangedNativeReceiptContracts(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="pianino-delivery-native-reader-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.report, _ = fixtures.fixture(self.root)
        self.original = receipt.inventory
        self.report["produced_files"] = sorted(self.report["produced_files"],
                                                key=lambda row: PureWindowsPath(row["file"]))

    def verify(self):
        with windows_inventory(receipt):
            return receipt.verify_native(self.root, self.report)

    def tearDown(self):
        self.assertIs(receipt.inventory, self.original)

    def test_original_windows_representation_full_reader_passes_with_frozen_context(self):
        original_report = copy.deepcopy(self.report)
        before = self.original(self.root, exclude=("native.json",))
        if not receipt.same(before, self.report["produced_files"]):
            with self.assertRaisesRegex(ValueError, "Produced inventory drift/missing file"):
                receipt.verify_native(self.root, self.report)
        result = self.verify()
        self.assertEqual(result["full_takes"], 2)
        self.assertEqual(result["preserved_detail_pairs"], 2)
        self.assertEqual(result["calibration_responses"], 24)
        self.assertEqual(result["csv_exports"], 4)
        self.assertFalse(result["physical_sound"])
        self.assertTrue(receipt.same(self.report, original_report))

    def test_missing_file_refused(self):
        (self.root / self.report["produced_files"][0]["file"]).unlink()
        with self.assertRaisesRegex(ValueError, "Produced inventory drift/missing file"):
            self.verify()

    def test_extra_file_refused(self):
        (self.root / "extra.bin").write_bytes(b"unexpected")
        with self.assertRaisesRegex(ValueError, "Produced inventory drift/missing file"):
            self.verify()

    def test_same_length_hash_change_refused(self):
        path = self.root / self.report["produced_files"][0]["file"]
        raw = path.read_bytes()
        self.assertTrue(raw)
        path.write_bytes(bytes([raw[0] ^ 1]) + raw[1:])
        with self.assertRaisesRegex(ValueError, "Produced inventory drift/missing file"):
            self.verify()

    def test_report_reorder_is_not_normalized_or_ignored(self):
        self.report["produced_files"].reverse()
        with self.assertRaisesRegex(ValueError, "Produced inventory drift/missing file"):
            self.verify()

    def test_report_duplicate_is_not_collapsed(self):
        self.report["produced_files"].append(copy.deepcopy(self.report["produced_files"][0]))
        with self.assertRaisesRegex(ValueError, "Produced inventory drift/missing file"):
            self.verify()

    def test_other_native_context_guards_remain_active(self):
        self.report["calibration"]["decoded"]["offset_us"] += 1
        with self.assertRaisesRegex(ValueError, "Calibration aggregate drift"):
            self.verify()


if __name__ == "__main__":
    unittest.main()
