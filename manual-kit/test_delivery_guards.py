"""Refuse incomplete source ZIPs and unbound or rebound native evidence."""
import copy
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
import warnings
import zipfile

from assemble_candidate import verify_reports
from verify_source_archive import verify, SOURCE_PREFIX


class SourceArchive(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        subprocess.run(["git", "init", "-q", str(self.root)], check=True)
        (self.root / "src").mkdir()
        (self.root / "src/main.rs").write_text("fn main() {}\n")
        (self.root / "input.bin").write_bytes(bytes(range(256)))
        subprocess.run(["git", "-C", str(self.root), "add", "."], check=True)
        subprocess.run(["git", "-C", str(self.root), "-c", "user.name=Local Fixture",
                        "-c", "user.email=fixture@example.invalid", "commit", "-qm", "fixture"], check=True)
        self.commit = subprocess.check_output(["git", "-C", str(self.root), "rev-parse", "HEAD"], text=True).strip()
        self.archive = self.root / "source.zip"
        subprocess.run(["git", "-C", str(self.root), "archive", "--format=zip",
                        "--prefix=" + SOURCE_PREFIX, "--output=" + str(self.archive), self.commit], check=True)

    def mutate(self, mode):
        destination = self.root / (mode + ".zip")
        with zipfile.ZipFile(self.archive) as source, zipfile.ZipFile(destination, "w") as target:
            target.comment = self.commit.encode()
            for item in source.infolist():
                if mode == "missing" and item.filename.endswith("main.rs"):
                    continue
                data = source.read(item)
                if mode == "changed" and item.filename.endswith("input.bin"):
                    data = data[:-1] + b"X"
                target.writestr(item, data)
            if mode == "extra":
                target.writestr(SOURCE_PREFIX + "extra.rs", b"extra")
            if mode == "duplicate":
                with warnings.catch_warnings():
                    warnings.simplefilter("ignore", UserWarning)
                    target.writestr(SOURCE_PREFIX + "src/main.rs", b"fn main() {}\n")
        return destination

    def test_full_committed_inventory_and_bytes(self):
        result = verify(self.root, self.archive, self.commit)
        self.assertTrue(result["exact_git_blobs"])
        self.assertEqual(result["files"], 2)

    def test_valid_crc_and_commit_comment_do_not_admit_missing_changed_extra_or_duplicate(self):
        for mode in ("missing", "changed", "extra", "duplicate"):
            with self.subTest(mode=mode):
                path = self.mutate(mode)
                with zipfile.ZipFile(path) as zipped:
                    self.assertIsNone(zipped.testzip())
                    self.assertEqual(zipped.comment, self.commit.encode())
                with self.assertRaises(ValueError):
                    verify(self.root, path, self.commit)


class EvidenceFiles(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.stage = Path(self.tmp.name)
        commit, tree, exe, portable = "1" * 40, "2" * 40, "3" * 64, "4" * 64
        self.reports = {
            "verified_m0": dict(schema="pianino.portable-zip.native.v1", passed=True, commit=commit,
                                origin="delivered-portable-zip", extracted_files=15, exe_sha256=exe,
                                portable=dict(portable_sha256=portable)),
            "native_assist": dict(schema="pianino.retained-c4.assist-owner.v1",
                                  passed=True, source_commit=commit, source_tree=tree,
                                  producer=dict(run_id=123, run_attempt=1),
                                  normal_studio_entry=True, retained_portable=True,
                                  portable=dict(sha256=portable, exe_sha256=exe)),
        }
        self.binding = dict(product=dict(commit=commit, tree=tree),
                            original_portable=dict(studio_exe_sha256=exe, sha256=portable))
        for key, report in self.reports.items():
            data = json.dumps(report).encode()
            name = key + ".json"
            (self.stage / name).write_bytes(data)
            self.binding[key] = dict(passed=True, run_id=123, run_attempt=1,
                                     product_commit=commit, exe_sha256=exe,
                                     result_file=name, result_sha256=sha256(data).hexdigest(),
                                     retained_portable=True, normal_studio_entry=True)

    def test_actual_bound_reports(self):
        verify_reports(self.stage, self.binding)

    def test_passed_metadata_without_actual_evidence_is_refused(self):
        (self.stage / "native_assist.json").unlink()
        with self.assertRaises(ValueError):
            verify_reports(self.stage, self.binding)

    def test_changed_bytes_are_refused_even_when_binding_still_says_passed(self):
        (self.stage / "verified_m0.json").write_text("{}")
        with self.assertRaises(ValueError):
            verify_reports(self.stage, self.binding)

    def test_assist_producer_must_match_verified_m0_run_and_attempt(self):
        for field, changed in (("run_id", 124), ("run_attempt", 2)):
            for side in ("binding", "report"):
                with self.subTest(field=field, side=side):
                    altered = copy.deepcopy(self.binding)
                    report = copy.deepcopy(self.reports["native_assist"])
                    if side == "binding":
                        altered["verified_m0"][field] = changed
                    else:
                        report["producer"][field] = changed
                    raw = json.dumps(report).encode()
                    path = self.stage / altered["native_assist"]["result_file"]
                    original = path.read_bytes()
                    path.write_bytes(raw)
                    altered["native_assist"]["result_sha256"] = sha256(raw).hexdigest()
                    try:
                        with self.assertRaisesRegex(ValueError, "Assist producer differs from verified M0"):
                            verify_reports(self.stage, altered)
                    finally:
                        path.write_bytes(original)

    def test_recomputed_hash_cannot_rebind_another_product_or_entry_route(self):
        for key, changes in (
            ("verified_m0", dict(commit="5" * 40)),
            ("verified_m0", dict(passed=False)),
            ("native_assist", dict(source_commit="5" * 40)),
            ("native_assist", dict(source_tree="5" * 40)),
            ("native_assist", dict(normal_studio_entry=False)),
            ("native_assist", dict(portable=dict(sha256="6" * 64, exe_sha256="3" * 64))),
        ):
            with self.subTest(key=key, changes=changes):
                altered = copy.deepcopy(self.binding)
                report = dict(self.reports[key], **changes)
                raw = json.dumps(report).encode()
                path = self.stage / altered[key]["result_file"]
                original = path.read_bytes()
                path.write_bytes(raw)
                altered[key]["result_sha256"] = sha256(raw).hexdigest()
                try:
                    with self.assertRaises(ValueError):
                        verify_reports(self.stage, altered)
                finally:
                    path.write_bytes(original)


if __name__ == "__main__":
    unittest.main()
