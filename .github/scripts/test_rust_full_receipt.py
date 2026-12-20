"""Independent Full-reader refusal controls, no claimed native observations."""
import copy
import io
import json
import struct
import sys
import unittest
import zipfile
from types import SimpleNamespace
from pathlib import PureWindowsPath, PurePosixPath

import rust_full_receipt as reader

sys.path.insert(0, str(reader.ROOT))
from Release3187Package import test_full_distribution as package_test
from Release3187Package import full_distribution as writer
from Release3187Package import test_rust_candidate as fixture


class FullReaderTests(unittest.TestCase):
    def setUp(self):
        self.case = package_test.FullTests(methodName="runTest")
        self.addCleanup(self.case.doCleanups)
        self.case.setUp()
        self.path, self.receipt = self.case.create()
        self.portable = self.case.delivery.portable_current
        self.ordinary = self.case.kit_files[writer.SETUP]
        self.raw = self.path.read_bytes()
        self.files, self.summary = self.read(self.raw)

    def read(self, raw):
        return reader.full_archive(raw, self.portable, self.ordinary, fixture.B)

    def test_independent_reader_recovers_exact_inner_bytes_without_execution(self):
        self.assertEqual(self.files["portable.zip"], self.portable.raw)
        self.assertEqual(self.summary, self.receipt["initial_music"])
        self.assertEqual(self.case.delivery.run.call_count, 1)
        bundle = reader.public_resources(self.files["resources/current-bundle/current-bundle.json"],
                                         self.files["resources/current-bundle/current.pianino.zip"])
        self.assertEqual(len(bundle), 2)

    def test_reader_refuses_hidden_zip_records_changed_header_alias_and_foreign_file(self):
        for raw in [b"prefix" + self.raw, self.raw + b"trailing", self.raw[:-1],
                    writer.archive_bytes({**self.files, "foreign.txt": b"unknown"})]:
            with self.assertRaises((ValueError, zipfile.BadZipFile)):
                self.read(raw)
        changed = bytearray(self.raw)
        changed[4] = 21
        with self.assertRaises(ValueError):
            self.read(bytes(changed))
        changed = dict(self.files)
        changed["pianino_full.pnfull"] = changed.pop("Pianino_Full.pnfull")
        with self.assertRaises(ValueError):
            self.read(writer.archive_bytes(changed))

    def test_even_rehashed_inventory_cannot_replace_the_tested_portable_or_trust_scope(self):
        for name in ("portable.zip", "Pianino_Studio_Setup.exe", "Pianino_Full.pnfull",
                     "resources/current-bundle/current.pianino.zip"):
            values = dict(self.files)
            values[name] += b"modified"
            values["SHA256SUMS.txt"] = writer._sum_bytes({k: v for k, v in values.items() if k != "SHA256SUMS.txt"})
            with self.subTest(name=name), self.assertRaises(ValueError):
                self.read(writer.archive_bytes(values))
        for name, field in (("setup-build.json", "channel_configured"), ("full.json", "full_release_accepted")):
            values = dict(self.files)
            meta = json.loads(values[name])
            meta[field] = True
            values[name] = writer._canonical(meta)
            values["SHA256SUMS.txt"] = writer._sum_bytes({k: v for k, v in values.items() if k != "SHA256SUMS.txt"})
            with self.assertRaises(ValueError):
                self.read(writer.archive_bytes(values))

    def test_selector_unknown_fields_bad_counter_paths_or_noncanonical_numbers_fail(self):
        original = self.files["Pianino_Full.pnfull"]
        for raw in [original + b"key=runtime\n", original.replace(b"PNFULL1", b"PNFULL2"),
                    original.replace(b"\n1\n", b"\n01\n"), original.replace(b"\n1\n", b"\n65\n"),
                    b"PNFULL1\n../portable.zip\n", original.replace(b"\n", b"\r\n")]:
            with self.assertRaises(ValueError):
                reader.selector(raw, self.portable, self.case.delivery.manifest, self.case.delivery.archive, self.summary)

    def library(self):
        with zipfile.ZipFile(io.BytesIO(self.case.delivery.archive)) as source:
            bundle = {name: source.read(name) for name in source.namelist()}
        entry = json.loads(bundle["library.json"])["Songs"][0]["Entry"]
        name = "pn-import-1-1-0/" + entry["ContentHash"] + ".mid"
        title, path = entry["Title"].encode(), name.encode()
        body = (b"PNMUSIC5PNMUSIC1" + struct.pack("<QIIQB", 2, 1, 0, 1, 0)
            + bytes.fromhex(entry["ContentHash"]) + struct.pack("<I", len(title)) + title
            + struct.pack("<I", len(path)) + path)
        index = body + bytes.fromhex(reader.digest(body))
        marker = ("PNINITIAL1\n" + self.summary["manifest_sha256"] + "\n" + self.summary["archive_sha256"]
                  + "\n1\n" + reader.digest(index) + "\nEND PNINITIAL1\n").encode()
        files = {**reader.SENTINELS, reader.MUSIC + "music.pnlib": index,
            reader.MUSIC + "initial-full.v1": marker, reader.MUSIC + name: bundle["songs/" + entry["FileName"]],
            reader.MUSIC + name.removesuffix(".mid") + ".info": bundle["library.json"]}
        return files, bundle, name

    def test_actual_library_parser_binds_source_index_and_complete_initial_marker(self):
        files, bundle, name = self.library()
        rows = reader.initial_library(files, self.summary, bundle)
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["path"], name)
        mutations = [lambda f: f.update({reader.MUSIC + name: b"different score"}),
                     lambda f: f.update({reader.MUSIC + "initial-full.v1": b"accepted"}),
                     lambda f: f.update({reader.MUSIC + "trash.pnlib": b"private trash must not activate"}),
                     lambda f: f.update({"User-preserved/original.txt": b"lost preference"}),
                     lambda f: f.pop(reader.MUSIC + name.removesuffix(".mid") + ".info")]
        for mutate in mutations:
            changed = dict(files)
            mutate(changed)
            with self.assertRaises((ValueError, KeyError)):
                reader.initial_library(changed, self.summary, bundle)

    def test_initial_companion_receipt_requires_real_pid_exact_summary_and_exit_zero(self):
        summary = self.summary
        data = ("PNCURRENT1\n" + "".join(f"{key}={summary[key]}\n" for key in
            ("manifest_sha256", "archive_sha256", "tracks", "originals", "covers", "bytes"))
            + "published=true\nEND PNCURRENT1\n").encode()
        good = b"PNINITIAL-COMMAND1 42\n" + data + b"PNINITIAL-EXIT1 0\n"
        reader.initial_log(good, summary)
        for bad in [good.replace(b"COMMAND1 42", b"COMMAND1 0"), good.replace(b"EXIT1 0", b"EXIT1 1"),
                    good.replace(b"tracks=1", b"tracks=65"), good.replace(b"published=true", b"published=false"),
                    good + b"extra\n", good.replace(b"\n", b"\r\n")]:
            with self.assertRaises(ValueError):
                reader.initial_log(bad, summary)

    def test_real_distinct_successful_input_pins_are_required(self):
        pins = dict(schema=reader.PIN_SCHEMA, slots={
            "A": dict(commit=fixture.A, portable_sha256="a" * 64, run_id=1, run_attempt=1, sequence=1),
            "B": dict(commit=fixture.B, portable_sha256="b" * 64, run_id=2, run_attempt=1, sequence=2)})
        reader.pins_value(pins)
        for field in ("commit", "portable_sha256", "run_id", "sequence"):
            bad = copy.deepcopy(pins)
            bad["slots"]["B"][field] = bad["slots"]["A"][field]
            with self.assertRaises(ValueError):
                reader.pins_value(bad)
        bad = copy.deepcopy(pins)
        bad["slots"]["B"]["commit"] = None
        with self.assertRaises(ValueError):
            reader.pins_value(bad)


