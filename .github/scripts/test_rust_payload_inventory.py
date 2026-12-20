"""Small offline release-inventory controls; never execute a native program."""
import copy
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import rust_candidate_receipt as receipt
import rust_setup_receipt as setup


def files_for(schema):
    return {name: ("fixture/" + name + "\n").encode("ascii")
            for name in receipt.PAYLOAD_ORDERS[schema]}


def stage_proof(files, schema):
    mutations = []
    for name in receipt.PAYLOAD_ORDERS[schema]:
        raw = files[name]
        mutations.append(dict(label="stage-mutated-" + name.replace("/", "-").replace(".", "-"),
                              file=name, operation="flip-first-byte", before_sha256=receipt.digest(raw),
                              after_sha256=receipt.digest(bytes([raw[0] ^ 1]) + raw[1:])))
    for name in ("WebView2Loader.dll", "THIRD_PARTY_NOTICES.txt"):
        mutations.append(dict(label="stage-missing-" + name.replace(".", "-"), file=name,
                              operation="remove", before_sha256=receipt.digest(files[name]), after_sha256=None))
    document = dict(mutations=mutations, lease_denials=[
        dict(file=name, proof_api="CreateFileW", desired_access=0xC0000000,
             share_mode=7, creation_disposition=3, winerror=32)
        for name in ("portable-B.zip", *receipt.PAYLOAD_ORDERS[schema])])
    if schema == receipt.CURRENT_SCHEMA:
        document["directory_lease_denials"] = [
            dict(file=name, proof_api="CreateFileW", desired_access=0x10000, share_mode=7,
                 creation_disposition=3, flags_and_attributes=0x02000000, winerror=32)
            for name in ("Studio-B", "Studio-B/fonts")]
    return document


class PayloadInventoryTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name).resolve()

    def stage(self, label, files):
        folder = self.root / label
        folder.mkdir()
        for name, raw in files.items():
            path = folder / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
        return folder

    def test_independent_versioned_digests_and_order_match_package_contract(self):
        known = {
            receipt.LEGACY_SCHEMA: "5c02238e3494ac3b245364254d770b55345c7cb1884506dd89f0edf4fe32a3ba",
            receipt.CURRENT_SCHEMA: "7a1c0fd436e78dfad10ca83c3c16b22808c9accbadc9a46a474470f24013bba0",
        }
        for schema, expected in known.items():
            with self.subTest(schema=schema):
                files = files_for(schema)
                reversed_files = dict(reversed(list(files.items())))
                self.assertEqual(receipt.inventory(files, schema), expected)
                self.assertEqual(receipt.inventory(reversed_files), expected)
                self.assertEqual(receipt.payload_order(files, schema), tuple(setup.contract.payload_limits(schema)))
                self.assertEqual({name: receipt.PAYLOAD_LIMITS[name] for name in files},
                                 setup.contract.payload_limits(schema))

    def test_partial_fonts_schema_confusion_and_unknown_paths_are_refused(self):
        files = files_for(receipt.CURRENT_SCHEMA)
        for missing in receipt.FONT_PAYLOAD_ORDER:
            with self.subTest(missing=missing), self.assertRaises(ValueError):
                receipt.inventory({name: raw for name, raw in files.items() if name != missing})
        for schema, other in ((receipt.LEGACY_SCHEMA, receipt.CURRENT_SCHEMA),
                              (receipt.CURRENT_SCHEMA, receipt.LEGACY_SCHEMA)):
            with self.assertRaises(ValueError):
                receipt.inventory(files_for(schema), other)
        for name in ("fonts/../Manrope-Bold.ttf", "fonts\\Manrope-Bold.ttf", "fonts/extra.txt", "Fonts/Manrope-Bold.ttf"):
            changed = dict(files)
            changed[name] = changed.pop("fonts/Manrope-Bold.ttf")
            with self.subTest(name=name), self.assertRaises(ValueError):
                receipt.inventory(changed)
        six = {name: raw for name, raw in files_for(receipt.LEGACY_SCHEMA).items()
               if name not in ("WebView2Loader.dll", "THIRD_PARTY_NOTICES.txt")}
        for schema in (None, "pianino-rust-portable-6-v1"):
            with self.assertRaises(ValueError):
                receipt.inventory(six, schema)

    def test_retained_old_new_old_are_distinct_exact_trees(self):
        for label, schema in (("A", receipt.LEGACY_SCHEMA), ("B", receipt.CURRENT_SCHEMA),
                               ("A-again", receipt.LEGACY_SCHEMA)):
            files = files_for(schema)
            folder = self.stage(label, files)
            self.assertEqual(receipt.retained_files(folder, files, schema), files)
            self.assertEqual((folder / "fonts").exists(), schema == receipt.CURRENT_SCHEMA)
        old = files_for(receipt.LEGACY_SCHEMA)
        self.assertEqual(receipt.retained_files(self.root / "A", old, receipt.LEGACY_SCHEMA), old)

    def test_retained_unknown_missing_nested_and_changed_bytes_are_refused(self):
        files = files_for(receipt.CURRENT_SCHEMA)
        for number, relative in enumerate(("extra.txt", "fonts/extra.ttf", "fonts/nested/extra.txt")):
            folder = self.stage("extra-" + str(number), files)
            extra = folder / relative
            extra.parent.mkdir(parents=True, exist_ok=True)
            extra.write_bytes(b"small unexpected file")
            with self.subTest(extra=relative), self.assertRaises(ValueError):
                receipt.retained_files(folder, files, receipt.CURRENT_SCHEMA)
        for number, name in enumerate(receipt.FONT_PAYLOAD_ORDER):
            folder = self.stage("missing-" + str(number), files)
            (folder / name).unlink()
            with self.subTest(missing=name), self.assertRaises(ValueError):
                receipt.retained_files(folder, files, receipt.CURRENT_SCHEMA)
        for number, data in enumerate((b"short", b"x" * len(files["fonts/Manrope-Bold.ttf"]))):
            folder = self.stage("bytes-" + str(number), files)
            (folder / "fonts/Manrope-Bold.ttf").write_bytes(data)
            with self.assertRaises(ValueError):
                receipt.retained_files(folder, files, receipt.CURRENT_SCHEMA)
        empty_fonts = self.stage("legacy-with-empty-fonts", files_for(receipt.LEGACY_SCHEMA))
        (empty_fonts / "fonts").mkdir()
        with self.assertRaises(ValueError):
            receipt.retained_files(empty_fonts, files_for(receipt.LEGACY_SCHEMA), receipt.LEGACY_SCHEMA)

    def test_retained_directory_and_member_links_never_become_valid_payload(self):
        files = files_for(receipt.CURRENT_SCHEMA)
        outside = self.stage("outside", files)
        member = self.stage("member-link", files)
        target = member / "fonts/Manrope-Bold.ttf"
        target.unlink()
        try:
            target.symlink_to(outside / "fonts/Manrope-Bold.ttf")
        except OSError as error:
            self.skipTest("host does not permit a synthetic symlink: " + str(error))
        with self.assertRaises(ValueError):
            receipt.retained_files(member, files, receipt.CURRENT_SCHEMA)
        directory = self.stage("directory-link", files_for(receipt.LEGACY_SCHEMA))
        (directory / "fonts").symlink_to(outside / "fonts", target_is_directory=True)
        with self.assertRaises(ValueError):
            receipt.retained_files(directory, files, receipt.CURRENT_SCHEMA)
        alias = self.root / "ancestor-link"
        alias.symlink_to(self.root, target_is_directory=True)
        with self.assertRaises(ValueError):
            receipt.retained_files(alias / "outside", files, receipt.CURRENT_SCHEMA)
        self.assertEqual((outside / "fonts/Manrope-Bold.ttf").read_bytes(), files["fonts/Manrope-Bold.ttf"])

    def test_windows_reparse_flag_and_small_bound_are_refused_before_open(self):
        files = files_for(receipt.CURRENT_SCHEMA)
        folder = self.stage("reparse", files)
        real_lstat = Path.lstat
        for blocked in (folder, folder / "fonts", folder / "fonts/Manrope-Bold.ttf"):
            def reparse(path, *args, **kwargs):
                value = real_lstat(path, *args, **kwargs)
                if path == blocked:
                    return SimpleNamespace(st_mode=value.st_mode, st_size=value.st_size,
                                           st_dev=value.st_dev, st_ino=value.st_ino, st_file_attributes=0x400)
                return value
            with self.subTest(path=blocked), patch.object(Path, "lstat", reparse), \
                    patch.object(Path, "open", side_effect=AssertionError("unsafe tree reached byte reader")), \
                    self.assertRaises(ValueError):
                receipt.retained_files(folder, files, receipt.CURRENT_SCHEMA)
        with patch.dict(receipt.PAYLOAD_LIMITS, {"fonts/Manrope-Bold.ttf": 8}), \
                patch.object(Path, "open", side_effect=AssertionError("oversized input reached byte reader")), \
                self.assertRaises(ValueError):
            receipt.retained_files(folder, files, receipt.CURRENT_SCHEMA)

    def test_command_coverage_keeps_legacy_and_requires_all_new_members(self):
        old = receipt.command_labels(receipt.LEGACY_SCHEMA)
        new = receipt.command_labels(receipt.CURRENT_SCHEMA)
        self.assertEqual(len(old), 75)
        self.assertEqual(len(new), 82)
        font_labels = {"stage-mutated-" + name.replace("/", "-").replace(".", "-")
                       for name in receipt.FONT_PAYLOAD_ORDER}
        self.assertEqual([name for name in new if name not in font_labels], old)
        self.assertTrue(font_labels.issubset(set(new)))
        self.assertTrue(all("/" not in name and "\\" not in name for name in new))
        for schema, counts in ((receipt.LEGACY_SCHEMA, (10, 9, 0)), (receipt.CURRENT_SCHEMA, (17, 16, 2))):
            files = files_for(schema)
            parsed = {"full": SimpleNamespace(portable=SimpleNamespace(files=files, schema=schema))}
            document = stage_proof(files, schema)
            receipt._verify_stage_controls(document, parsed)
            self.assertEqual(tuple(len(document.get(name, [])) for name in
                                   ("mutations", "lease_denials", "directory_lease_denials")), counts)
            if schema == receipt.LEGACY_SCHEMA:
                self.assertNotIn("directory_lease_denials", document)

    def test_new_receipt_requires_each_font_and_both_real_directory_denials(self):
        schema = receipt.CURRENT_SCHEMA
        files = files_for(schema)
        parsed = {"full": SimpleNamespace(portable=SimpleNamespace(files=files, schema=schema))}
        original = stage_proof(files, schema)
        for field in ("mutations", "lease_denials"):
            for missing in receipt.FONT_PAYLOAD_ORDER:
                document = copy.deepcopy(original)
                document[field] = [row for row in document[field] if row["file"] != missing]
                with self.subTest(field=field, missing=missing), self.assertRaises(ValueError):
                    receipt._verify_stage_controls(document, parsed)
        for index in (0, 1):
            document = copy.deepcopy(original)
            document["directory_lease_denials"].pop(index)
            with self.assertRaises(ValueError):
                receipt._verify_stage_controls(document, parsed)
        for key, value in (("desired_access", 0xC0000000), ("winerror", 5),
                           ("flags_and_attributes", 0x80), ("file", "fonts")):
            document = copy.deepcopy(original)
            document["directory_lease_denials"][1][key] = value
            with self.subTest(field=key), self.assertRaises(ValueError):
                receipt._verify_stage_controls(document, parsed)
        document = copy.deepcopy(original)
        document.pop("directory_lease_denials")
        with self.assertRaises(ValueError):
            receipt._verify_stage_controls(document, parsed)

    def test_setup_signing_inputs_bind_each_own_inventory_schema(self):
        pins = dict(schema="pianino.rust-setup.inputs.v1", slots={
            slot: dict(commit=char * 40, portable_sha256=char * 64, run_id=number,
                       run_attempt=1, sequence=number)
            for slot, char, number in (("A", "a", 1), ("B", "b", 2))})
        packages = {}
        for slot, schema in (("A", receipt.LEGACY_SCHEMA), ("B", receipt.CURRENT_SCHEMA)):
            files = files_for(schema)
            packages[slot] = SimpleNamespace(files=files, schema=schema, source_commit=pins["slots"][slot]["commit"],
                raw=b"tiny transport fixture", sha256=pins["slots"][slot]["portable_sha256"],
                inventory_sha256=receipt.inventory(files, schema))
        value = setup.signature_inputs(pins, packages, "c" * 40)
        self.assertEqual([row["fields"][12] for row in value["packets"]],
                         [packages[slot].inventory_sha256 for slot in "AB"])
        packages["B"].inventory_sha256 = packages["A"].inventory_sha256
        with self.assertRaises(ValueError):
            setup.signature_inputs(pins, packages, "c" * 40)


if __name__ == "__main__":
    unittest.main()
