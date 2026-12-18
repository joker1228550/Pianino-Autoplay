"""Small synthetic package contracts; never start a PE or import user data."""
import contextlib
import io
import json
from pathlib import Path
import stat
import struct
import tempfile
import unittest
from unittest.mock import patch
import warnings
import zipfile

if __package__:
    from . import rust_candidate as candidate
    from . import rust_contract as contract
else:
    import rust_candidate as candidate
    import rust_contract as contract

A = "a" * 40
B = "b" * 40


def pe(marker):
    data = bytearray(128)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 64)
    data[64:68] = b"PE\0\0"
    struct.pack_into("<H", data, 68, 0x8664)
    struct.pack_into("<H", data, 88, 0x20B)
    return bytes(data) + marker


BANK = b"PNPIANO1synthetic-small-bank"
LOADER = pe(b"bounded-loader")


def zip_bytes(files, *, mode=zipfile.ZIP_STORED, alter=None):
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, "w") as archive:
        for name, data in files.items():
            entry = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            entry.compress_type = mode
            if alter:
                alter(entry)
            archive.writestr(entry, data)
    return stream.getvalue()


def files_for(commit, marker, *, historical=False, padding=0):
    main, worker = pe(b"main-" + marker), pe(b"worker-" + marker)
    build = {"commit": commit, "version": "3.18.7", "unsigned": True,
             "ordinary_start_without_external_midi": True, "dettato_real_model_accepted": False,
             "exe_sha256": contract.digest(main), "recognition_worker_sha256": contract.digest(worker),
             "bank_sha256": contract.digest(BANK), "release_accepted": False}
    if padding:
        build["bounded_additional_receipt"] = "x" * padding
    files = {"Pianino_Studio.exe": main, "bank.bin": BANK}
    if not historical:
        files["WebView2Loader.dll"] = LOADER
        build["webview2_loader_sha256"] = contract.digest(LOADER)
    files["README_RU.txt"] = "Небольшая синтетическая проверка.\n".encode()
    files["build.json"] = json.dumps(build).encode()
    files["pianino-profile.exe"] = worker
    if not historical:
        files["THIRD_PARTY_NOTICES.txt"] = b"Synthetic notices, no external runtime.\n"
    refresh_sums(files)
    return files


def refresh_sums(files):
    files["SHA256SUMS.txt"] = "".join(
        f"{contract.digest(raw)}  {name}\n" for name, raw in files.items()
        if name != "SHA256SUMS.txt").encode()


class PackageTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        bank = patch.object(contract, "BANK_SHA256", contract.digest(BANK))
        loader = patch.object(contract, "LOADER_SHA256", contract.digest(LOADER))
        bank.start()
        loader.start()
        self.addCleanup(bank.stop)
        self.addCleanup(loader.stop)
        self.a = self.portable(A, b"a")
        self.b = self.portable(B, b"b", padding=9000)

    def portable(self, commit, marker, **kwargs):
        raw = zip_bytes(files_for(commit, marker, **kwargs))
        schema = contract.HISTORICAL_SCHEMA if kwargs.get("historical") else contract.CURRENT_SCHEMA
        return contract.inspect_portable(raw, contract.digest(raw), commit, schema)

    def envelope(self, kind="full", previous=None, previous_sequence=None, raw=None):
        if raw is None:
            raw = candidate.candidate_bytes(self.b, kind, 2, previous, previous_sequence)
        path = self.root / f"candidate-{len(list(self.root.iterdir()))}.zip"
        path.write_bytes(raw)
        return path, contract.digest(raw)

    def checked(self, kind="full"):
        update = kind == "update"
        path, sha = self.envelope(kind, self.a if update else None, 1 if update else None)
        return contract.read_candidate(path, sha, expected_commit=B,
                                       previous=self.a if update else None,
                                       previous_sequence=1 if update else None)

    def mutate_manifest(self, operation):
        raw = candidate.candidate_bytes(self.b, "full", 2)
        files = contract.archive_files(raw, contract.OUTER_LIMITS)
        manifest = json.loads(files["manifest.json"])
        operation(manifest)
        files["manifest.json"] = contract.json_bytes(manifest)
        return self.envelope(raw=zip_bytes(files))

    def test_current_inventory_is_fixed_eight_independent_of_zip_order(self):
        self.assertGreater(len(self.b.files["build.json"]), 8192)
        reversed_zip = zip_bytes(dict(reversed(list(self.b.files.items()))))
        other = contract.inspect_portable(reversed_zip, contract.digest(reversed_zip), B)
        names = ["Pianino_Studio.exe", "pianino-profile.exe", "bank.bin", "WebView2Loader.dll",
                 "README_RU.txt", "build.json", "THIRD_PARTY_NOTICES.txt", "SHA256SUMS.txt"]
        text = "PNFILES2\n" + "".join(contract.digest(self.b.files[n]) + "  " + n + "\n" for n in names)
        self.assertEqual(other.inventory_sha256, contract.digest(text.encode()))
        self.assertEqual(other.inventory_sha256, self.b.inventory_sha256)
        self.assertNotEqual(other.sha256, self.b.sha256)

    def test_historical_six_requires_explicit_schema_and_cannot_be_a_target(self):
        old = self.portable(A, b"old", historical=True)
        self.assertEqual(len(old.files), 6)
        with self.assertRaises(contract.CandidateError):
            contract.inspect_portable(old.raw, old.sha256, A)
        with self.assertRaises(contract.CandidateError):
            contract.inspect_portable(self.a.raw, self.a.sha256, A, contract.HISTORICAL_SCHEMA)
        with self.assertRaises(contract.CandidateError):
            candidate.candidate_bytes(old, "full", 1)

    def test_full_update_are_distinct_and_keep_exact_inner_portable(self):
        full, update = self.checked(), self.checked("update")
        self.assertNotEqual(full.raw, update.raw)
        self.assertEqual(full.portable.raw, self.b.raw)
        self.assertEqual(update.portable.raw, self.b.raw)
        self.assertEqual(full.manifest["target"], update.manifest["target"])
        self.assertIsNone(full.manifest["previous"])
        self.assertEqual(update.manifest["previous"], {**self.a.binding(), "release_sequence": 1})
        self.assertFalse(full.manifest["acceptance"]["full_release_accepted"])
        self.assertFalse(full.manifest["execution"]["install"])
        self.assertFalse(full.manifest["execution"]["launcher_updater_helper_included"])
        self.assertEqual(candidate.candidate_bytes(self.b, "full", 2), full.raw)

    def test_update_previous_identity_and_release_floor_are_mandatory(self):
        path, sha = self.envelope("update", self.a, 1)
        invalid = [{}, {"previous": self.b, "previous_sequence": 1},
                   {"previous": self.a, "previous_sequence": 2},
                   {"previous": self.a, "previous_sequence": 1, "minimum_sequence": 2}]
        for kwargs in invalid:
            with self.subTest(kwargs=kwargs.keys()), self.assertRaises(contract.CandidateError):
                contract.read_candidate(path, sha, **kwargs)
        changed = self.portable(A, b"changed-at-same-commit")
        with self.assertRaises(contract.CandidateError):
            contract.read_candidate(path, sha, previous=changed, previous_sequence=1)
        full_path, full_sha = self.envelope()
        with self.assertRaises(contract.CandidateError):
            contract.read_candidate(full_path, full_sha, previous=self.a, previous_sequence=1)

    def test_sequence_types_order_and_noop_update_are_rejected(self):
        for value in (True, False, 0, -1, 1 << 64, "2"):
            with self.subTest(value=value), self.assertRaises(contract.CandidateError):
                candidate.candidate_bytes(self.b, "full", value)
        for target, seq, prior in ((self.b, 1, 1), (self.b, 1, 2), (self.a, 2, 1)):
            with self.assertRaises(contract.CandidateError):
                candidate.candidate_bytes(target, "update", seq, self.a, prior)

    def test_bool_number_substitution_unknown_metadata_and_schema_fail(self):
        changes = [lambda m, key=key: m.__setitem__(key, True)
                   for key in ("schema", "minimum_reader", "data_schema")]
        changes += [lambda m: m["acceptance"].__setitem__("signed", 0),
                    lambda m: m["execution"].__setitem__("install", 0),
                    lambda m: m.__setitem__("minimum_reader", 2),
                    lambda m: m.__setitem__("official_channel", "injected"),
                    lambda m: m["target"]["files"][0].__setitem__("length", True)]
        for change in changes:
            path, sha = self.mutate_manifest(change)
            with self.subTest(change=change), self.assertRaises(contract.CandidateError):
                contract.read_candidate(path, sha)

    def test_duplicate_json_and_noncanonical_metadata_are_refused(self):
        raw = candidate.candidate_bytes(self.b, "full", 2)
        original = contract.archive_files(raw, contract.OUTER_LIMITS)
        for replacement in (original["manifest.json"].replace(b'{', b'{"schema":1,', 1),
                            b" " + original["manifest.json"]):
            files = dict(original)
            files["manifest.json"] = replacement
            path, sha = self.envelope(raw=zip_bytes(files))
            with self.assertRaises(contract.CandidateError):
                contract.read_candidate(path, sha)

    def test_outer_tamper_and_wrong_expected_source_fail(self):
        path, sha = self.envelope()
        with self.assertRaises(contract.CandidateError):
            contract.read_candidate(path, sha, expected_commit=A)
        path.write_bytes(path.read_bytes()[:-1])
        with self.assertRaises(contract.CandidateError):
            contract.read_candidate(path, sha)

    def test_private_runtime_model_and_key_members_are_never_accepted(self):
        for name in ("UserData/library.json", "Runtime/WebView2.exe", "model.onnx", "test-key.pem"):
            files = dict(self.b.files)
            files[name] = b"not payload"
            raw = zip_bytes(files)
            with self.subTest(name=name), self.assertRaises(contract.CandidateError):
                contract.inspect_portable(raw, contract.digest(raw), B)
        files = contract.archive_files(candidate.candidate_bytes(self.b, "full", 2), contract.OUTER_LIMITS)
        files["helper.exe"] = pe(b"helper")
        path, sha = self.envelope(raw=zip_bytes(files))
        with self.assertRaises(contract.CandidateError):
            contract.read_candidate(path, sha)

    def test_member_type_size_compression_and_duplicate_guards(self):
        files = dict(self.b.files)
        raws = [zip_bytes(files, alter=lambda i: setattr(i, "external_attr", (stat.S_IFLNK | 0o777) << 16)),
                zip_bytes(files, mode=zipfile.ZIP_BZIP2)]
        encrypted = bytearray(zip_bytes(files))
        struct.pack_into("<H", encrypted, 6, 1)
        at = encrypted.index(b"PK\x01\x02")
        struct.pack_into("<H", encrypted, at + 8, 1)
        raws.append(bytes(encrypted))
        too_big = bytearray(zip_bytes(files))
        at = too_big.index(b"PK\x01\x02")
        struct.pack_into("<I", too_big, at + 24, 0x7fffffff)
        raws.append(bytes(too_big))
        duplicate = io.BytesIO(zip_bytes(files))
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            with zipfile.ZipFile(duplicate, "a") as archive:
                archive.writestr("README_RU.txt", b"duplicate")
        raws.append(duplicate.getvalue())
        for raw in raws:
            with self.subTest(length=len(raw)), self.assertRaises(contract.CandidateError):
                contract.inspect_portable(raw, contract.digest(raw), B)

    def test_recomputed_checksums_cannot_replace_pinned_bank_or_loader(self):
        for name, field in (("bank.bin", "bank_sha256"),
                            ("WebView2Loader.dll", "webview2_loader_sha256")):
            files = dict(self.b.files)
            files[name] += b"changed"
            build = json.loads(files["build.json"])
            build[field] = contract.digest(files[name])
            files["build.json"] = json.dumps(build).encode()
            refresh_sums(files)
            raw = zip_bytes(files)
            with self.subTest(name=name), self.assertRaises(contract.CandidateError):
                contract.inspect_portable(raw, contract.digest(raw), B)

    def test_bad_deflate_and_deep_json_are_clean_bounded_refusals(self):
        raw = bytearray(zip_bytes(self.b.files, mode=zipfile.ZIP_DEFLATED))
        name_length, extra_length = struct.unpack_from("<HH", raw, 26)
        offset = 30 + name_length + extra_length
        raw[offset] = 0xff
        malformed = bytes(raw)
        with self.assertRaises(contract.CandidateError):
            contract.inspect_portable(malformed, contract.digest(malformed), B)
        with self.assertRaises(contract.CandidateError):
            contract.read_json(b'{"deep":' + b'[' * 1500 + b'0' + b']' * 1500 + b'}')

    def test_stage_uses_captured_bytes_and_refuses_every_existing_destination(self):
        checked = self.checked("update")
        output = self.root / "Новая студия"
        report = candidate.stage(checked, output)
        self.assertFalse(report["execution_started"])
        self.assertEqual({p.name: p.read_bytes() for p in output.iterdir()}, self.b.files)
        before = {p.name: p.read_bytes() for p in output.iterdir()}
        with self.assertRaises(FileExistsError):
            candidate.stage(checked, output)
        self.assertEqual({p.name: p.read_bytes() for p in output.iterdir()}, before)
        empty = self.root / "Existing empty"
        empty.mkdir()
        with self.assertRaises(FileExistsError):
            candidate.stage(checked, empty)
        self.assertEqual(list(empty.iterdir()), [])

    def test_interrupted_stage_stays_ineligible_and_does_not_adopt_or_clean_it(self):
        checked = self.checked()
        output = self.root / "Interrupted"
        original = candidate._publish_new
        calls = 0
        def failing(path, raw):
            nonlocal calls
            calls += 1
            if calls == 3:
                raise OSError("bounded interrupted write")
            original(path, raw)
        with patch.object(candidate, "_publish_new", side_effect=failing), self.assertRaises(OSError):
            candidate.stage(checked, output)
        self.assertTrue((output / ".staging").is_file())
        before = {p.name: p.read_bytes() for p in output.iterdir()}
        with self.assertRaises(FileExistsError):
            candidate.stage(checked, output)
        self.assertEqual({p.name: p.read_bytes() for p in output.iterdir()}, before)

    def test_build_preflight_and_deterministic_output_have_no_install_side_effects(self):
        a, b = self.root / "A.zip", self.root / "B.zip"
        a.write_bytes(self.a.raw)
        b.write_bytes(self.b.raw)
        bad = self.root / "Refused"
        with self.assertRaises(contract.CandidateError):
            candidate.build(a, self.a.sha256, A, b, "0" * 64, B, 1, 2, bad)
        self.assertFalse(bad.exists())
        roots = [self.root / "One", self.root / "Two"]
        reports = [candidate.build(a, self.a.sha256, A, b, self.b.sha256, B, 1, 2, p) for p in roots]
        self.assertEqual(reports[0], reports[1])
        self.assertEqual({p.name: p.read_bytes() for p in roots[0].iterdir()},
                         {p.name: p.read_bytes() for p in roots[1].iterdir()})
        self.assertEqual(set(p.name for p in roots[0].iterdir()),
                         set(candidate.OUTPUTS.values()) | {"rust-candidate-receipt.json"})
        self.assertEqual(a.read_bytes(), self.a.raw)
        self.assertEqual(b.read_bytes(), self.b.raw)
        self.assertFalse(reports[0]["installed"])

    def test_cli_update_refusal_precedes_any_output_creation(self):
        path, sha = self.envelope("update", self.a, 1)
        output = self.root / "Not created"
        error = io.StringIO()
        with contextlib.redirect_stderr(error), contextlib.redirect_stdout(io.StringIO()):
            code = candidate.main(["stage", str(path), "--sha", sha, "--commit", B,
                                   "--output", str(output)])
        self.assertEqual(code, 2)
        self.assertIn("previous", error.getvalue())
        self.assertFalse(output.exists())


if __name__ == "__main__":
    unittest.main()