class FirstProfileObservationTests(unittest.TestCase):
    def test_profile_snapshot_order_is_the_same_for_windows_and_posix_paths(self):
        from rust_full_trial import ordered_paths
        names = ["legacy-timing-settings.v1", "Music/music.pnlib",
                 "Practice/AttemptReviews/1.pnreview", "playback-settings.v1"]
        expected = sorted(names)
        windows = PureWindowsPath("C:/profile")
        paths = [windows / name for name in names]
        self.assertNotEqual([p.relative_to(windows).as_posix() for p in sorted(paths)], expected)
        for root in (windows, PurePosixPath("/profile")):
            result = ordered_paths(root, [root / name for name in names])
            self.assertEqual([p.relative_to(root).as_posix() for p in result], expected)

    def test_setup_waits_through_control_creation_and_initial_async_refresh(self):
        from rust_full_trial import wizard_editable
        controls = (101, 102, 103, 202)
        def view(body, enabled):
            return SimpleNamespace(text=lambda _: body, enabled=lambda key: key in enabled)
        self.assertFalse(wizard_editable(view("", controls)))
        self.assertFalse(wizard_editable(view("Состояние", (207,))))
        self.assertFalse(wizard_editable(view("Состояние", (101, 102, 202))))
        self.assertTrue(wizard_editable(view("Установка ещё не создана", controls)))

    def observation(self, opened, count):
        return dict(pid=42, client=[960, 600], home=1, notes=0, frame=0,
                    audio=0, library_open=int(opened), binding_error=0,
                    library_count=count if opened else -1,
                    library_rows=count if opened else -1,
                    library_marked=min(count, 1) if opened else -1,
                    library_current=0 if opened else -1)

    def test_library_opens_without_loading_a_document_for_empty_and_seeded_profiles(self):
        for count in (0, 1):
            for opened in (False, True):
                with self.subTest(count=count, opened=opened):
                    reader.trial_observation(self.observation(opened, count), 42, opened, count)

    def test_open_library_cannot_substitute_document_playback_or_foreign_window(self):
        changes = dict(home=0, notes=1, frame=1, audio=1, library_open=0,
                       binding_error=1, pid=43, client=[880, 520],
                       library_count=65, library_rows=0, library_marked=0,
                       library_current=1)
        for key, value in changes.items():
            with self.subTest(field=key), self.assertRaises(ValueError):
                reader.trial_observation(dict(self.observation(True, 1), **{key: value}), 42, True, 1)

    def test_initial_home_does_not_accept_a_library_that_is_already_open(self):
        with self.assertRaises(ValueError):
            reader.trial_observation(self.observation(True, 0), 42, False, 0)


if __name__ == "__main__":
    unittest.main()
