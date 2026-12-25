import contextlib
import copy
import io
import json
from pathlib import Path
import stat
import struct
import tempfile
import types
import unittest
from unittest import mock
import zipfile

import delivery as d


def original_producer(pin, reader="a" * 40):
    steps = {
        "controls": [dict(name="controls", status="completed", conclusion="success")],
        "native": [dict(name=name, status="completed", conclusion="success") for name in d.NATIVE_STEPS],
        "readback": [dict(name=d.FAILURE_STEP, status="completed", conclusion="failure")],
    }
    return dict(schema="pianino.p03-delivery.producer.v1", reader_commit=reader, repository=d.REPO,
        run=dict(id=d.RUN, run_attempt=1, head_sha=d.BASE, tree_id=d.TREE, path=pin["original_workflow"],
                 status="completed", conclusion="failure", repository=d.REPO, head_repository=d.REPO),
        artifact=copy.deepcopy(pin["artifact"]),
        jobs=[dict(id=pin["jobs"][name]["id"], name=name, status="completed",
                   conclusion=pin["jobs"][name]["conclusion"], steps=steps[name])
              for name in ("controls", "native", "readback")])


def archive_bytes(rows):
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, value in rows:
            if isinstance(name, str):
                # ZipInfo(str) sanitizes host separators before writing. The
                # refusal fixture needs the requested bytes in both ZIP names.
                entry = zipfile.ZipInfo()
                entry.filename = entry.orig_filename = name
                entry.compress_type = archive.compression
                name = entry
            archive.writestr(name, value)
    return stream.getvalue()


def raw_archive_names(raw):
    end = raw.rindex(b"PK\x05\x06")
    count = struct.unpack_from("<H", raw, end + 10)[0]
    central = struct.unpack_from("<I", raw, end + 16)[0]
    names = []
    for _ in range(count):
        assert raw[central:central + 4] == b"PK\x01\x02"
        length, extra, comment = struct.unpack_from("<HHH", raw, central + 28)
        local = struct.unpack_from("<I", raw, central + 42)[0]
        assert raw[local:local + 4] == b"PK\x03\x04"
        local_length = struct.unpack_from("<H", raw, local + 26)[0]
        names.append((raw[local + 30:local + 30 + local_length], raw[central + 46:central + 46 + length]))
        central += 46 + length + extra + comment
    assert central == end
    return names


class DeliveryControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.pin = d.pins()

    def test_typed_comparison_does_not_accept_boolean_as_number(self):
        for expected, supplied in ((1, True), (0, False), (1, 1.0), ({"id": 1}, {"id": True}),
                                   ([0], [False]), ({"a": 1}, {"a": 1, "b": 0})):
            with self.subTest(supplied=supplied), self.assertRaises(ValueError):
                d.exact(supplied, expected, "control")

    def test_duplicate_nonfinite_and_unbounded_json_refused(self):
        for data in (b'{"id":1,"id":2}', b'{"id":NaN}', b'{"id":Infinity}', b" " * ((8 << 20) + 1)):
            with self.subTest(data=data[:30]), self.assertRaises(ValueError):
                d.parse(data)

    def test_source_bound_pins_require_original_failure_and_exact_coverage(self):
        for mutation in (lambda p: p.update(original_conclusion="success"),
                         lambda p: p.update(original_attempt=True),
                         lambda p: p["source_counts"].update(original_unique=851),
                         lambda p: p["failure"].update(error="another failure")):
            value = copy.deepcopy(self.pin); mutation(value)
            with mock.patch.object(d, "read", return_value=json.dumps(value).encode()), self.assertRaises(ValueError):
                d.pins()

    def test_exact_original_producer_preserves_success_and_failure(self):
        value = original_producer(self.pin)
        self.assertEqual(d.producer(value, self.pin, "a" * 40), value)
        for mutation in (lambda p: p["run"].update(conclusion="success"),
                         lambda p: p["run"].update(run_attempt=True),
                         lambda p: p["run"].update(head_sha="b" * 40),
                         lambda p: p.update(reader_commit="b" * 40),
                         lambda p: p["artifact"].update(expired=0),
                         lambda p: p["artifact"].update(digest="sha256:" + "0" * 64)):
            value = original_producer(self.pin); mutation(value)
            with self.assertRaises(ValueError):
                d.producer(value, self.pin, "a" * 40)

    def test_native_success_cannot_hide_other_failure_or_missing_step(self):
        mutations = (
            lambda p: p["jobs"][1]["steps"].pop(),
            lambda p: p["jobs"][1]["steps"].append(copy.deepcopy(p["jobs"][1]["steps"][0])),
            lambda p: p["jobs"][1]["steps"][0].update(conclusion="failure"),
            lambda p: p["jobs"][2]["steps"][0].update(name="unrelated failure"),
            lambda p: p["jobs"][2]["steps"].append(dict(name="extra", status="completed", conclusion="failure")),
            lambda p: p["jobs"].__setitem__(2, copy.deepcopy(p["jobs"][1])),
        )
        for mutation in mutations:
            value = original_producer(self.pin); mutation(value)
            with self.assertRaises(ValueError):
                d.producer(value, self.pin, "a" * 40)

    def _archive(self, rows, *, name="source.zip"):
        raw = archive_bytes(rows); path = self.root / name; path.write_bytes(raw)
        return path, dict(size_in_bytes=len(raw), digest="sha256:" + d.digest(raw))

    def test_exact_archive_extraction_preserves_hidden_and_empty_files(self):
        path, pin = self._archive((("proof/native/.writing", b"actual"), ("proof/stderr.log", b"")))
        output = self.root / "unpacked"
        result = d.inspect_archive(path, pin, output)
        self.assertTrue(result["crc_verified"])
        self.assertEqual((output / "proof/native/.writing").read_bytes(), b"actual")
        self.assertEqual((output / "proof/stderr.log").read_bytes(), b"")
        self.assertEqual(len(result["files"]), 2)

    def test_archive_digest_and_existing_destination_refused(self):
        path, pin = self._archive((("proof/native/a", b"actual"),))
        other = dict(pin, digest="sha256:" + "0" * 64)
        with self.assertRaisesRegex(ValueError, "archive bytes"):
            d.inspect_archive(path, other, self.root / "new")
        self.assertFalse((self.root / "new").exists())
        (self.root / "exists").mkdir()
        with self.assertRaisesRegex(ValueError, "Fresh"):
            d.inspect_archive(path, pin, self.root / "exists")

    def test_unsafe_duplicate_and_case_alias_paths_refused_before_extraction(self):
        cases = ((("../escape", b"x"),), (("/absolute", b"x"),), (("C:/drive", b"x"),),
                 (("proof\\native", b"x"),), (("proof/a", b"a"), ("PROOF/A", b"b")))
        for index, rows in enumerate(cases):
            path, pin = self._archive(rows, name=f"{index}.zip")
            self.assertEqual(raw_archive_names(path.read_bytes()),
                             [(name.encode(), name.encode()) for name, _ in rows])
            output = self.root / f"out{index}"
            with self.assertRaisesRegex(ValueError, "Unsafe|duplicate"):
                d.inspect_archive(path, pin, output)
            self.assertFalse(output.exists())

    def test_fixture_preserves_raw_backslash_names_under_both_host_flavours(self):
        name = "proof\\native"
        for index, separator in enumerate(("/", "\\")):
            with self.subTest(separator=separator), mock.patch.object(zipfile.os, "sep", separator):
                path, pin = self._archive(((name, b"actual"),), name=f"flavour{index}.zip")
                self.assertEqual(raw_archive_names(path.read_bytes()), [(name.encode(), name.encode())])
                with zipfile.ZipFile(path) as archive:
                    member, = archive.infolist()
                    self.assertEqual(member.orig_filename, name)
                    self.assertEqual(member.filename, name if separator == "/" else "proof/native")
                with self.assertRaisesRegex(ValueError, "Unsafe|duplicate"):
                    d.inspect_archive(path, pin, self.root / f"flavour-output{index}")

    def test_archive_symlink_and_excess_entries_refused(self):
        item = zipfile.ZipInfo("proof/link")
        item.create_system = 3; item.external_attr = (stat.S_IFLNK | 0o777) << 16
        path, pin = self._archive(((item, b"target"),), name="link.zip")
        with self.assertRaisesRegex(ValueError, "type bound"):
            d.inspect_archive(path, pin, self.root / "links")
        path, pin = self._archive(tuple((f"proof/{n}", b"") for n in range(513)), name="many.zip")
        with self.assertRaisesRegex(ValueError, "entry bound"):
            d.inspect_archive(path, pin, self.root / "many")

    def test_bounded_reads_reject_nonordinary_changed_and_empty_inputs(self):
        value = mock.Mock()
        value.lstat.return_value = types.SimpleNamespace(st_mode=stat.S_IFLNK, st_file_attributes=0, st_size=4)
        with self.assertRaisesRegex(ValueError, "Nonordinary"):
            d.read(value, 4)
        value.read_bytes.assert_not_called()
        value.lstat.return_value = types.SimpleNamespace(st_mode=stat.S_IFREG, st_file_attributes=0x400, st_size=4)
        with self.assertRaisesRegex(ValueError, "Nonordinary"):
            d.read(value, 4)
        value.lstat.return_value = types.SimpleNamespace(st_mode=stat.S_IFREG, st_file_attributes=0, st_size=4)
        value.read_bytes.return_value = b"short"
        with self.assertRaisesRegex(ValueError, "length changed"):
            d.read(value, 4)

    def test_saved_json_is_exclusive_and_lf_on_all_platforms(self):
        path = self.root / "record.json"
        d.save(path, {"native_repeated": False})
        self.assertNotIn(b"\r", path.read_bytes())
        with self.assertRaises(FileExistsError):
            d.save(path, {"native_repeated": True})

    def test_current_dirty_or_other_changed_source_refused_before_import(self):
        for reason in ("dirty", "untracked", "foreign-change"):
            def fake_git(root, *args):
                if args == ("rev-parse", "HEAD"):
                    return b"a" * 40 + b"\n"
                if args == ("diff", "HEAD", "--name-only"):
                    return b"changed\n" if reason == "dirty" else b""
                if args == ("ls-files", "--others", "--exclude-standard"):
                    return b"unexpected\n" if reason == "untracked" else b""
                if args[:2] == ("merge-base", "--is-ancestor"):
                    return b""
                if args[:2] == ("diff", "--name-only"):
                    return ("\n".join((*d.FILES, "rust/crates/foreign.rs")) + "\n").encode()
                raise AssertionError(args)
            with mock.patch.object(d, "git", side_effect=fake_git), mock.patch.object(d, "original_modules") as modules:
                with self.assertRaises(ValueError):
                    d.source(self.root, "a" * 40, self.root / "original")
                modules.assert_not_called()

    def test_wrong_original_provider_refused_before_source_binding(self):
        wrong = types.SimpleNamespace(__file__=str(self.root / "foreign.py"), source_binding=mock.Mock())
        with mock.patch.object(d, "git", side_effect=[(d.BASE + "\n").encode(), (d.TREE + "\n").encode()]), \
                mock.patch.object(d.importlib, "import_module", return_value=wrong):
            with self.assertRaisesRegex(ValueError, "provider"):
                d.original_modules(self.root)
        wrong.source_binding.assert_not_called()


