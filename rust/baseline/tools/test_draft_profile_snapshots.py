"""Artifact transport regression: missing directories require an actual ZIP."""
import tempfile
from pathlib import Path
import unittest

from draft_profile_snapshots import compare, inspect, retain, serialize


class RetainedParentSnapshotTests(unittest.TestCase):
    def test_empty_snapshot_survives_artifact_directory_omission(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "before"
            root.mkdir()
            archive = Path(work) / "before.zip"
            row = retain(root, archive)
            self.assertEqual(row["bytes"], 22)
            raw = archive.read_bytes()
            self.assertEqual(compare(root, raw, {}), {})
            root.rmdir()
            self.assertEqual(compare(root, raw, {}), {})
            with self.assertRaises(ValueError):
                compare(root, b"", {})

    def test_nonempty_snapshot_requires_retained_files_and_exact_observation(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "before"
            root.mkdir()
            song = root / "настройки.txt"
            song.write_bytes(b"protected")
            archive = Path(work) / "before.zip"
            retain(root, archive)
            raw = archive.read_bytes()
            expected = inspect(raw)
            self.assertEqual(compare(root, raw, expected), expected)
            with self.assertRaises(ValueError):
                compare(root, raw, {})
            song.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                compare(root, raw, expected)
            song.unlink()
            root.rmdir()
            with self.assertRaises(ValueError):
                compare(root, raw, expected)

    def test_archive_refuses_extra_bytes_unsafe_paths_and_wrong_serialization(self):
        for raw in (serialize({}) + b"hidden", serialize({"../outside": b"x"}),
                    serialize({"A": b"x", "a": b"y"}), serialize({"C:/x": b"x"})):
            with self.assertRaises(ValueError):
                inspect(raw)

    def test_snapshot_never_overwrites_an_existing_archive(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "before"
            root.mkdir()
            archive = Path(work) / "before.zip"
            archive.write_bytes(b"owner")
            with self.assertRaises(FileExistsError):
                retain(root, archive)
            self.assertEqual(archive.read_bytes(), b"owner")


if __name__ == "__main__":
    unittest.main()
