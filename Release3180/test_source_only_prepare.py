"""Small generated archives prove preparation scope; no network or music input."""
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import native_validation3180 as native


HERE = Path(__file__).resolve().parent


class PreparationScopeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder = Path(self.temp.name)
        self.root = self.folder / 'prepared'
        self.overlay = self.folder / 'overlay'
        (self.overlay / 'files').mkdir(parents=True)
        self.payload = b'generated source fixture, no musical material\n'
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, 'w') as archive:
            archive.writestr('Source/fixture.txt', self.payload)
        self.source = stream.getvalue()
        self.playlist = b'PK\x03\x04generated archive fixture, no musical material'
        files = {'fixture.txt': hashlib.sha256(self.payload).hexdigest()}
        tree = native.tree_hash(files)
        self.config = dict(
            candidate_version='3.18.0.0', dotnet_sdk='11.0.100',
            source=dict(sha256=hashlib.sha256(self.source).hexdigest(),
                        bytes=len(self.source), tree_sha256=tree, file_count=1),
            playlist=dict(sha256=hashlib.sha256(self.playlist).hexdigest()))
        native.write_new(self.overlay / 'manifest.json', dict(
            schema='pianino-source-overlay3180-v1',
            baseline_archive_sha256=self.config['source']['sha256'],
            baseline_tree_sha256=tree, candidate_tree_sha256=tree,
            candidate_file_count=1, candidate_version='3.18.0.0',
            recognition_worker_unchanged=True, files={}))
        self.calls = []

    def download(self, command, log, *, timeout):
        self.assertEqual(timeout, 210)
        self.assertEqual(Path(command[1]).name, 'download_exact_public3180.py')
        role = command[2]
        self.calls.append(role)
        self.assertIn(role, ('source', 'playlist'))
        data = self.source if role == 'source' else self.playlist
        Path(command[3]).write_bytes(data)
        Path(log).write_text('generated download receipt\n', encoding='utf-8')
        return dict(exit_code=0, timed_out=False)

    def prepare(self, *, source_only=False, download=None, cache=None):
        with patch.object(native, 'CONFIG', self.config), \
                patch.object(native, 'command_log', side_effect=download or self.download), \
                patch.object(native.PinnedSourceCache, 'from_environment', return_value=cache), \
                patch('urllib.request.build_opener', side_effect=AssertionError('unexpected network')), \
                contextlib.redirect_stdout(io.StringIO()):
            native.prepare(self.root, self.overlay, source_only=source_only)
        return json.loads((self.root / 'Evidence/source-identity.json').read_text())

    def test_source_only_keeps_source_identity_without_requesting_playlist(self):
        def source_only_download(command, log, *, timeout):
            self.assertEqual(command[2], 'source', 'source-only requested a playlist')
            return self.download(command, log, timeout=timeout)

        receipt = self.prepare(source_only=True, download=source_only_download)
        self.assertEqual(self.calls, ['source'])
        self.assertFalse((self.root / 'playlist.zip').exists())
        self.assertFalse((self.root / 'Evidence/download-playlist.log').exists())
        for name in ('Baseline31710', 'CandidateA', 'CandidateB'):
            self.assertEqual((self.root / name / 'fixture.txt').read_bytes(), self.payload)
        self.assertEqual(receipt['source_archive_sha256'], self.config['source']['sha256'])
        self.assertEqual(receipt['candidate_tree_sha256'], self.config['source']['tree_sha256'])
        scope = receipt['validation_input_scope']
        self.assertEqual(scope['mode'], 'source-only')
        self.assertIsNone(scope['playlist'])
        self.assertIs(scope['corpus_input_present'], False)
        self.assertIs(scope['corpus_validated'], False)
        self.assertIs(scope['playlist_downloaded'], False)
        self.assertEqual(scope, json.loads((self.root / 'Evidence/input-scope.json').read_text()))

    def test_default_full_preparation_preserves_both_pinned_inputs(self):
        receipt = self.prepare()
        self.assertEqual(self.calls, ['source', 'playlist'])
        self.assertEqual((self.root / 'playlist.zip').read_bytes(), self.playlist)
        scope = receipt['validation_input_scope']
        self.assertEqual(scope['mode'], 'source-and-pinned-playlist')
        self.assertEqual(scope['playlist']['sha256'], self.config['playlist']['sha256'])
        self.assertEqual(scope['playlist']['bytes'], len(self.playlist))
        self.assertIs(scope['corpus_input_present'], True)
        self.assertIs(scope['corpus_validated'], False)
        self.assertIs(scope['playlist_downloaded'], True)

    def test_source_only_cache_hit_needs_no_downloader_and_preserves_cache(self):
        source = self.folder / 'supplied-source.zip'
        source.write_bytes(self.source)
        cache = native.PinnedSourceCache(self.folder / 'cache', self.config['source'])
        cache.publish(source)
        receipt = self.prepare(source_only=True,
                               download=lambda *a, **k: self.fail('unexpected download'), cache=cache)
        self.assertEqual(cache.entry.read_bytes(), self.source)
        self.assertEqual((self.root / 'source.zip').read_bytes(), self.source)
        self.assertIs(receipt['validation_input_scope']['corpus_input_present'], False)

    def test_missing_full_playlist_fails_instead_of_becoming_source_only(self):
        def failed_playlist(command, log, *, timeout):
            if command[2] == 'playlist':
                self.calls.append('playlist')
                return dict(exit_code=1, timed_out=False)
            return self.download(command, log, timeout=timeout)

        with self.assertRaisesRegex(ValueError, 'Failed exact public playlist input'):
            self.prepare(download=failed_playlist)
        self.assertEqual(self.calls, ['source', 'playlist'])
        self.assertFalse((self.root / 'Evidence/source-identity.json').exists())
        self.assertFalse((self.root / 'Evidence/input-scope.json').exists())

    def test_source_only_still_refuses_wrong_source_archive(self):
        def wrong_source(command, log, *, timeout):
            result = self.download(command, log, timeout=timeout)
            Path(command[3]).write_bytes(b'corrupted source')
            return result

        with self.assertRaisesRegex(ValueError, 'Source archive identity differs'):
            self.prepare(source_only=True, download=wrong_source)
        self.assertEqual(self.calls, ['source'])
        self.assertFalse((self.root / 'Evidence/source-identity.json').exists())

    def test_source_only_still_refuses_wrong_baseline_tree(self):
        self.config['source']['tree_sha256'] = '0' * 64
        with self.assertRaisesRegex(ValueError, 'not the exact Windows-tested'):
            self.prepare(source_only=True)
        self.assertEqual(self.calls, ['source'])
        self.assertFalse((self.root / 'Evidence/source-identity.json').exists())

    def test_scope_is_boolean_and_refuses_before_any_request(self):
        for value in (1, 0, None, 'true', 'false'):
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, 'scope must be explicit'):
                self.prepare(source_only=value)
            self.assertFalse(self.root.exists())
        self.assertEqual(self.calls, [])

    def test_existing_root_is_preserved_before_any_request(self):
        self.root.mkdir()
        marker = self.root / 'existing.txt'
        marker.write_bytes(b'preserve')
        with self.assertRaisesRegex(ValueError, 'fresh validation root'):
            self.prepare(source_only=True)
        self.assertEqual(self.calls, [])
        self.assertEqual(marker.read_bytes(), b'preserve')


class Release3187ScopeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        spec = importlib.util.spec_from_file_location('release3187_scope_test', HERE.parent / 'Release3187/native.py')
        cls.latest = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.latest)

    def test_explicit_scope_reaches_oldest_prepare_through_every_overlay(self):
        class ReachedOldest(Exception):
            pass

        for source_only in (False, True):
            with self.subTest(source_only=source_only), patch.object(
                    self.latest.native, 'prepare', side_effect=ReachedOldest) as first:
                with self.assertRaises(ReachedOldest):
                    self.latest.prepare(Path('unused-root'), source_only=source_only)
                first.assert_called_once_with(Path('unused-root'), HERE / 'Overlay', source_only=source_only)

    def test_cli_exposes_separate_source_only_stage_without_changing_prepare(self):
        for stage, source_only in (('prepare', False), ('prepare-source-only', True)):
            with self.subTest(stage=stage), patch('sys.argv', ['native.py', stage, '--root', 'unused-root']), \
                    patch.object(self.latest, 'prepare') as prepare:
                self.latest.main()
                prepare.assert_called_once_with(Path('unused-root').resolve(), source_only=source_only)


if __name__ == '__main__':
    unittest.main()