class PayloadControls(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(); self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name); self.proof = self.root / "proof"; (self.proof / "native").mkdir(parents=True)
        self.native = b'{"unchanged":"native"}\n'
        (self.proof / "native/native.json").write_bytes(self.native)
        self.result = dict(proof_run=dict(schema="pianino.retained-return.invocation.v1", proof_commit=d.BASE,
                           product_commit=d.PRODUCT, run_id=d.RUN, run_attempt=1), native=dict(processes=1, full_acceptance=False))
        self.saved = (json.dumps(self.result) + "\n").encode()
        (self.proof / "result.json").write_bytes(self.saved); (self.root / "windows-readback.json").write_bytes(self.saved)
        self.pin = dict(native_json=dict(bytes=len(self.native), sha256=d.digest(self.native)),
            windows_result=dict(bytes=len(self.saved), sha256=d.digest(self.saved)), required_native=dict(processes=1, full_acceptance=False))
        self.closure = {"original": "source"}
        self.reader = types.SimpleNamespace(inventory=lambda *args, **kwargs: None)
        legacy = types.SimpleNamespace(PIN_FILE="pins.json", pins=lambda value: value)
        self.retained = types.SimpleNamespace(verify=mock.Mock(return_value=copy.deepcopy(self.result)), legacy=legacy,
            bounded_json=lambda _: {}, source_binding=mock.Mock(return_value=copy.deepcopy(self.closure)))
        self.original = self.root / "original"

    def run_payload(self):
        with mock.patch.object(d, "original_modules", return_value=(self.retained, self.reader, copy.deepcopy(self.closure))), \
                mock.patch("inventory_adapter.windows_inventory", return_value=contextlib.nullcontext()):
            return d.verify_payload(self.root, self.original, self.pin, {"original_source": self.closure})

    def test_original_source_run_and_all_result_fields_remain_checked(self):
        self.assertEqual(self.run_payload(), self.result)
        self.retained.verify.assert_called_once()
        self.retained.verify.return_value["proof_run"]["run_attempt"] = True
        with self.assertRaisesRegex(ValueError, "Full original native result"):
            self.run_payload()

    def test_changed_native_or_windows_report_refused_before_old_reader(self):
        (self.proof / "native/native.json").write_bytes(self.native.replace(b"native", b"forged"))
        with self.assertRaisesRegex(ValueError, "native JSON"):
            self.run_payload()
        self.retained.verify.assert_not_called()
        (self.proof / "native/native.json").write_bytes(self.native)
        (self.root / "windows-readback.json").write_bytes(self.saved + b" ")
        with self.assertRaisesRegex(ValueError, "result/readback bytes"):
            self.run_payload()
        self.retained.verify.assert_not_called()

    def test_old_reader_failure_and_post_read_source_drift_are_not_promoted(self):
        self.retained.verify.side_effect = ValueError("old native guard")
        with self.assertRaisesRegex(ValueError, "old native guard"):
            self.run_payload()
        self.retained.verify.side_effect = None
        self.retained.source_binding.return_value = {"original": "changed"}
        with self.assertRaisesRegex(ValueError, "Original source after"):
            self.run_payload()

    def test_adapter_must_restore_original_inventory_function(self):
        @contextlib.contextmanager
        def bad_context(module):
            module.inventory = lambda *args, **kwargs: []
            yield
        with mock.patch.object(d, "original_modules", return_value=(self.retained, self.reader, self.closure)), \
                mock.patch("inventory_adapter.windows_inventory", side_effect=bad_context):
            with self.assertRaisesRegex(ValueError, "not restored"):
                d.verify_payload(self.root, self.original, self.pin, {"original_source": self.closure})


if __name__ == "__main__":
    unittest.main()
