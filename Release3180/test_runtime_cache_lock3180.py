"""Exercise the actual pinned inventory on owned synthetic filesystem fixtures."""
import argparse
from hashlib import sha256
import importlib.util
from pathlib import Path
import tempfile
import unittest

from runtime_cache_lock3180 import install


def suite(source):
    class RuntimeCacheLockTests(unittest.TestCase):
        def setUp(self):
            spec = importlib.util.spec_from_file_location('owned_legacy_inventory', source)
            self.common = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(self.common)
            self.folder = tempfile.TemporaryDirectory()
            self.addCleanup(self.folder.cleanup)
            self.root = Path(self.folder.name)
            self.exe = self.root / 'application.exe'
            self.exe.write_bytes(b'owned frozen executable fixture, never executed')
            self.expected = self.common.inventory(self.root)
            self.scope = 'Cache/profiles/' + 'a' * 32 + '/'

        def put(self, name, data=b''):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
            return path

        def test_pinned_predecessor_reproduces_the_observed_updates_failure(self):
            self.put(self.scope + 'updates/.pianino-cache.lock')
            with self.assertRaisesRegex(ValueError, 'Unexpected runtime member'):
                self.common.runtime_inventory(self.root, self.expected)

        def test_all_three_empty_lease_locations_are_explicit_and_preserved(self):
            install(self.common)
            names = [self.scope + branch + '.pianino-cache.lock'
                     for branch in ('', 'temporary/', 'updates/')]
            for name in names:
                self.put(name)
            before = self.common.inventory(self.root)
            markers = self.common.runtime_inventory(self.root, self.expected)
            self.assertEqual(markers, {name: sha256(b'').hexdigest() for name in names})
            self.common.validate_empty_cache_markers(markers)
            self.assertEqual(self.common.inventory(self.root), before)

        def test_profile_data_and_unknown_empty_files_are_not_discarded(self):
            install(self.common)
            self.put(self.scope + 'updates/.pianino-cache.lock')
            for name in ('settings.json', 'score.mid', 'update.zip', 'update.partial',
                         'empty-user-file', '.pianino-cache.lock.backup'):
                with self.subTest(name=name):
                    path = self.put(self.scope + 'updates/' + name,
                                    b'' if name == 'empty-user-file' else b'owned non-musical bytes')
                    before = self.common.inventory(self.root)
                    with self.assertRaisesRegex(ValueError, 'Unexpected runtime member'):
                        self.common.runtime_inventory(self.root, self.expected)
                    self.assertEqual(self.common.inventory(self.root), before)
                    path.unlink()

        def test_nonempty_update_lease_is_not_service_state(self):
            install(self.common)
            for data in (b'\0', b'owner-record', b'{"private":"settings"}'):
                with self.subTest(data=data):
                    path = self.put(self.scope + 'updates/.pianino-cache.lock', data)
                    with self.assertRaisesRegex(ValueError, 'Unexpected runtime member'):
                        self.common.runtime_inventory(self.root, self.expected)
                    self.assertEqual(path.read_bytes(), data)

        def test_similar_paths_do_not_expand_the_allowlist(self):
            install(self.common)
            names = [self.scope + branch + '/.pianino-cache.lock'
                     for branch in ('recordings', 'models', 'updates/nested', 'updates/temporary')]
            names += ['Cache/profiles/' + 'A' * 32 + '/updates/.pianino-cache.lock',
                      'Cache/profiles/' + 'a' * 31 + '/updates/.pianino-cache.lock',
                      'Cache/profiles/' + 'g' * 32 + '/updates/.pianino-cache.lock',
                      'UserData/updates/.pianino-cache.lock']
            for ordinal, name in enumerate(names):
                with self.subTest(name=name):
                    # Windows would alias an existing lowercase profile to an
                    # uppercase spelling. Isolate each actual path so its
                    # enumerated on-disk name is the case under examination.
                    case = self.root / f'case-{ordinal}'
                    case.mkdir()
                    (case / self.exe.name).write_bytes(self.exe.read_bytes())
                    path = case / name
                    path.parent.mkdir(parents=True)
                    path.write_bytes(b'')
                    with self.assertRaisesRegex(ValueError, 'Unexpected runtime member'):
                        self.common.runtime_inventory(case, self.expected)
                    self.assertEqual(path.read_bytes(), b'')

        def test_frozen_runtime_code_may_not_change(self):
            install(self.common)
            self.put(self.scope + 'updates/.pianino-cache.lock')
            self.exe.write_bytes(b'changed executable')
            with self.assertRaisesRegex(ValueError, 'Frozen runtime inventory'):
                self.common.runtime_inventory(self.root, self.expected)

        def test_frozen_runtime_code_may_not_disappear(self):
            install(self.common)
            self.put(self.scope + 'updates/.pianino-cache.lock')
            self.exe.unlink()
            with self.assertRaisesRegex(ValueError, 'Frozen runtime inventory'):
                self.common.runtime_inventory(self.root, self.expected)

        def test_original_inventory_and_link_guards_are_not_replaced(self):
            functions = {name: getattr(self.common, name) for name in
                         ('runtime_inventory', 'inventory', 'is_empty_cache_lock',
                          'validate_empty_cache_markers', 'sha', 'safe_relative')}
            install(self.common)
            install(self.common)
            for name, function in functions.items():
                self.assertIs(getattr(self.common, name), function)
            self.assertEqual(self.common.runtime_inventory(self.root, self.expected), {})

        def test_empty_marker_reader_remains_strict(self):
            install(self.common)
            name = self.scope + 'updates/.pianino-cache.lock'
            self.common.validate_empty_cache_markers({name: sha256(b'').hexdigest()})
            for markers in ({name: sha256(b'x').hexdigest()},
                            {self.scope + 'updates/score.mid': sha256(b'').hexdigest()}):
                with self.subTest(markers=markers), self.assertRaisesRegex(ValueError, 'Unexpected ignored'):
                    self.common.validate_empty_cache_markers(markers)

        def test_changed_source_or_unknown_rule_is_refused(self):
            original = Path(self.common.__file__)
            changed = self.put('changed-common.py', original.read_bytes() + b'\n')
            self.common.__file__ = str(changed)
            with self.assertRaisesRegex(ValueError, 'contract changed'):
                install(self.common)
            self.common.__file__ = str(original)
            self.common.EMPTY_CACHE_LOCK_PATTERN = '.*'
            with self.assertRaisesRegex(ValueError, 'contract changed'):
                install(self.common)

        def test_changed_empty_digest_is_refused(self):
            self.common.EMPTY_CACHE_LOCK_SHA256 = sha256(b'nonempty').hexdigest()
            with self.assertRaisesRegex(ValueError, 'contract changed'):
                install(self.common)

    return unittest.defaultTestLoader.loadTestsFromTestCase(RuntimeCacheLockTests)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--common', type=Path, required=True)
    args = parser.parse_args()
    result = unittest.TextTestRunner(verbosity=2).run(suite(args.common.resolve(strict=True)))
    raise SystemExit(0 if result.wasSuccessful() else 1)


if __name__ == '__main__':
    main()
