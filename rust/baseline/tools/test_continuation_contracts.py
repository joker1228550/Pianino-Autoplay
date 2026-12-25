"""Negative controls for the same-tests gate, especially zero-test filters."""
import unittest
from pathlib import Path
import subprocess
import tempfile

import continuation_contracts as reader


NAME = "module::tests::selected_regression"
ASSERTION = "selected contract must retain its original identity"
FAILED = f"""running 1 test
test {NAME} ... FAILED

failures:

---- {NAME} stdout ----
thread '{NAME}' panicked at example.rs:1:1:
{ASSERTION}

failures:
    {NAME}

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 250 filtered out; finished in 0.00s
"""
PASSED = f"""running 1 test
test {NAME} ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 250 filtered out; finished in 0.00s
"""


class RegressionGateTests(unittest.TestCase):
    def test_expected_assertion_and_actual_pass_are_distinct(self):
        old = reader.validate_result(NAME, 101, FAILED, "", True, ASSERTION)
        new = reader.validate_result(NAME, 0, PASSED, "", False, ASSERTION)
        self.assertEqual((old["passed"], old["failed"]), (0, 1))
        self.assertEqual((new["passed"], new["failed"]), (1, 0))

    def test_windows_newlines_are_accepted_without_weakening_identity(self):
        reader.validate_result(NAME, 101, FAILED.replace("\n", "\r\n"), "", True, ASSERTION)
        reader.validate_result(NAME, 0, PASSED.replace("\n", "\r\n"), "", False, ASSERTION)

    def test_zero_test_filter_is_not_a_pass(self):
        empty = "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 250 filtered out; finished in 0.00s\n"
        with self.assertRaises(ValueError):
            reader.validate_result(NAME, 0, empty, "", False, ASSERTION)

    def test_other_assertion_is_not_the_expected_failure(self):
        with self.assertRaises(ValueError):
            reader.validate_result(NAME, 101, FAILED.replace(ASSERTION, "unexpected unrelated failure"), "", True, ASSERTION)

    def test_crash_or_compiler_exit_is_not_a_regression(self):
        for code in (-11, 1, 134, 3221225477):
            with self.subTest(code=code), self.assertRaises(ValueError):
                reader.validate_result(NAME, code, FAILED, "", True, ASSERTION)

    def test_another_selected_name_is_refused(self):
        with self.assertRaises(ValueError):
            reader.validate_result(NAME, 0, PASSED.replace(NAME, "module::tests::unrelated"), "", False, ASSERTION)

    def test_ignored_extra_or_duplicate_summaries_are_refused(self):
        for raw in (PASSED.replace("0 ignored", "1 ignored"), PASSED + PASSED,
                    PASSED.replace("1 passed; 0 failed", "1 passed; 1 failed")):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                reader.validate_result(NAME, 0, raw, "", False, ASSERTION)

    def test_candidate_panic_cannot_be_hidden_behind_success(self):
        with self.assertRaises(ValueError):
            reader.validate_result(NAME, 0, PASSED, "thread 'worker' panicked at state.rs:1:1", False, ASSERTION)

    def test_expected_text_outside_the_panic_message_is_refused(self):
        forged = ASSERTION + "\n" + FAILED.replace(ASSERTION, "unrelated assertion failed")
        with self.assertRaises(ValueError):
            reader.validate_result(NAME, 101, forged, "", True, ASSERTION)

    def test_foreign_or_additional_worker_panics_are_refused(self):
        foreign = FAILED.replace(f"thread '{NAME}'", "thread 'foreign_worker'")
        extra = f"thread 'other_worker' panicked at state.rs:1:1:\n{ASSERTION}\n"
        empty = "thread 'foreign_worker' panicked at state.rs:1:1:\n\n"
        for out, err in [(foreign, ""), (FAILED, extra), (FAILED, empty)]:
            with self.subTest(stdout=out, stderr=err), self.assertRaises(ValueError):
                reader.validate_result(NAME, 101, out, err, True, ASSERTION)

    def test_staged_or_untracked_source_cannot_impersonate_head(self):
        with tempfile.TemporaryDirectory(prefix="pn-contract-tree-") as directory:
            root = Path(directory)
            source = root / "rust/crates/fixture/src/lib.rs"
            source.parent.mkdir(parents=True)
            source.write_text("pub fn original() {}\n", encoding="utf-8")
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            reader.git(root, "add", "rust")
            reader.git(root, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "-qm", "fixture")
            before = reader.source_manifest(root, set())
            self.assertEqual(len(before), 1)
            source.write_text("pub fn staged_alternate() {}\n", encoding="utf-8")
            reader.git(root, "add", "rust")
            with self.assertRaises(ValueError):
                reader.source_manifest(root, set())
            # Restore the owned fixture from HEAD, then inject an untracked include.
            reader.git(root, "restore", "--source=HEAD", "--staged", "--worktree", "rust")
            source.with_name("untracked.rs").write_text("pub fn untracked() {}\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                reader.source_manifest(root, set())


if __name__ == "__main__":
    unittest.main()
