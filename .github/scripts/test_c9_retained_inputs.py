"""Mutation controls for retained-input binding; these are not native proof."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import c9_retained_inputs as inputs


class RetainedInputs(unittest.TestCase):
    commit = "a" * 40

    def portable(self):
        files = {"Pianino_Studio.exe": b"test-studio", "pianino-profile.exe": b"test-worker",
                 "bank.bin": b"test-bank", "WebView2Loader.dll": b"test-loader"}
        files.update({name: name.encode() for name in inputs.package.contract.FONT_ASSETS})
        binding = dict(source_commit=self.commit, portable_sha256=inputs.digest(b"test-package"))
        return SimpleNamespace(files=files, binding=lambda: deepcopy(binding))

    def test_every_retained_input_is_bound_to_the_same_checked_package(self):
        portable = self.portable()
        with tempfile.TemporaryDirectory() as directory, patch.object(inputs.package, "packaged", return_value=portable):
            root = Path(directory)
            output = root / "current"
            result = inputs.prepare(root / "portable", output, self.commit)
            self.assertTrue(result["passed"])
            record = json.loads((output / "proof/inputs.json").read_bytes())
            self.assertEqual(record["retained_portable"], portable.binding())
            self.assertEqual(record["source_asset_tree_kind"], "sha256-pinned-portable-assets-v1")
            self.assertFalse(record["portable_built"])
            for path in (output / "proof/bin").rglob("*"):
                if path.is_file():
                    raw = path.read_bytes()
                    path.write_bytes(raw + b"changed")
                    with self.subTest(path=path.name), self.assertRaises(ValueError):
                        inputs.verify(root / "portable", output, self.commit)
                    path.write_bytes(raw)
            extra = output / "proof/bin/unbound.exe"
            extra.write_bytes(b"unbound")
            with self.assertRaisesRegex(ValueError, "additional file"):
                inputs.verify(root / "portable", output, self.commit)
            extra.unlink()
            (output / "proof/bin/pianino-profile.exe").unlink()
            with self.assertRaisesRegex(ValueError, "incomplete"):
                inputs.verify(root / "portable", output, self.commit)

    def test_record_cannot_rebind_source_assets_or_promote_acceptance(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(inputs.package, "packaged", return_value=self.portable()):
            root = Path(directory)
            output = root / "current"
            inputs.prepare(root / "portable", output, self.commit)
            path = output / "proof/inputs.json"
            original = path.read_bytes()
            record = json.loads(original)
            for key, value in (("commit", "b" * 40), ("bank_sha256", "0" * 64),
                    ("source_asset_tree_kind", "historical-source"), ("portable_built", True),
                    ("production_acceptance", True), ("retained_portable", {})):
                changed = dict(record, **{key: value})
                path.write_text(json.dumps(changed))
                with self.subTest(key=key), self.assertRaisesRegex(ValueError, "record differs"):
                    inputs.verify(root / "portable", output, self.commit)
            path.write_bytes(original)
            self.assertTrue(inputs.verify(root / "portable", output, self.commit)["passed"])

    def test_prepare_refuses_existing_output_before_any_overwrite(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(inputs.package, "packaged", return_value=self.portable()):
            root = Path(directory)
            sentinel = root / "prior.txt"
            sentinel.write_bytes(b"preserve previous evidence")
            with self.assertRaisesRegex(ValueError, "must be new"):
                inputs.prepare(root / "portable", root, self.commit)
            self.assertEqual(sentinel.read_bytes(), b"preserve previous evidence")


if __name__ == "__main__":
    unittest.main()
