"""Bounded synthetic delivery tests. PE execution is mocked in package tests.

Set PIANINO_CURRENT_BUNDLE_COMPANION to a built native companion to additionally
exercise the real semantic producer/verifier with one public fixture song.
This is not a Windows Portable startup or musical-acceptance claim.
"""
import copy
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import warnings
import zipfile

if __package__:
    from . import current_delivery as delivery
    from . import rust_candidate as candidate
    from . import rust_contract as contract
    from . import test_rust_candidate as fixture
else:
    import current_delivery as delivery
    import rust_candidate as candidate
    import rust_contract as contract
    import test_rust_candidate as fixture

ROOT = Path(__file__).resolve().parents[1]
ID = "00000000000000000000000000000001"


def resource_files():
    midi = (ROOT / "rust/fixtures/neon-etude.mid").read_bytes()
    sha = contract.digest(midi)
    entry = {"Id": ID, "FileName": ID + ".mid", "Title": "Синтетический пример",
             "ContentHash": sha, "Notes": 0, "DurationMs": 0.0, "IsFavourite": False,
             "CheckedInStudio": False, "VerifiedInGame": False, "TempoPercent": 100.0,
             "Tags": [], "HasMetadata": False, "MetadataVersion": 0,
             "TitleIsCustom": False, "HasCover": False}
    library = {"Version": 2, "Songs": [{"Entry": entry, "FileHash": sha, "OriginalIncluded": False,
                "UserTitle": False, "UserCover": False, "CoverHidden": False}], "Collections": []}
    return {"library.json": json.dumps(library, ensure_ascii=False, separators=(",", ":")).encode(),
            f"songs/{ID}.mid": midi}


def prepared_bytes(files=None, archive=None):
    files = resource_files() if files is None else files
    archive = fixture.zip_bytes(files) if archive is None else archive
    manifest = {"schema": delivery.SCHEMA, "archive": delivery.ARCHIVE, "archive_bytes": len(archive),
                "archive_sha256": contract.digest(archive), "tracks": 1,
                "files": [{"path": name, "bytes": len(raw), "sha256": contract.digest(raw)}
                          for name, raw in sorted(files.items())]}
    raw = delivery._json(manifest)
    pin = {"schema": delivery.SCHEMA, "manifest_bytes": len(raw), "manifest_sha256": contract.digest(raw)}
    return raw, archive, pin


def semantic_report(summary):
    return ("PNCURRENT1\n" + "".join(f"{key}={value}\n" for key, value in summary.items())
            + "published=false\nEND PNCURRENT1\n").encode("ascii")


class DeliveryTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.sequence = 0
        for name, value in (("BANK_SHA256", contract.digest(fixture.BANK)),
                            ("LOADER_SHA256", contract.digest(fixture.LOADER)),
                            ("FONT_ASSETS", {name: {"bytes": len(raw), "sha256": contract.digest(raw)}
                                             for name, raw in fixture.SMALL_FONTS.items()})):
            mock = patch.object(contract, name, value)
            mock.start()
            self.addCleanup(mock.stop)
        self.manifest, self.archive, self.pin = prepared_bytes()
        self.resources = self.root / "prepared"
        self.resources.mkdir()
        (self.resources / delivery.MANIFEST).write_bytes(self.manifest)
        (self.resources / delivery.ARCHIVE).write_bytes(self.archive)
        self.previous = self.portable(fixture.A, b"previous", pin=None)
        self.portable_current = self.portable(fixture.B, b"current", pin=self.pin)
        self.mock_run = patch.object(delivery.subprocess, "run", side_effect=self.run_verified_fixture)
        self.run = self.mock_run.start()
        self.addCleanup(self.mock_run.stop)

    def path(self, label):
        self.sequence += 1
        return self.root / f"{label}-{self.sequence}"

    def portable(self, commit, marker, pin):
        files = fixture.files_for(commit, marker)
        build = contract.read_json(files["build.json"])
        if pin is not None:
            build["current_bundle"] = pin
        files["build.json"] = delivery._json(build)
        fixture.refresh_sums(files)
        raw = fixture.zip_bytes(files)
        return contract.inspect_portable(raw, contract.digest(raw), commit)

    def software(self, kind="full", portable=None):
        portable = portable or self.portable_current
        raw = candidate.candidate_bytes(portable, kind, 2, self.previous if kind == "update" else None,
                                        1 if kind == "update" else None)
        path = self.path("software.zip")
        path.write_bytes(raw)
        return path, contract.digest(raw)

    def run_verified_fixture(self, command, **options):
        self.assertEqual(len(command), 5)
        self.assertEqual(command[1], "--verify-current-bundle")
        self.assertEqual(options["timeout"], 60)
        self.assertEqual(options["stdin"], subprocess.DEVNULL)
        build, manifest, archive = (Path(path).read_bytes() for path in command[2:])
        # No caller-provided executable or receipt can bypass the exact inner
        # worker binding. This stub only replaces Windows process execution.
        worker = Path(command[0]).read_bytes()
        self.assertEqual(contract.digest(worker), contract.read_json(build)["recognition_worker_sha256"])
        summary = delivery.inspect_resources(build, manifest, archive)
        return subprocess.CompletedProcess(command, 0, semantic_report(summary), b"")

    def create(self, kind="full", *, portable=None, output=None):
        path, sha = self.software(kind, portable)
        output = output or self.path("output")
        options = {"resources": self.resources} if kind == "full" else {"previous": self.previous, "previous_sequence": 1}
        receipt = delivery.create(kind, path, sha, fixture.B, output, **options)
        return output, path, sha, receipt

    def test_full_unchanged_software_and_independent_readback_keep_fifteen_and_three(self):
        source_before = fixture.tree_files(self.resources)
        output, source, sha, receipt = self.create()
        self.assertEqual((output / delivery.SOFTWARE).read_bytes(), source.read_bytes())
        self.assertEqual(set(fixture.tree_files(output)), {"delivery.json", delivery.SOFTWARE,
            f"{delivery.RESOURCE_DIRECTORY}/{delivery.MANIFEST}", f"{delivery.RESOURCE_DIRECTORY}/{delivery.ARCHIVE}"})
        checked = delivery.verify(output, sha, fixture.B, "full")
        self.assertEqual(checked["current_bundle"], self.pin)
        self.assertEqual(checked["semantic_summary"]["tracks"], 1)
        self.assertEqual(receipt["semantic_summary"], checked["semantic_summary"])
        self.assertEqual(fixture.tree_files(self.resources), source_before)
        self.assertEqual(len(contract.PAYLOAD_LIMITS), 15)
        self.assertEqual(len(contract.OUTER_LIMITS), 3)
        self.assertEqual(contract.inventory_header(self.portable_current.schema), "PNFILES3\n")
        self.assertEqual(self.run.call_count, 2)
        self.assertFalse(receipt["full_release_accepted"])

    def test_update_has_only_two_files_and_no_semantic_execution(self):
        output, source, sha, _ = self.create("update")
        self.assertEqual(set(fixture.tree_files(output)), {"delivery.json", delivery.SOFTWARE})
        self.assertEqual((output / delivery.SOFTWARE).read_bytes(), source.read_bytes())
        value = delivery.verify(output, sha, fixture.B, "update", previous=self.previous, previous_sequence=1)
        self.assertIsNone(value["current_bundle"])
        self.assertEqual(self.run.call_count, 0)
        # The same inner Portable may carry its Full resource pin. It never
        # authorizes adding resource members to the Update delivery.
        self.assertEqual(delivery.package_pin(self.portable_current.files["build.json"]), self.pin)
        with self.assertRaises(contract.CandidateError):
            delivery.verify(output, sha, fixture.B, "update", previous=self.previous, previous_sequence=2)

    def test_roles_previous_binding_and_resources_are_not_interchangeable(self):
        full, full_sha = self.software()
        update, update_sha = self.software("update")
        cases = [("full", full, full_sha, {}),
                 ("update", update, update_sha, {"resources": self.resources}),
                 ("update", full, full_sha, {"previous": self.previous, "previous_sequence": 1}),
                 ("full", update, update_sha, {"resources": self.resources}),
                 ("update", update, update_sha, {})]
        for kind, path, sha, options in cases:
            output = self.path("refused-role")
            with self.subTest(kind=kind, options=options.keys()), self.assertRaises(contract.CandidateError):
                delivery.create(kind, path, sha, fixture.B, output, **options)
            self.assertFalse(output.exists())
        self.assertEqual(self.run.call_count, 0)

    def test_missing_mismatched_and_invalid_inner_pins_are_refused(self):
        pins = [None, {**self.pin, "manifest_sha256": "0" * 64},
                {**self.pin, "manifest_bytes": True}, {**self.pin, "schema": "other"},
                {**self.pin, "manifest_bytes": 0}, {**self.pin, "manifest_bytes": delivery.MAX_MANIFEST + 1},
                {**self.pin, "manifest_sha256": "A" * 64}, {**self.pin, "approved": True}]
        for pin in pins:
            output = self.path("refused-pin")
            portable = self.portable(fixture.B, b"bad-pin", pin)
            with self.subTest(pin=pin), self.assertRaises(contract.CandidateError):
                self.create(portable=portable, output=output)
            self.assertFalse(output.exists())
        self.assertEqual(self.run.call_count, 0)

    def test_manifest_canonical_order_types_paths_and_bounds(self):
        original = json.loads(self.manifest)
        changes = [lambda v: v.update(extra=True), lambda v: v.update(tracks=True),
                   lambda v: v.update(tracks=0), lambda v: v.update(tracks=1025),
                   lambda v: v.update(archive_bytes=delivery.MAX_ARCHIVE + 1),
                   lambda v: v.update(archive="other.zip"), lambda v: v["files"].reverse(),
                   lambda v: v["files"][0].update(path="../library.json"),
                   lambda v: v["files"][1].update(path=f"songs/{'A' * 32}.mid"),
                   lambda v: v["files"][1].update(path=f"originals/{'0' * 64}.mid"),
                   lambda v: v["files"][1].update(bytes=True),
                   lambda v: v["files"][1].update(bytes=(32 << 20) + 1),
                   lambda v: v["files"][1].update(sha256="bad"),
                   lambda v: v["files"].append(copy.deepcopy(v["files"][1])),
                   lambda v: v.update(files=v["files"][1:])]
        for change in changes:
            value = copy.deepcopy(original)
            change(value)
            with self.subTest(change=change), self.assertRaises(contract.CandidateError):
                delivery.resource_manifest(delivery._json(value))
        for raw in [b" " + self.manifest, self.manifest[:-1],
                    self.manifest.replace(b'{', b'{"schema":"duplicate",', 1),
                    delivery._json(dict(reversed(list(original.items()))))]:
            with self.assertRaises(contract.CandidateError):
                delivery.resource_manifest(raw)

    def test_archive_contents_must_match_manifest_and_reject_zip_metadata(self):
        files = resource_files()
        corrupt = dict(files)
        corrupt[f"songs/{ID}.mid"] += b"x"
        streams = [fixture.zip_bytes(corrupt), fixture.zip_bytes({**files, "extra.txt": b"x"}),
                   fixture.zip_bytes({"library.json": files["library.json"]}), b"not a zip",
                   fixture.zip_bytes(files, alter=lambda item: setattr(item, "external_attr", 0o120777 << 16))]
        duplicate = io.BytesIO()
        with warnings.catch_warnings(), zipfile.ZipFile(duplicate, "w") as archive:
            warnings.simplefilter("ignore", UserWarning)
            for name, raw in list(files.items()) + [("library.json", files["library.json"])]:
                archive.writestr(name, raw)
        streams.append(duplicate.getvalue())
        for raw in streams:
            manifest, _, pin = prepared_bytes(files, raw)
            build = delivery._json({"current_bundle": pin})
            with self.subTest(size=len(raw)), self.assertRaises(contract.CandidateError):
                delivery.inspect_resources(build, manifest, raw)
        with self.assertRaisesRegex(contract.CandidateError, "archive pin"):
            delivery.inspect_resources(self.portable_current.files["build.json"], self.manifest, self.archive + b"x")

    def test_missing_partial_extra_and_redirected_prepared_resources(self):
        before = fixture.tree_files(self.resources)
        for name in (delivery.MANIFEST, delivery.ARCHIVE):
            path = self.resources / name
            saved = path.read_bytes()
            path.unlink()
            output = self.path("missing")
            with self.assertRaises(contract.CandidateError):
                self.create(output=output)
            self.assertFalse(output.exists())
            path.write_bytes(saved)
        extra = self.resources / ".partial"
        extra.write_bytes(b"pending")
        with self.assertRaises(contract.CandidateError):
            self.create()
        extra.unlink()
        if os.name != "nt":
            path = self.resources / delivery.MANIFEST
            path.unlink()
            outside = self.root / "manifest-source"
            outside.write_bytes(self.manifest)
            path.symlink_to(outside)
            with self.assertRaises(contract.CandidateError):
                self.create()
            path.unlink()
            path.write_bytes(self.manifest)
        self.assertEqual(fixture.tree_files(self.resources), before)
        self.assertEqual(self.run.call_count, 0)

    def test_output_inside_prepared_resources_is_refused_without_changing_source(self):
        before = fixture.tree_files(self.resources)
        with self.assertRaisesRegex(contract.CandidateError, "outside the prepared"):
            self.create(output=self.resources / "NestedFull")
        self.assertEqual(fixture.tree_files(self.resources), before)
        self.assertEqual(self.run.call_count, 0)

    def test_existing_outputs_and_racing_empty_directory_are_never_replaced(self):
        output = self.path("existing")
        output.mkdir()
        sentinel = output / "owned.txt"
        sentinel.write_bytes(b"existing user bytes")
        with self.assertRaises(contract.CandidateError):
            self.create(output=output)
        self.assertEqual(sentinel.read_bytes(), b"existing user bytes")
        output_file = self.path("existing-file")
        output_file.write_bytes(b"existing file")
        with self.assertRaises(contract.CandidateError):
            self.create(output=output_file)
        self.assertEqual(output_file.read_bytes(), b"existing file")
        self.assertEqual(self.run.call_count, 0)
        real_move = delivery._move_new
        def race(source, target):
            target.mkdir()
            real_move(source, target)
        raced = self.path("raced-empty")
        with patch.object(delivery, "_move_new", side_effect=race), self.assertRaises(FileExistsError):
            self.create(output=raced)
        self.assertEqual(list(raced.iterdir()), [])
        self.assertEqual(list(self.root.glob(".pianino-delivery-*")), [])

    def test_interrupted_write_exposes_no_partial_final_directory(self):
        real_write = delivery._write_new
        output = self.path("interrupted")
        calls = 0
        def fail_second(path, raw):
            nonlocal calls
            if path.parent.name.startswith(".pianino-delivery-"):
                calls += 1
                if calls == 2:
                    raise OSError("synthetic disk write failure")
            real_write(path, raw)
        with patch.object(delivery, "_write_new", side_effect=fail_second), self.assertRaises(OSError):
            self.create("update", output=output)
        self.assertFalse(output.exists())
        self.assertEqual(list(self.root.glob(".pianino-delivery-*")), [])

    def test_semantic_process_failure_wrong_receipt_or_mutation_cannot_publish(self):
        good = semantic_report(delivery.inspect_resources(self.portable_current.files["build.json"],
                                                         self.manifest, self.archive))
        cases = [subprocess.CompletedProcess([], 3, good, b""),
                 subprocess.CompletedProcess([], 0, good, b"warning"),
                 subprocess.CompletedProcess([], 0, good.replace(b"tracks=1", b"tracks=2"), b""),
                 subprocess.CompletedProcess([], 0, good.replace(b"published=false", b"published=true"), b""),
                 subprocess.CompletedProcess([], 0, good + b"extra", b""),
                 subprocess.CompletedProcess([], 0, b"x" * 4097, b""),
                 subprocess.TimeoutExpired([], 60), OSError("not executable")]
        for result in cases:
            self.run.side_effect = result if isinstance(result, BaseException) else None
            self.run.return_value = result
            output = self.path("semantic-refused")
            with self.subTest(result=type(result).__name__), self.assertRaises(contract.CandidateError):
                self.create(output=output)
            self.assertFalse(output.exists())
        def mutate(command, **options):
            result = self.run_verified_fixture(command, **options)
            Path(command[4]).write_bytes(b"changed input")
            return result
        self.run.side_effect = mutate
        with self.assertRaisesRegex(contract.CandidateError, "changed an input"):
            self.create()

    def test_readback_refuses_metadata_changes_and_nonclosed_delivery(self):
        output, _, sha, _ = self.create()
        path = output / "delivery.json"
        good = path.read_bytes()
        value = json.loads(good)
        changes = [lambda v: v.update(kind="update"), lambda v: v.update(software_bytes=True),
                   lambda v: v.update(software_sha256="0" * 64), lambda v: v.update(extra=True),
                   lambda v: v.update(current_bundle=None)]
        for change in changes:
            altered = copy.deepcopy(value)
            change(altered)
            path.write_bytes(delivery._json(altered))
            with self.assertRaises(contract.CandidateError):
                delivery.verify(output, sha, fixture.B, "full")
        path.write_bytes(good)
        for parent, name in [(output, "extra"), (output / "resources", "other"),
                             (output / delivery.RESOURCE_DIRECTORY, "partial")]:
            extra = parent / name
            extra.write_bytes(b"x")
            with self.assertRaises(contract.CandidateError):
                delivery.verify(output, sha, fixture.B, "full")
            extra.unlink()
        with self.assertRaises(contract.CandidateError):
            delivery.verify(output, "0" * 64, fixture.B, "full")
        with self.assertRaises(contract.CandidateError):
            delivery.verify(output, sha, fixture.A, "full")

    def test_portable_pin_is_derived_without_changing_existing_claims_or_worker(self):
        unpinned = self.portable(fixture.B, b"unpinned", None)
        before = contract.read_json(unpinned.files["build.json"])
        result = delivery.pin_prepared(unpinned.files["build.json"], self.resources,
                                       unpinned.files["pianino-profile.exe"])
        self.assertEqual(contract.read_json(result), {**before, "current_bundle": self.pin})
        self.assertFalse(contract.read_json(result)["release_accepted"])
        with self.assertRaisesRegex(contract.CandidateError, "differs from Portable companion"):
            delivery.pin_prepared(unpinned.files["build.json"], self.resources, fixture.pe(b"different worker"))
        changed = {**before, "current_bundle": {**self.pin, "manifest_sha256": "0" * 64}}
        with self.assertRaisesRegex(contract.CandidateError, "cannot replace"):
            delivery.pin_prepared(delivery._json(changed), self.resources, unpinned.files["pianino-profile.exe"])
        oversized = {**before, "padding": "x" * (64 << 10)}
        with self.assertRaises(contract.CandidateError):
            delivery.pin_prepared(delivery._json(oversized), self.resources, unpinned.files["pianino-profile.exe"])


