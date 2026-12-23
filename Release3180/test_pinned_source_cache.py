import hashlib
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

from pinned_source_cache import ENV, PinnedSourceCache


class PinnedSourceCacheTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.source = self.root / "source.zip"
        with zipfile.ZipFile(self.source, "x") as z:
            z.writestr("Source/test.txt", "fixed public fixture")
        self.raw = self.source.read_bytes()
        self.pin = dict(sha256=hashlib.sha256(self.raw).hexdigest(), bytes=len(self.raw))
        self.cache = PinnedSourceCache(self.root / "cache", self.pin)

    def test_exact_miss_publish_hit_copy_and_isolation(self):
        target = self.root / "copy.zip"
        self.assertFalse(self.cache.restore(target))
        self.assertFalse(target.exists())
        self.cache.publish(self.source)
        self.assertTrue(self.cache.restore(target))
        self.assertEqual(target.read_bytes(), self.raw)
        self.assertFalse(os.path.samefile(target, self.cache.entry))
        target.write_bytes(b"local replacement")
        self.assertEqual(self.cache.entry.read_bytes(), self.raw)
        self.cache.publish(self.source)
        self.assertEqual(list(self.cache.directory.iterdir()), [self.cache.entry])

    def test_same_length_corruption_refused_without_destination_or_overwrite(self):
        self.cache.publish(self.source)
        bad = bytearray(self.raw)
        bad[-1] ^= 1
        self.cache.entry.write_bytes(bad)
        target = self.root / "copy.zip"
        with self.assertRaises(ValueError):
            self.cache.restore(target)
        self.assertFalse(target.exists())
        self.assertFalse(list(self.root.glob(".pinned-source-*.part")))
        with self.assertRaises(ValueError):
            self.cache.publish(self.source)
        self.assertEqual(self.cache.entry.read_bytes(), bad)

    def test_short_and_non_zip_are_refused(self):
        self.cache.publish(self.source)
        self.cache.entry.write_bytes(self.raw[:-1])
        with self.assertRaises(ValueError):
            self.cache.restore(self.root / "copy.zip")
        other = b"no zip"
        bad = PinnedSourceCache(self.root / "other-cache",
                                dict(sha256=hashlib.sha256(other).hexdigest(), bytes=len(other)))
        path = self.root / "bad"
        path.write_bytes(other)
        with self.assertRaises(ValueError):
            bad.publish(path)
        self.assertFalse(bad.entry.exists())

    def test_preserve_existing_destination(self):
        self.cache.publish(self.source)
        target = self.root / "copy.zip"
        target.write_bytes(b"do not overwrite")
        with self.assertRaises(FileExistsError):
            self.cache.restore(target)
        self.assertEqual(target.read_bytes(), b"do not overwrite")

    def test_environment_is_opt_in_and_identity_is_bounded(self):
        with patch.dict(os.environ, {ENV: ""}):
            self.assertIsNone(PinnedSourceCache.from_environment(self.pin))
        with patch.dict(os.environ, {ENV: str(self.cache.directory)}):
            self.assertEqual(PinnedSourceCache.from_environment(self.pin).entry, self.cache.entry)
        for bad in (dict(self.pin, bytes=0), dict(self.pin, sha256="../escape"),
                    dict(self.pin, bytes=64*1024*1024+1)):
            with self.assertRaises(ValueError):
                PinnedSourceCache(self.cache.directory, bad)
        with self.assertRaises(ValueError):
            PinnedSourceCache(Path("relative"), self.pin)

    @unittest.skipUnless(os.name == "posix", "symlink creation is optional on Windows")
    def test_symlink_cache_root_and_entry_refused(self):
        self.cache.publish(self.source)
        alias = self.root / "alias"
        alias.symlink_to(self.cache.directory, target_is_directory=True)
        with self.assertRaises(ValueError):
            PinnedSourceCache(alias, self.pin).restore(self.root / "copy.zip")
        self.cache.entry.unlink()
        self.cache.entry.symlink_to(self.source)
        with self.assertRaises(ValueError):
            self.cache.restore(self.root / "copy.zip")


if __name__ == "__main__":
    unittest.main()
