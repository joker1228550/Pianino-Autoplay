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


class PublicMusicReaderControls(unittest.TestCase):
    """Small parser vectors only; these are never published as native evidence."""
    def setUp(self):
        self.music = reader.music
        m = self.music
        originals = m.source_files()
        self.sources = originals
        entry = json.loads(originals["App/UserData/playlist/library.json"])["Entries"][0]
        self.active = {"library.json": json.dumps(dict(Version=1, Songs=[dict(Entry=entry)],
            Collections=[]), ensure_ascii=False, separators=(",", ":")).encode() + b"\n",
            f"songs/{m.A}.autoplay": originals[f"App/UserData/playlist/{m.A}.autoplay"]}
        preserved = {name: originals["App/UserData/playlist/" + name] for name in ("library.json", "workspace.json")}
        hashes = "PIANINO-LEGACY-FILES-1\n"
        for kind, identity in (("active", m.A), ("trash", m.B), ("trash", m.C)):
            raw = originals[f"App/UserData/playlist/{identity}.autoplay"]
            hashes += f"{kind}={identity};sha256={reader.digest(raw)}\n"
            if kind == "trash":
                preserved[f"trash/{identity}.autoplay"] = raw
        preserved["files.sha256"] = hashes.encode()
        preserved["report.txt"] = ("PIANINO-LEGACY-PRESERVATION-1\nactive=1\ntrash=2\nqueue=1\n"
            "queue_at_end=0\nskip_unavailable=false\naction=preserved-inactive\nautoplay=disabled\n"
            f"queue[0]={m.B};state=trash-unavailable\n\nParser vector, not native output.\n").encode()
        self.package = {"library.pianino.zip": fixture.zip_bytes(self.active),
            "legacy-preservation.v1.zip": fixture.zip_bytes(preserved),
            "music-transfer.txt": b"PIANINO-MUSIC-TRANSFER-RECEIPT-1\nscope=music-only\nactive=1\ntrash=2\n"
                b"settings=not-included\nactivation=none\nqueue=preserved-inactive\nnative-migration=not-claimed\n"}
        for name, raw in originals.items():
            if "/playlist/" in name:
                if name.endswith(".json"):
                    self.package["source/" + name.split("/playlist/")[1]] = raw
            else:
                self.package["source/" + name.split("/workspace/")[1]] = raw
        self.manifest, self.archive, self.summary = self.seal(self.package)

    def seal(self, files):
        files.pop("music-transfer.manifest", None)
        manifest = ("PIANINO-MUSIC-TRANSFER-1\nscope=music-only\ntracks=1\ntrash=2\noptional_auto_missing=1\n"
            + f"files={len(files)}\n" + "".join(f"file={name};bytes={len(raw)};sha256={reader.digest(raw)}\n"
                for name, raw in sorted(files.items())) + "END-PIANINO-MUSIC-TRANSFER-1\n").encode()
        files["music-transfer.manifest"] = manifest
        archive = fixture.zip_bytes(files)
        value = dict(schema="pianino-current-bundle-v2", archive="current.pianino.zip",
            archive_bytes=len(archive), archive_sha256=reader.digest(archive), tracks=1, trash=2,
            optional_auto_missing=1, package_manifest_sha256=reader.digest(manifest),
            files=[dict(path=name, bytes=len(raw), sha256=reader.digest(raw)) for name, raw in sorted(files.items())])
        outer = reader.resources._json(value)
        summary = dict(manifest_sha256=reader.digest(outer), archive_sha256=reader.digest(archive),
            tracks=1, originals=0, covers=0, trash=2, optional_auto_missing=1, metadata_files=2,
            package_manifest_sha256=reader.digest(manifest), bytes=sum(map(len, files.values())))
        return outer, archive, summary

    def profile(self, restored=False):
        m, s = self.music, self.summary
        raw = self.active[f"songs/{m.A}.autoplay"]
        paths = ["pn-import-vector/" + reader.digest(raw) + ".autoplay"]
        rows = [(raw, paths[0])]
        if restored:
            rows += [(m.wrapper(identity), f"pn-song-{native}-0-0.pianino")
                     for native, identity in ((2, m.B), (3, m.C))]
        def index(entries):
            data = b"PNMUSIC5PNMUSIC1" + struct.pack("<QII", len(entries)+1, len(entries), 0)
            for native, (score, path) in enumerate(entries, 1):
                title, path = "Партия Ω".encode(), path.encode()
                data += (struct.pack("<QB", native, 0) + bytes.fromhex(reader.digest(score))
                    + struct.pack("<I", len(title)) + title + struct.pack("<I", len(path)) + path)
            return data + bytes.fromhex(reader.digest(data))
        initial = index(rows[:1])
        mapping = ("PIANINO-MIGRATION-MAP-1\nsource=" + s["package_manifest_sha256"]
            + "\narchive=" + reader.digest(self.package["library.pianino.zip"])
            + "\nscope=indexed-library-and-verified-shortcuts\ntracks=1\ncollections=0\ndeferred=0\n"
            + f"song={m.A};native=1;sha256={reader.digest(raw)}\n").encode()
        receipt = ("PIANINO-MUSIC-WORKING-1\nscope=music-only\nprofile=" + reader.common.PROFILE
            + "\npackage.sha256=" + s["package_manifest_sha256"] + "\nmapping.sha256=" + reader.digest(mapping)
            + "\ninitial.sha256=" + reader.digest(initial) + "\ntracks=1\ntrash=2\nEND-PIANINO-MUSIC-WORKING-1\n").encode()
        marker = ("PNINITIAL2\n" + s["manifest_sha256"] + "\n" + s["archive_sha256"] + "\n"
            + s["package_manifest_sha256"] + "\n1\n2\n" + reader.digest(initial) + "\nEND PNINITIAL2\n").encode()
        files = {**reader.SENTINELS, m.MUSIC + "music.pnlib": index(rows),
            m.MUSIC + "music.pnlib.lease": b"",
            m.MUSIC + "initial-full.v2": marker, m.ORIGIN + "music-transfer.mapping": mapping,
            m.ORIGIN + "music-transfer.receipt": receipt, m.ORIGIN + "music-transfer.initial.pnlib": initial,
            m.MUSIC + paths[0].removesuffix(".autoplay") + ".info": self.active["library.json"],
            **{m.MUSIC + path: score for score, path in rows},
            **{m.ORIGIN + "MusicTransferSource/" + name: data for name, data in self.package.items()}}
        if restored:
            body = ("PIANINO-LEGACY-RESTORED-1\narchive.sha256=" + reader.digest(self.package["legacy-preservation.v1.zip"])
                + "\nentries=2\n")
            for native, identity in ((2, m.B), (3, m.C)):
                body += (f"song={identity};native={native};source.sha256="
                    + reader.digest(self.sources[f"App/UserData/playlist/{identity}.autoplay"])
                    + ";project.sha256=" + reader.digest(m.wrapper(identity)) + "\n")
            files[m.MUSIC + "legacy-restored.v1"] = (body + "sha256=" + reader.digest(body.encode()) + "\n").encode()
            files[m.MUSIC + "legacy-restored.v1.lock"] = b""
        return files

    def test_rich_fixture_keeps_duplicate_payloads_as_two_identities_and_raw_metadata(self):
        parsed = reader.public_resources(self.manifest, self.archive)
        self.assertEqual(parsed, self.package)
        for restored in (False, True):
            checked = self.music.profile(self.profile(restored), self.summary, parsed, reader.SENTINELS, restored)
            self.assertEqual([row["id"] for row in checked["rows"]], [1, 2, 3] if restored else [1])

    def test_current_library_writer_requires_its_exact_empty_retained_lease(self):
        m = self.music
        lease = m.MUSIC + "music.pnlib.lease"
        for restored in (False, True):
            original = self.profile(restored)
            m.profile(original, self.summary, self.package, reader.SENTINELS, restored)
            mutations = [lambda f: f.pop(lease),
                lambda f: f.update({lease: b"foreign writer content"}),
                lambda f: f.update({lease: b"\0"}),
                lambda f: f.update({lease + ".old": b""}),
                lambda f: f.update({m.MUSIC + "queue.pnq.lease": b""}),
                lambda f: f.update({reader.common.PROFILE + "/playback-settings.v1": b"settings"})]
            for mutate in mutations:
                changed = dict(original)
                mutate(changed)
                with self.subTest(restored=restored, mutate=mutate), self.assertRaises((ValueError, KeyError)):
                    m.profile(changed, self.summary, self.package, reader.SENTINELS, restored)

    def test_resealed_fixture_cannot_drop_or_replace_raw_metadata_queue_or_trash_identity(self):
        backup = next(name for name in self.package if name.endswith(".json.bak"))
        for name in (backup, "source/workspace.json", "source/library.json", "legacy-preservation.v1.zip"):
            for replace in (False, True):
                changed = dict(self.package)
                if replace:
                    changed[name] += b"changed"
                else:
                    changed.pop(name)
                manifest, archive, _ = self.seal(changed)
                with self.subTest(name=name, replace=replace), self.assertRaises((ValueError, KeyError, zipfile.BadZipFile)):
                    reader.public_resources(manifest, archive)
        changed = dict(self.package)
        changed[backup] = changed[backup.removesuffix(".bak")]
        manifest, archive, _ = self.seal(changed)
        with self.assertRaises(ValueError):
            reader.public_resources(manifest, archive)

    def test_installed_origin_refuses_implicit_activation_native_claims_missing_backup_and_changed_marker(self):
        m = self.music
        original = self.profile()
        backup = next(name for name in original if name.endswith(".json.bak"))
        mutations = [lambda f: f.pop(backup), lambda f: f.update({m.MUSIC + "queue.pnq": b"automatic queue"}),
            lambda f: f.update({reader.common.PROFILE + "/native.manifest": b"migration"}),
            lambda f: f.update({m.ORIGIN + "music-transfer.mapping": b"foreign origin"}),
            lambda f: f.update({m.MUSIC + "initial-full.v2": b"PNINITIAL1\n"}),
            lambda f: f.update({m.MUSIC + "music.pnlib": self.profile(True)[m.MUSIC + "music.pnlib"]})]
        for mutate in mutations:
            changed = dict(original)
            mutate(changed)
            with self.assertRaises((ValueError, KeyError)):
                m.profile(changed, self.summary, self.package, reader.SENTINELS)

    def test_restored_ids_cannot_merge_change_original_score_or_rebind_initial_marker(self):
        m = self.music
        original = self.profile(True)
        mutations = [lambda f: f.pop(m.MUSIC + "legacy-restored.v1"),
            lambda f: f.update({m.MUSIC + "legacy-restored.v1.lock": b"foreign owner content"}),
            lambda f: f.update({m.MUSIC + "pn-song-3-0-0.pianino": m.wrapper(m.B)}),
            lambda f: f.update({m.ORIGIN + "music-transfer.initial.pnlib": f[m.MUSIC + "music.pnlib"]}),
            lambda f: f.update({"User-preserved/original.txt": b"rewritten"})]
        for mutate in mutations:
            changed = dict(original)
            mutate(changed)
            with self.assertRaises((ValueError, KeyError)):
                m.profile(changed, self.summary, self.package, reader.SENTINELS, True)

    def test_versioned_selector_and_receipt_bind_every_music_scope_field(self):
        s = self.summary
        portable = SimpleNamespace(sha256="b" * 64)
        selector = ("PNFULL2\n" + portable.sha256 + "\n" + str(len(self.manifest)) + "\n"
            + reader.digest(self.manifest) + "\n" + str(len(self.archive)) + "\n" + reader.digest(self.archive)
            + "\n" + "".join(str(s[key]) + "\n" for key in ("tracks", "originals", "covers", "bytes",
                "trash", "optional_auto_missing", "metadata_files", "package_manifest_sha256")) + "END PNFULL2\n").encode()
        report = ("PNCURRENT2\n" + "".join(f"{key}={value}\n" for key, value in s.items())
                  + "published=true\nEND PNCURRENT2\n").encode()
        reader.selector(selector, portable, self.manifest, self.archive, s)
        reader.semantic(report, s, True)
        for key in ("trash", "optional_auto_missing", "metadata_files", "package_manifest_sha256"):
            changed = dict(s)
            changed[key] = "0" * 64 if isinstance(s[key], str) else s[key] + 1
            with self.subTest(field=key), self.assertRaises(ValueError):
                reader.selector(selector, portable, self.manifest, self.archive, changed)
            with self.assertRaises(ValueError):
                reader.semantic(report, changed, True)
        with self.assertRaises(ValueError):
            reader.semantic(report.replace(b"PNCURRENT2", b"PNCURRENT1"), s, True)

    def test_actual_companion_trash_listing_requires_distinct_restored_ids_and_inactive_queue(self):
        origin = "a" * 64
        raw = (f"music_origin_sha256={origin}\ntrash=2\npending_queue=1\nautoplay=false\n"
               f"entry={self.music.B};status=Restored(2)\nentry={self.music.C};status=Restored(3)\n").encode()
        self.music.trash_list(raw, origin, True)
        for changed in (raw.replace(b"Restored(3)", b"Restored(2)"), raw.replace(b"pending_queue=1", b"pending_queue=0"),
                        raw.replace(b"autoplay=false", b"autoplay=true"), raw.replace(b"\n", b"\r\n")):
            with self.assertRaises(ValueError):
                self.music.trash_list(changed, origin, True)

    def test_observed_duplicate_restore_cannot_claim_added_rows_audio_or_active_queue(self):
        # A manually specified post-reopen outcome, not an output fabricated
        # by the native probe or returned by its own expected-state helper.
        values = {0: 0, 43: 0, 70: 0, 190: 1, 191: 3, 315: 1, 600: 1, 601: 0, 602: 2,
            603: 0, 604: 2, 605: 1, 606: 0, 607: 0, 608: 0, 609: 0, 610: 0, 611: 0,
            612: 0, 613: 3, 614: 2, 615: 3, 616: 0, 617: 0, 618: 1, 619: 0, 620: 0, 621: 1, 622: 0}
        row = dict(step="r2-retry-completed", client=[960, 600], values={str(k): v for k, v in values.items()})
        self.music.observation(row)
        for metric, value in ((0, 1), (43, 1), (70, 1), (191, 4), (609, 2), (613, 2),
                              (614, 1), (615, 2), (617, 1), (619, 1), (621, 0), (622, 1)):
            changed = copy.deepcopy(row)
            changed["values"][str(metric)] = value
            with self.subTest(metric=metric), self.assertRaises(ValueError):
                self.music.observation(changed)

    def test_v2_full_envelope_is_read_without_promoting_synthetic_transport_to_personal_acceptance(self):
        from Release3187Package.test_personal_full_distribution import PersonalFullTests
        case = PersonalFullTests(methodName="runTest")
        self.addCleanup(case.doCleanups)
        case.setUp()
        path, expected = case.base.create()
        files, actual = reader.full_archive(path.read_bytes(), case.delivery.portable_current,
            case.base.kit_files[writer.SETUP], fixture.B)
        self.assertEqual(actual, expected["initial_music"])
        self.assertFalse(json.loads(files["full.json"])["full_release_accepted"])
        with self.assertRaises(ValueError):
            # Its deliberately fake trash is useful for transport tests only.
            reader.public_resources(case.delivery.manifest, case.delivery.archive)