@unittest.skipUnless(os.environ.get("PIANINO_CURRENT_BUNDLE_COMPANION"), "explicit native semantic companion not supplied")
class NativeSemanticTests(unittest.TestCase):
    @unittest.skipUnless(os.name == "nt", "exact packaged PE execution requires Windows")
    def test_actual_windows_companion_full_update_and_pin_glue(self):
        # Only the real companion executes. Other package members remain the
        # existing controlled fixtures and are never presented as a release.
        worker = Path(os.environ["PIANINO_CURRENT_BUNDLE_COMPANION"]).read_bytes()
        contract._pe(worker)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest, archive, pin = prepared_bytes()
            resources = root / "Prepared"
            resources.mkdir()
            (resources / delivery.MANIFEST).write_bytes(manifest)
            (resources / delivery.ARCHIVE).write_bytes(archive)
            with patch.object(contract, "BANK_SHA256", contract.digest(fixture.BANK)), \
                 patch.object(contract, "LOADER_SHA256", contract.digest(fixture.LOADER)), \
                 patch.object(contract, "FONT_ASSETS", {name: {"bytes": len(raw), "sha256": contract.digest(raw)}
                                                       for name, raw in fixture.SMALL_FONTS.items()}):
                previous_files = fixture.files_for(fixture.A, b"prior-native-wrapper")
                previous_raw = fixture.zip_bytes(previous_files)
                previous = contract.inspect_portable(previous_raw, contract.digest(previous_raw), fixture.A)
                files = fixture.files_for(fixture.B, b"native-wrapper")
                files["pianino-profile.exe"] = worker
                build = contract.read_json(files["build.json"])
                build["recognition_worker_sha256"] = contract.digest(worker)
                files["build.json"] = delivery.pin_prepared(delivery._json(build), resources, worker)
                self.assertEqual(delivery.package_pin(files["build.json"]), pin)
                fixture.refresh_sums(files)
                raw = fixture.zip_bytes(files)
                portable = contract.inspect_portable(raw, contract.digest(raw), fixture.B)
                source_before = fixture.tree_files(resources)
                for kind in ("full", "update"):
                    options = {"previous": previous, "previous_sequence": 1} if kind == "update" else {}
                    software = candidate.candidate_bytes(portable, kind, 2, **options)
                    source = root / f"{kind}.candidate.zip"
                    source.write_bytes(software)
                    output = root / kind
                    receipt = delivery.create(kind, source, contract.digest(software), fixture.B, output,
                                              resources=resources if kind == "full" else None, **options)
                    checked = delivery.verify(output, contract.digest(software), fixture.B, kind, **options)
                    self.assertEqual(checked["current_bundle"], pin if kind == "full" else None)
                    self.assertEqual((output / delivery.SOFTWARE).read_bytes(), software)
                    self.assertEqual(len(fixture.tree_files(output)), 4 if kind == "full" else 2)
                    self.assertFalse(receipt["full_release_accepted"])
                    before = fixture.tree_files(output)
                    with self.assertRaises(contract.CandidateError):
                        delivery.create(kind, source, contract.digest(software), fixture.B, output,
                                        resources=resources if kind == "full" else None, **options)
                    self.assertEqual(fixture.tree_files(output), before)
                self.assertEqual(fixture.tree_files(resources), source_before)

    def test_actual_producer_and_verifier_agree_with_python_codec_and_reject_bad_semantics(self):
        worker = Path(os.environ["PIANINO_CURRENT_BUNDLE_COMPANION"]).absolute()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "synthetic.pianino.zip"
            files = resource_files()
            source.write_bytes(fixture.zip_bytes(files))
            output = root / "Prepared"
            result = subprocess.run([str(worker), "--prepare-current-bundle", str(source), str(output)],
                                    capture_output=True, timeout=20, check=False)
            self.assertEqual((result.returncode, result.stderr), (0, b""), result.stderr)
            manifest, archive = delivery.prepared_resources(output)
            expected_manifest, expected_archive, pin = prepared_bytes(files)
            self.assertEqual((manifest, archive), (expected_manifest, expected_archive))
            build = delivery._json({"current_bundle": pin})
            build_path = root / "build.json"
            build_path.write_bytes(build)
            summary = delivery.inspect_resources(build, manifest, archive)
            result = subprocess.run([str(worker), "--verify-current-bundle", str(build_path),
                                     str(output / delivery.MANIFEST), str(output / delivery.ARCHIVE)],
                                    capture_output=True, timeout=20, check=False)
            self.assertEqual((result.returncode, result.stderr), (0, b""), result.stderr)
            delivery._semantic_report(result.stdout, summary)
            self.assertEqual(source.read_bytes(), archive)
            # The pinned .NET exporter copies Entry.HasCover from its display
            # cache independently of actual CoverBytes. Without a CoverHash or
            # manual UserCover claim, this scalar must not invent an asset.
            cached_library = json.loads(files["library.json"])
            cached_library["Songs"][0]["Entry"]["HasCover"] = True
            cached_files = {**files, "library.json": json.dumps(cached_library, ensure_ascii=False,
                                                               separators=(",", ":")).encode()}
            cached_raw = fixture.zip_bytes(cached_files)
            cached_source = root / "cached-cover.pianino.zip"
            cached_source.write_bytes(cached_raw)
            cached_output = root / "CachedCover"
            result = subprocess.run([str(worker), "--prepare-current-bundle", str(cached_source), str(cached_output)],
                                    capture_output=True, timeout=20, check=False)
            self.assertEqual((result.returncode, result.stderr), (0, b""), result.stderr)
            self.assertEqual((cached_output / delivery.ARCHIVE).read_bytes(), cached_raw)
            self.assertEqual(cached_source.read_bytes(), cached_raw)
            # These archives have self-consistent outer hashes and inventories;
            # only the real library/song semantic decoder can refuse them.
            bad_cases = []
            library = json.loads(files["library.json"])
            library["Songs"][0]["Entry"]["HasCover"] = True
            library["Songs"][0]["UserCover"] = True
            bad_cases.append(({**files, "library.json": json.dumps(library, ensure_ascii=False, separators=(",", ":")).encode()},
                              "обязательное вложение"))
            library = json.loads(files["library.json"])
            # Preserve the Rust portable encoder's field order, so rejection
            # proves the missing original/link and not merely noncanonical JSON.
            entry = {}
            for key, value in library["Songs"][0]["Entry"].items():
                entry[key] = value
                if key == "Tags":
                    entry["OriginalMidiSha256"] = "0" * 64
            library["Songs"][0]["Entry"] = entry
            bad_cases.append(({**files, "library.json": json.dumps(library, ensure_ascii=False, separators=(",", ":")).encode()},
                              "оригинал MIDI"))
            damaged_song = b"not a MIDI file"
            library = json.loads(files["library.json"])
            library["Songs"][0]["FileHash"] = contract.digest(damaged_song)
            library["Songs"][0]["Entry"]["ContentHash"] = contract.digest(damaged_song)
            bad_cases.append(({"library.json": json.dumps(library, ensure_ascii=False, separators=(",", ":")).encode(),
                               f"songs/{ID}.mid": damaged_song}, None))
            for index, (altered, reason) in enumerate(bad_cases):
                source.write_bytes(fixture.zip_bytes(altered))
                refused = root / f"Refused-{index}"
                result = subprocess.run([str(worker), "--prepare-current-bundle", str(source), str(refused)],
                                        capture_output=True, timeout=20, check=False)
                self.assertNotEqual(result.returncode, 0)
                if reason is not None:
                    self.assertIn(reason, result.stderr.decode("utf-8"))
                self.assertFalse(refused.exists())
            self.assertEqual(delivery.prepared_resources(output), (manifest, archive))


if __name__ == "__main__":
    unittest.main()
