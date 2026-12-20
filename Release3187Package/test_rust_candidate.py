"""Small synthetic package contracts; never start a PE or import user data."""
import contextlib
import io
import json
import os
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
REAL_FONT_ASSETS = {name: dict(pin) for name, pin in contract.FONT_ASSETS.items()}
SMALL_FONTS = {name: ("small owned fixture " + name).encode("ascii") for name in REAL_FONT_ASSETS}


def tree_files(root):
    return {p.relative_to(root).as_posix(): p.read_bytes()
            for p in root.rglob("*") if p.is_file()}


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


def files_for(commit, marker, *, historical=False, legacy=False, padding=0):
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
    if not historical and not legacy:
        build["portable_schema"] = contract.CURRENT_SCHEMA
        build["font_assets"] = {name: pin["sha256"] for name, pin in contract.FONT_ASSETS.items()}
    files["README_RU.txt"] = "Небольшая синтетическая проверка.\n".encode()
    files["build.json"] = json.dumps(build).encode()
    files["pianino-profile.exe"] = worker
    if not historical:
        files["THIRD_PARTY_NOTICES.txt"] = b"Synthetic notices, no external runtime.\n"
    if not historical and not legacy:
        files.update(SMALL_FONTS)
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
        fonts = patch.object(contract, "FONT_ASSETS", {
            name: dict(bytes=len(raw), sha256=contract.digest(raw)) for name, raw in SMALL_FONTS.items()})
        fonts.start()
        self.addCleanup(bank.stop)
        self.addCleanup(loader.stop)
        self.addCleanup(fonts.stop)
        self.a = self.portable(A, b"a")
        self.b = self.portable(B, b"b", padding=9000)

    def portable(self, commit, marker, **kwargs):
        raw = zip_bytes(files_for(commit, marker, **kwargs))
        schema = (contract.HISTORICAL_SCHEMA if kwargs.get("historical") else
                  contract.LEGACY_SCHEMA if kwargs.get("legacy") else contract.CURRENT_SCHEMA)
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

    def test_current_inventory_is_fixed_fifteen_independent_of_zip_order(self):
        self.assertGreater(len(self.b.files["build.json"]), 8192)
        reversed_zip = zip_bytes(dict(reversed(list(self.b.files.items()))))
        other = contract.inspect_portable(reversed_zip, contract.digest(reversed_zip), B)
        names = ["Pianino_Studio.exe", "pianino-profile.exe", "bank.bin", "WebView2Loader.dll",
                 "README_RU.txt", "build.json", "THIRD_PARTY_NOTICES.txt",
                 *sorted(REAL_FONT_ASSETS), "SHA256SUMS.txt"]
        self.assertEqual(list(contract.PAYLOAD_LIMITS), names)
        self.assertEqual(len(names), 15)
        text = "PNFILES3\n" + "".join(contract.digest(self.b.files[n]) + "  " + n + "\n" for n in names)
        self.assertEqual(other.inventory_sha256, contract.digest(text.encode()))
        self.assertEqual(other.inventory_sha256, self.b.inventory_sha256)
        self.assertNotEqual(other.sha256, self.b.sha256)

    def test_legacy_eight_keeps_exact_pnfiles2_and_never_substitutes_for_fifteen(self):
        old = self.portable(A, b"prior", legacy=True)
        read = contract.inspect_portable(old.raw, old.sha256, A)
        self.assertEqual(read.schema, contract.LEGACY_SCHEMA)
        self.assertEqual(len(read.files), 8)
        body = "PNFILES2\n" + "".join(contract.digest(old.files[n]) + "  " + n + "\n"
                                     for n in contract.LEGACY_LIMITS)
        self.assertEqual(read.inventory_sha256, contract.digest(body.encode("ascii")))
        for value, schema in ((old, contract.CURRENT_SCHEMA), (self.a, contract.LEGACY_SCHEMA)):
            with self.assertRaises(contract.CandidateError):
                contract.inspect_portable(value.raw, value.sha256, A, schema)
        for partial in [set(SMALL_FONTS), {next(iter(SMALL_FONTS))}]:
            files = {name: raw for name, raw in self.b.files.items() if name not in partial}
            refresh_sums(files)
            raw = zip_bytes(files)
            with self.assertRaises(contract.CandidateError):
                contract.inspect_portable(raw, contract.digest(raw), B)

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

    def test_each_font_license_and_provenance_stays_pinned_after_recomputed_internal_hashes(self):
        for name in SMALL_FONTS:
            for rewrite_build in (False, True):
                files = dict(self.b.files)
                changed = bytearray(files[name]); changed[-1] ^= 1
                files[name] = bytes(changed)
                if rewrite_build:
                    build = json.loads(files["build.json"])
                    build["font_assets"][name] = contract.digest(files[name])
                    files["build.json"] = json.dumps(build).encode()
                refresh_sums(files)
                raw = zip_bytes(files)
                with self.subTest(name=name, rewrite_build=rewrite_build), self.assertRaises(contract.CandidateError):
                    contract.inspect_portable(raw, contract.digest(raw), B)

    def test_font_paths_types_and_declared_bounds_fail_before_materializing_members(self):
        chosen = "fonts/Manrope-Regular.ttf"
        for other in ("Fonts/Manrope-Regular.ttf", "fonts/../Manrope-Regular.ttf",
                      "fonts\\Manrope-Regular.ttf", "fonts/Manrope-Regular.ttf:stream",
                      "/fonts/Manrope-Regular.ttf", "fonts/fonts/Manrope-Regular.ttf", "fonts/"):
            files = dict(self.b.files); files[other] = files.pop(chosen)
            refresh_sums(files)
            raw = zip_bytes(files)
            with self.subTest(path=other), self.assertRaises(contract.CandidateError):
                contract.inspect_portable(raw, contract.digest(raw), B)
        raw = zip_bytes(self.b.files, alter=lambda entry:
                        setattr(entry, "external_attr", (stat.S_IFLNK | 0o777) << 16)
                        if entry.filename == chosen else None)
        with self.assertRaises(contract.CandidateError):
            contract.inspect_portable(raw, contract.digest(raw), B)
        raw = bytearray(zip_bytes(self.b.files))
        offset = raw.index(b"PK\x01\x02")
        while True:
            name_length, extra_length, comment_length = struct.unpack_from("<HHH", raw, offset + 28)
            name = raw[offset+46:offset+46+name_length].decode("ascii")
            if name == chosen:
                struct.pack_into("<I", raw, offset + 24, contract.PAYLOAD_LIMITS[chosen] + 1)
                break
            offset += 46 + name_length + extra_length + comment_length
        with self.assertRaises(contract.CandidateError):
            contract.inspect_portable(bytes(raw), contract.digest(raw), B)

    def test_real_released_fonts_match_independent_overlay_manifest_and_new_reader(self):
        source = Path(__file__).resolve().parents[1] / "Release3180/Overlay"
        folder = source / "files/Tower Unite Instrument Autoplayer/GUI/Assets/Fonts3180"
        manifest = json.loads((source / "manifest.json").read_bytes())["files"]
        with patch.object(contract, "FONT_ASSETS", REAL_FONT_ASSETS):
            files = files_for(B, b"real-font-byte-readback")
            for name, pin in REAL_FONT_ASSETS.items():
                filename = name.removeprefix("fonts/")
                raw = (folder / filename).read_bytes()
                self.assertEqual((len(raw), contract.digest(raw)), (pin["bytes"], pin["sha256"]))
                self.assertEqual(manifest["Tower Unite Instrument Autoplayer/GUI/Assets/Fonts3180/" + filename]["after_sha256"], pin["sha256"])
                files[name] = raw
            self.assertEqual(sum(len(files[name]) for name in REAL_FONT_ASSETS), 790348)
            refresh_sums(files)
            raw = zip_bytes(files, mode=zipfile.ZIP_DEFLATED)
            accepted = contract.inspect_portable(raw, contract.digest(raw), B, contract.CURRENT_SCHEMA)
            self.assertEqual(accepted.files, {name: files[name] for name in contract.PAYLOAD_LIMITS})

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
        self.assertEqual(tree_files(output), self.b.files)
        before = tree_files(output)
        with self.assertRaises(FileExistsError):
            candidate.stage(checked, output)
        self.assertEqual(tree_files(output), before)
        empty = self.root / "Existing empty"
        empty.mkdir()
        with self.assertRaises(FileExistsError):
            candidate.stage(checked, empty)
        self.assertEqual(list(empty.iterdir()), [])

    def test_old_eight_to_new_fifteen_to_old_eight_keeps_separate_complete_directories(self):
        old = self.portable(A, b"previous-eight", legacy=True)
        a, b = self.root / "A.zip", self.root / "B.zip"
        a.write_bytes(old.raw); b.write_bytes(self.b.raw)
        output = self.root / "Transition"
        receipt = candidate.build(a, old.sha256, A, b, self.b.sha256, B, 1, 2, output,
                                  previous_schema=contract.LEGACY_SCHEMA,
                                  candidate_schema=contract.CURRENT_SCHEMA)
        prior = contract.read_candidate(output / candidate.OUTPUTS["previous_full"],
                                        receipt["outputs"]["previous_full"]["sha256"], expected_commit=A)
        full = contract.read_candidate(output / candidate.OUTPUTS["full"],
                                       receipt["outputs"]["full"]["sha256"], expected_commit=B)
        update = contract.read_candidate(output / candidate.OUTPUTS["update"],
                                         receipt["outputs"]["update"]["sha256"], expected_commit=B,
                                         previous=old, previous_sequence=1, minimum_sequence=1)
        self.assertEqual(full.portable.files, update.portable.files)
        self.assertEqual(update.manifest["previous"]["portable_schema"], contract.LEGACY_SCHEMA)
        for name, item in (("First A", prior), ("New B", update), ("Restored A", prior)):
            target = self.root / name
            result = candidate.stage(item, target)
            self.assertFalse(result["installed"])
            self.assertEqual(tree_files(target), item.portable.files)
            self.assertEqual((target / "fonts").exists(), item.portable.schema == contract.CURRENT_SCHEMA)
        self.assertEqual(a.read_bytes(), old.raw); self.assertEqual(b.read_bytes(), self.b.raw)

    def test_staged_paths_are_checked_before_creation_and_font_write_never_follows_a_link(self):
        captured = self.checked()
        captured.portable.files["../escape"] = b"invalid"
        output = self.root / "Not created"
        with self.assertRaises(contract.CandidateError):
            candidate.stage(captured, output)
        self.assertFalse(output.exists()); self.assertFalse((self.root / "escape").exists())
        if not hasattr(os, "symlink"):
            self.skipTest("symlink API unavailable")
        outside = self.root / "outside"; outside.mkdir()
        (outside / "keep").write_bytes(b"outside untouched")
        output = self.root / "Injected font link"
        original = candidate._publish_new
        injected = False
        def redirect(path, raw):
            nonlocal injected
            if path.parent.name == "fonts" and not injected:
                path.parent.rmdir()
                try:
                    path.parent.symlink_to(outside, target_is_directory=True)
                except OSError as error:
                    self.skipTest("cannot create owned symlink: " + str(error))
                injected = True
            original(path, raw)
        with patch.object(candidate, "_publish_new", side_effect=redirect), self.assertRaises(contract.CandidateError):
            candidate.stage(self.checked(), output)
        self.assertTrue(injected); self.assertTrue((output / ".staging").is_file())
        self.assertEqual(tree_files(outside), {"keep": b"outside untouched"})

    def test_interrupting_a_font_write_preserves_inert_stage_and_never_adopts_it(self):
        checked = self.checked(); output = self.root / "Interrupted fonts"
        original = candidate._publish_new
        def failing(path, raw):
            if path.name == "Manrope-SemiBold.ttf":
                raise OSError("owned font write interrupted")
            original(path, raw)
        with patch.object(candidate, "_publish_new", side_effect=failing), self.assertRaises(OSError):
            candidate.stage(checked, output)
        before = tree_files(output)
        self.assertIn(".staging", before)
        self.assertIn("fonts/Manrope-Regular.ttf", before)
        self.assertNotIn("fonts/Manrope-SemiBold.ttf", before)
        with self.assertRaises(FileExistsError):
            candidate.stage(checked, output)
        self.assertEqual(tree_files(output), before)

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
        before = tree_files(output)
        with self.assertRaises(FileExistsError):
            candidate.stage(checked, output)
        self.assertEqual(tree_files(output), before)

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
