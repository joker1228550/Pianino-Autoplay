"""Reject missing cases and unrelated failures in exact native before/after proof."""
from pathlib import Path
import subprocess
import tempfile
import unittest

from product_integrity_proof import CASES, MODULES, inventory, validate


def logs(case, before):
    failed = before and case.kind != "control"
    stdout = "running 1 test\n" + case.boundary + "\n"
    stderr = ""
    if not failed:
        stdout += (case.completion + "\n" + f"test {case.name} ... ok\n"
                   "test result: ok. 1 passed; 0 failed; 0 ignored;\n")
        return 0, stdout, stderr
    message = "RefCell already mutably borrowed: BorrowError" if case.kind in (
        "borrow_panic", "callback_abort") else case.failure
    stderr = f"thread 'selected' panicked at crates/neon/src/{case.location}:10:4:\n{message}\n"
    if case.kind == "callback_abort":
        stderr += ("thread 'selected' panicked at library/core/src/panicking.rs:20:4:\n"
                   "panic in a function that cannot unwind\n"
                   "thread caused non-unwinding panic. aborting.\n")
        return 3221226505, stdout, stderr
    stdout += (f"test {case.name} ... FAILED\n"
               "test result: FAILED. 0 passed; 1 failed; 0 ignored;\n")
    return 101, stdout, stderr


class IntegrityReaderTests(unittest.TestCase):
    def test_windows_external_source_changes_are_bound(self):
        with tempfile.TemporaryDirectory(prefix="pianino-proof-inputs-") as temp:
            root = Path(temp)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            source = root / "Release3187Upgrade/Current"
            source.mkdir(parents=True)
            (source / "signed.rs").write_bytes(b'#[path = "manifest.rs"] mod manifest;\n')
            (source / "manifest.rs").write_bytes(b"pub const SCHEMA: u8 = 1;\n")
            subprocess.run(["git", "-c", "core.autocrlf=false", "add", "Release3187Upgrade"],
                           cwd=root, check=True)
            original = inventory(root)
            self.assertEqual(set(original), {
                "Release3187Upgrade/Current/signed.rs",
                "Release3187Upgrade/Current/manifest.rs",
            })
            (source / "manifest.rs").write_bytes(b"pub const SCHEMA: u8 = 2;\n")
            changed = inventory(root)
            self.assertEqual(set(changed), set(original))
            self.assertNotEqual(original["Release3187Upgrade/Current/manifest.rs"],
                                changed["Release3187Upgrade/Current/manifest.rs"])
            self.assertEqual(original["Release3187Upgrade/Current/signed.rs"],
                             changed["Release3187Upgrade/Current/signed.rs"])

    def test_exact_expected_results_validate_both_arms(self):
        self.assertEqual(len(CASES), 15)
        self.assertEqual(len({c.name for c in CASES}), len(CASES))
        self.assertEqual(sum(c.kind == "control" for c in CASES), 2)
        self.assertEqual(sum(c.kind != "control" for c in CASES), 13)
        self.assertEqual(len(MODULES), 5)
        self.assertEqual(len({path for parent, test, _ in MODULES for path in (parent, test)}), 10)
        for case in CASES:
            for before in (False, True):
                with self.subTest(case=case.name, before=before):
                    validate(case, *logs(case, before), before)

    def test_missing_or_repeated_product_boundary_is_refused(self):
        for case in CASES:
            code, out, err = logs(case, False)
            for altered in (out.replace(case.boundary, "setup only"), out + case.boundary):
                with self.subTest(case=case.name), self.assertRaises(ValueError):
                    validate(case, code, altered, err, False)

    def test_missing_ignored_and_wrong_case_cannot_count_as_candidate(self):
        for case in CASES:
            code, out, err = logs(case, False)
            for altered in (out.replace("running 1 test", "running 0 tests"),
                            out.replace("0 ignored", "1 ignored"),
                            out.replace(f"test {case.name} ... ok", "test unrelated ... ok")):
                with self.subTest(case=case.name), self.assertRaises(ValueError):
                    validate(case, code, altered, err, False)

    def test_unrelated_panic_compile_failure_and_native_crash_are_not_baseline(self):
        for case in CASES:
            code, out, err = logs(case, True)
            if case.kind == "control":
                continue
            for bad_code, bad_error in ((1, "compiler error"), (3221225477, "access violation"),
                                        (code, err.replace(case.location, "unrelated.rs"))):
                with self.subTest(case=case.name), self.assertRaises(ValueError):
                    validate(case, bad_code, out, bad_error, True)

    def test_assertion_words_outside_selected_panic_do_not_prove_baseline(self):
        for case in CASES:
            if case.kind != "assertion":
                continue
            code, out, err = logs(case, True)
            with self.subTest(case=case.name), self.assertRaises(ValueError):
                validate(case, code, out + case.failure, err.replace(case.failure, "different failure"), True)

    def test_unexpected_extra_panic_is_rejected(self):
        for case in CASES:
            code, out, err = logs(case, True)
            err += "thread 'extra' panicked at unrelated.rs:44:7:\nunrelated failure\n"
            with self.subTest(case=case.name), self.assertRaises(ValueError):
                validate(case, code, out, err, True)

    def test_candidate_panic_or_nonzero_exit_is_rejected(self):
        for case in CASES:
            _, out, err = logs(case, False)
            for code, error in ((101, err), (0, "thread 'candidate' panicked at failure.rs:2:1:\n")):
                with self.subTest(case=case.name), self.assertRaises(ValueError):
                    validate(case, code, out, error, False)


if __name__ == "__main__":
    unittest.main()