class FullCaptureControls(unittest.TestCase):
    """Synthetic parser/capture refusal vectors, never native UI evidence."""

    def setUp(self):
        import rust_full_capture
        from browser_receipt import png_bytes
        self.capture = rust_full_capture
        self.encode = png_bytes

    @staticmethod
    def paint(rgb, rect, color):
        left, top, right, bottom = rect
        for y in range(top, bottom):
            rgb[(y * 960 + left) * 3:(y * 960 + right) * 3] = bytes(color) * (right - left)

    def scene(self, marked):
        # Minimal independently specified legacy-pane shapes at the public
        # 960x600 geometry. No producer measurement builds this test vector.
        rgb = bytearray(bytes((8, 9, 20)) * 960 * 600)
        row = (40, 39, 75) if marked else (20, 22, 43)
        for top in (154, 202):
            self.paint(rgb, (36, top, 924, top + 46), row)
            self.paint(rgb, (49, top + 14, 67, top + 32),
                       (68, 255, 223) if marked else (43, 48, 75))
            if not marked:
                self.paint(rgb, (50, top + 15, 66, top + 31), (20, 22, 43))
        self.paint(rgb, (660, 534, 924, 570), (68, 255, 223) if marked else (20, 22, 43))
        self.paint(rgb, (36, 534, 162, 570), (20, 22, 43))
        self.paint(rgb, (36, 24, 43, 44), (68, 255, 223))
        for i in range(20):
            self.paint(rgb, (10 + i, 400, 11 + i, 401), (100 + i, 80 + i, 60 + i))
        return rgb

    def accepted(self, rgb, marked):
        measured, passed = self.capture.raster(rgb, 960, 600, marked)
        self.assertTrue(passed)
        checked = reader.music.png(self.encode(960, 600, rgb), marked)
        for key in ("colors", "palette", "regions"):
            self.assertEqual(measured[key], checked[key])
        return checked

    def rejected(self, rgb, marked):
        self.assertFalse(self.capture.raster(rgb, 960, 600, marked)[1])
        with self.assertRaises(ValueError):
            reader.music.png(self.encode(960, 600, rgb), marked)

    def test_checked_review_without_border_requires_positioned_rows_boxes_and_buttons(self):
        checked = self.accepted(self.scene(True), True)
        self.assertEqual(checked["palette"]["border"], 0)
        self.assertEqual(checked["row_rgb"], [40, 39, 75])
        self.assertEqual([row["name"] for row in checked["regions"]],
                         ["row-1", "row-2", "checkbox-1", "checkbox-2", "outline-1", "outline-2", "apply", "back"])

    def test_ready_frame_requires_unchecked_outlines_and_cannot_replace_confirmation(self):
        ready = self.scene(False)
        self.assertGreater(self.accepted(ready, False)["palette"]["border"], 40)
        self.rejected(ready, True)
        self.rejected(self.scene(True), False)
        for rect in ((49, 168, 67, 186), (49, 216, 67, 234)):
            changed = bytearray(ready)
            self.paint(changed, rect, (20, 22, 43))
            self.rejected(changed, False)

    def test_global_matching_colors_cannot_hide_missing_or_wrong_rows(self):
        for rect in ((36, 154, 924, 200), (36, 202, 924, 248)):
            changed = self.scene(True)
            self.paint(changed, rect, (20, 22, 43))
            self.rejected(changed, True)
        self.rejected(bytearray(960 * 600 * 3), True)

    def test_missing_checkboxes_and_disabled_or_wrong_actions_are_rejected(self):
        for rect, ink in (((49, 168, 67, 186), (40, 39, 75)),
                          ((49, 216, 67, 234), (40, 39, 75)),
                          ((660, 534, 924, 570), (20, 22, 43)),
                          ((36, 534, 162, 570), (68, 255, 223))):
            changed = self.scene(True)
            self.paint(changed, rect, ink)
            self.rejected(changed, True)

    def test_capture_geometry_requires_exact_client_dpi_and_all_virtual_edges(self):
        rgb = self.scene(True)
        for width, height, data, marked in ((959, 600, rgb, True), (960, 599, rgb, True),
                                            (960, 600, rgb[:-3], True), (960, 600, rgb, 1)):
            with self.assertRaises(AssertionError):
                self.capture.raster(data, width, height, marked)
        with self.assertRaises(ValueError):
            reader.music.png(self.encode(959, 600, bytearray(959 * 600 * 3)), True)
        good = dict(client=[960, 600], dpi=96, origin=[-960, 0], virtual=[-960, 0, 1920, 1080])
        reader.music.capture_geometry(good)
        for changed in (dict(good, client=[961, 600]), dict(good, dpi=120),
                        dict(good, client=[960.0, 600]), dict(good, dpi=96.0),
                        dict(good, origin=[-961, 0]), dict(good, origin=[1, 0]),
                        dict(good, origin=[-960, -1]), dict(good, origin=[-960, 481]),
                        dict(good, virtual=[-960, 0, 959, 1080]), dict(good, origin=[False, 0])):
            with self.assertRaises(ValueError):
                reader.music.capture_geometry(changed)

    def test_failed_printwindow_retains_both_exact_rejected_rasters_and_palette_counts(self):
        # Exercise failure handling with a real memory buffer, while the
        # injected PrintWindow refusal cannot be promoted by valid pixels.
        import ctypes as C
        from pathlib import Path
        from tempfile import TemporaryDirectory
        from unittest.mock import patch
        rgb = self.scene(True)
        bgra = bytearray(960 * 600 * 4)
        bgra[0::4], bgra[1::4], bgra[2::4] = rgb[2::3], rgb[1::3], rgb[0::3]
        memory = C.create_string_buffer(len(bgra))
        flags_seen, released = [], []
        def check(ok, message):
            if not ok:
                raise AssertionError(message)
        def dib(_dc, _header, _mode, pointer, _section, _offset):
            pointer._obj.value = C.addressof(memory)
            return 2
        def refused(_hwnd, _dc, flags):
            flags_seen.append(flags)
            C.memmove(memory, bytes(bgra), len(bgra))
            return False
        win = SimpleNamespace(check=check, create_dc=lambda _: 1, create_dib=dib,
            select_object=lambda *_: 3, high_contrast=lambda: False, print_window=refused,
            png_bytes=self.encode, delete_object=lambda handle: released.append(("bitmap", handle)),
            delete_dc=lambda handle: released.append(("dc", handle)))
        view = SimpleNamespace(hwnd=11, process=SimpleNamespace(pid=12))
        geometry = dict(client=[960, 600], dpi=96, origin=[0, 0], virtual=[0, 0, 1920, 1080])
        with TemporaryDirectory() as temporary, patch.object(self.capture.owned, "_owner"), \
                patch.object(self.capture.owned, "_geometry", return_value=geometry), \
                patch.object(C, "set_last_error", create=True), patch.object(C, "get_last_error", return_value=5, create=True):
            path = Path(temporary) / "review.png"
            with self.assertRaisesRegex(AssertionError, "rejected rasters saved"):
                self.capture.capture(view, win, path, True)
            self.assertFalse(path.exists())
            diagnostic = json.loads(path.with_name("review.capture-failure.json").read_text())
            self.assertFalse(diagnostic["accepted"])
            self.assertEqual(len(diagnostic["attempts"]), 2)
            for row in diagnostic["attempts"]:
                self.assertFalse(row["accepted"])
                self.assertFalse(row["print_succeeded"])
                self.assertEqual(row["palette"]["border"], 0)
                self.assertEqual(row["winerror"], 5)
                data = path.with_name(row["file"]).read_bytes()
                self.assertEqual(data, self.encode(960, 600, rgb))
                self.assertEqual(reader.digest(data), row["sha256"])
        self.assertEqual(flags_seen, [3, 1])
        self.assertEqual(released, [("bitmap", 2), ("dc", 1)])


if __name__ == "__main__":
    unittest.main()
