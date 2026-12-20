"""Synthetic packer tests; mocks replace only the Windows PE process call.

The separately retained native Full proof must run exact real executables.
No user music, private key, release authority or installation is used here.
"""
import io
import json
import os
from pathlib import Path
import unittest
from unittest.mock import patch
import zipfile

if __package__:
    from . import full_distribution as full
    from . import test_current_delivery as delivery_fixture
    from . import test_rust_candidate as fixture
else:
    import full_distribution as full
    import test_current_delivery as delivery_fixture
    import test_rust_candidate as fixture

contract = full.contract


class FullTests(unittest.TestCase):
    def setUp(self):
        self.delivery = delivery_fixture.DeliveryTests(methodName="runTest")
        self.addCleanup(self.delivery.doCleanups)
        self.delivery.setUp()
        self.root = self.delivery.root
        self.kit = self.root / "ordinary-kit"
        self.kit.mkdir()
        self.kit_files = {
            full.SETUP: fixture.pe(b"ordinary-native-setup"),
            "README_RU.md": "Обычный неподключённый мастер.\n".encode(),
            "build.json": full._canonical(dict(schema="pianino.rust-setup.kit.v1", setup_commit=fixture.B,
                channel_configured=False, publisher_signature_verified=False, public_release=False,
                payload_included=False, runtime_trust_override=False)),
        }
        self.refresh_kit()
        self.source, self.sha = self.delivery.software()

    def refresh_kit(self):
        self.kit_files["SHA256SUMS.txt"] = "".join(
            f"{contract.digest(self.kit_files[name])}  {name}\n"
            for name in (full.SETUP, "README_RU.md", "build.json")).encode()
        for name, raw in self.kit_files.items():
            (self.kit / name).write_bytes(raw)
        self.setup_sha = contract.digest(self.kit_files[full.SETUP])

    def create(self, name="Full.zip", **kwargs):
        output = self.root / name
        values = dict(software=self.source, software_sha=self.sha, app_commit=fixture.B,
            setup_kit=self.kit, setup_sha=self.setup_sha, setup_commit=fixture.B,
            resources=self.delivery.resources, output=output)
        values.update(kwargs)
        receipt = full.create(**values)
        return output, receipt

    def inspect(self, raw):
        return full.inspect(raw, contract.digest(raw), fixture.B, self.setup_sha, fixture.B)

    def test_full_is_deterministic_exact_closed_and_read_only_to_verify(self):
        originals = {"resources": fixture.tree_files(self.delivery.resources),
                     "kit": fixture.tree_files(self.kit), "source": self.source.read_bytes()}
        a, receipt = self.create("a.zip")
        b, _ = self.create("b.zip")
        self.assertEqual(a.read_bytes(), b.read_bytes())
        self.assertEqual(self.delivery.run.call_count, 2)
        result, files = self.inspect(a.read_bytes())
        self.assertEqual(result, receipt)
        self.assertEqual(set(files), set(full.LIMITS))
        self.assertEqual(len(files), 10)
        self.assertEqual(files[full.PORTABLE], self.delivery.portable_current.raw)
        self.assertEqual(files[full.SETUP], self.kit_files[full.SETUP])
        self.assertEqual(files["resources/current-bundle/current-bundle.json"], self.delivery.manifest)
        self.assertEqual(files["resources/current-bundle/current.pianino.zip"], self.delivery.archive)
        # Deliberately compute the selector independently of its producer.
        summary = receipt["initial_music"]
        expected = ("PNFULL1\n" + self.delivery.portable_current.sha256 + "\n"
            + str(len(self.delivery.manifest)) + "\n" + contract.digest(self.delivery.manifest) + "\n"
            + str(len(self.delivery.archive)) + "\n" + contract.digest(self.delivery.archive) + "\n"
            + "".join(f"{summary[key]}\n" for key in ("tracks", "originals", "covers", "bytes"))
            + "END PNFULL1\n").encode()
        self.assertEqual(files[full.SELECTOR], expected)
        self.assertEqual(self.delivery.run.call_count, 2, "reader must not execute a companion")
        self.assertEqual(fixture.tree_files(self.delivery.resources), originals["resources"])
        self.assertEqual(fixture.tree_files(self.kit), originals["kit"])
        self.assertEqual(self.source.read_bytes(), originals["source"])
        for name in ("channel_configured", "installed", "full_release_accepted"):
            self.assertIs(result[name], False)

    def test_each_input_pin_and_role_is_required_before_execution(self):
        update, update_sha = self.delivery.software("update")
        cases = [dict(software_sha="0" * 64), dict(app_commit=fixture.A),
                 dict(setup_sha="0" * 64), dict(setup_commit=fixture.A),
                 dict(software=update, software_sha=update_sha)]
        for index, change in enumerate(cases):
            with self.subTest(change=change), self.assertRaises(contract.CandidateError):
                self.create(str(index) + ".zip", **change)
            self.assertFalse((self.root / (str(index) + ".zip")).exists())
        self.assertEqual(self.delivery.run.call_count, 0)

    def test_full_rejects_configured_fake_or_incomplete_setup_kit(self):
        original = json.loads(self.kit_files["build.json"])
        for key in full.KIT_FIELDS - {"schema", "setup_commit"}:
            value = {**original, key: True}
            self.kit_files["build.json"] = full._canonical(value)
            self.refresh_kit()
            with self.subTest(key=key), self.assertRaises(contract.CandidateError):
                self.create()
        self.kit_files["build.json"] = full._canonical({**original, "test_key": "not allowed"})
        self.refresh_kit()
        with self.assertRaises(contract.CandidateError):
            self.create()
        self.kit_files["build.json"] = full._canonical(original)
        self.refresh_kit()
        (self.kit / "private.key").write_bytes(b"never accepted")
        with self.assertRaises(contract.CandidateError):
            self.create()
        (self.kit / "private.key").unlink()
        (self.kit / "SHA256SUMS.txt").write_bytes(b"changed")
        with self.assertRaises(contract.CandidateError):
            self.create()
        self.assertEqual(self.delivery.run.call_count, 0)

    def test_repacked_tamper_and_self_consistent_false_claims_are_rejected(self):
        path, _ = self.create()
        _, files = self.inspect(path.read_bytes())
        variants = []
        for name in (full.SETUP, full.SELECTOR, full.PORTABLE, "README_RU.txt", "SETUP_RU.md",
                     "resources/current-bundle/current.pianino.zip"):
            altered = dict(files)
            altered[name] += b"x"
            variants.append(altered)
        for key in ("public_release", "full_release_accepted", "publisher_signature_verified"):
            altered = dict(files)
            metadata = json.loads(altered["full.json"])
            metadata[key] = True
            altered["full.json"] = full._canonical(metadata)
            variants.append(altered)
        altered = dict(files)
        metadata = json.loads(altered["full.json"])
        metadata["initial_music"]["tracks"] += 1
        altered["full.json"] = full._canonical(metadata)
        variants.append(altered)
        for altered in variants:
            # Even fresh outer hashes and checksums cannot authorize a changed
            # pinned resource, portable, Setup or release/trust assertion.
            altered["SHA256SUMS.txt"] = full._sum_bytes({n: b for n, b in altered.items() if n != "SHA256SUMS.txt"})
            with self.assertRaises(contract.CandidateError):
                self.inspect(full.archive_bytes(altered))

    def test_zip_aliases_metadata_and_trailing_bytes_are_rejected(self):
        path, _ = self.create()
        raw = path.read_bytes()
        _, files = self.inspect(raw)
        for changed in [raw + b"trailer", b"prefix" + raw, raw[:-1],
                        full.archive_bytes({**files, "private.txt": b"private"}),
                        full.archive_bytes({k: v for k, v in files.items() if k != full.SELECTOR})]:
            with self.assertRaises(contract.CandidateError):
                self.inspect(changed)
        for attribute, value in (("date_time", (2001, 1, 1, 0, 0, 0)),
                                 ("external_attr", 0o120777 << 16), ("extra", b"\x01\x00\x00\x00")):
            stream = io.BytesIO()
            with zipfile.ZipFile(stream, "w") as archive:
                for name, data in sorted(files.items()):
                    info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                    info.create_system, info.external_attr = 0, 0x20
                    setattr(info, attribute, value)
                    archive.writestr(info, data)
            with self.subTest(attribute=attribute), self.assertRaises(contract.CandidateError):
                self.inspect(stream.getvalue())

    def test_bad_semantic_companion_report_never_publishes_full(self):
        def bad(command, **_options):
            import subprocess
            return subprocess.CompletedProcess(command, 0, b"PNCURRENT1\npublished=true\n", b"")
        self.delivery.run.side_effect = bad
        with self.assertRaises(contract.CandidateError):
            self.create()
        self.assertFalse((self.root / "Full.zip").exists())

    def test_existing_and_racing_output_are_preserved(self):
        output = self.root / "Full.zip"
        output.write_bytes(b"existing user file")
        with self.assertRaises(contract.CandidateError):
            self.create()
        self.assertEqual(output.read_bytes(), b"existing user file")
        output.unlink()
        actual_link = os.link
        def race(source, destination):
            Path(destination).write_bytes(b"foreign arrival")
            return actual_link(source, destination)
        with patch.object(full.os, "link", side_effect=race), self.assertRaises(FileExistsError):
            self.create()
        self.assertEqual(output.read_bytes(), b"foreign arrival")

    @unittest.skipIf(os.name == "nt", "junction variants are covered by native path guards")
    def test_redirected_kit_resources_and_output_parent_are_refused(self):
        before = fixture.tree_files(self.kit)
        alias = self.root / "alias"
        alias.symlink_to(self.kit, target_is_directory=True)
        with self.assertRaises(contract.CandidateError):
            self.create(setup_kit=alias)
        alias.unlink()
        alias.symlink_to(self.delivery.resources, target_is_directory=True)
        with self.assertRaises(contract.CandidateError):
            self.create(resources=alias)
        alias.unlink()
        alias.symlink_to(self.root, target_is_directory=True)
        with self.assertRaises(contract.CandidateError):
            self.create(output=alias / "Full.zip")
        self.assertEqual(fixture.tree_files(self.kit), before)


if __name__ == "__main__":
    unittest.main()
