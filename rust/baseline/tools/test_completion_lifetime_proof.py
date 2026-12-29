"""Refusal controls for the C38 real execution reader."""
import unittest

from completion_lifetime_proof import CASES, validate


class CompletionReaderTests(unittest.TestCase):
    def logs(self, case, before):
        outcome = "FAILED" if before else "ok"
        counts = "0 passed; 1 failed" if before else "1 passed; 0 failed"
        stdout = (f"running 1 test\ntest {case.name} ... {outcome}\n"
                  f"test result: {outcome}. {counts}; 0 ignored; 0 measured; 0 filtered out\n")
        stderr = case.boundary + "\n"
        stderr += (f"thread 'test' panicked at {case.location}:10:1:\n{case.failure}\n"
                   if before else case.completion + "\n")
        return 101 if before else 0, stdout, stderr

    def test_all_declared_boundaries_have_distinct_case_names_and_validate_both_arms(self):
        self.assertEqual(len(CASES), 17)
        self.assertEqual(len({c.name for c in CASES}), len(CASES))
        for case in CASES:
            for before in (False, True):
                with self.subTest(case=case.name, before=before):
                    validate(case, *self.logs(case, before), before)

    def test_missing_zero_or_ignored_tests_are_not_proof(self):
        case = CASES[0]
        for before in (False, True):
            code, stdout, stderr = self.logs(case, before)
            for bad in (stdout.replace("running 1 test", "running 0 tests"),
                        stdout.replace("0 ignored", "1 ignored"),
                        stdout.replace(case.name, "unrelated::test")):
                with self.subTest(before=before, output=bad):
                    with self.assertRaises(ValueError):
                        validate(case, code, bad, stderr, before)

    def test_compiler_error_abort_and_unrelated_assertion_do_not_reproduce_baseline(self):
        for case in CASES:
            code, stdout, stderr = self.logs(case, True)
            for bad_code, bad_stderr in (
                (1, stderr), (3221226505, stderr), (0, stderr),
                (code, stderr.replace(case.failure, "unrelated assertion")),
                (code, stderr.replace(case.location, "unrelated.rs")),
                (code, stderr + case.completion),
            ):
                with self.subTest(case=case.name, code=bad_code):
                    with self.assertRaises(ValueError):
                        validate(case, bad_code, stdout, bad_stderr, True)

    def test_boundary_is_observed_exactly_once(self):
        case = CASES[-1]
        for before in (False, True):
            code, stdout, stderr = self.logs(case, before)
            for bad in (stderr.replace(case.boundary, ""), stderr + case.boundary):
                with self.assertRaises(ValueError):
                    validate(case, code, stdout, bad, before)

    def test_expected_panic_cannot_hide_an_unrelated_second_panic(self):
        for case in CASES:
            code, stdout, stderr = self.logs(case, True)
            extra = "\nthread 'other' panicked at unrelated.rs:12:3:\nunrelated assertion\n"
            for bad in (stderr + extra, extra + stderr):
                with self.subTest(case=case.name):
                    with self.assertRaises(ValueError):
                        validate(case, code, stdout, bad, True)

    def test_expected_words_outside_the_actual_panic_are_not_evidence(self):
        for case in CASES:
            code, stdout, _ = self.logs(case, True)
            detached = (case.boundary + "\n" + case.location + "\n" + case.failure + "\n"
                        "thread 'other' panicked at unrelated.rs:12:3:\nunrelated assertion\n")
            with self.subTest(case=case.name):
                with self.assertRaises(ValueError):
                    validate(case, code, stdout, detached, True)

    def test_candidate_must_complete_once_without_panic(self):
        case = CASES[6]
        code, stdout, stderr = self.logs(case, False)
        for bad in (stderr.replace(case.completion, ""), stderr + case.completion,
                    stderr + "thread panicked at unrelated.rs"):
            with self.assertRaises(ValueError):
                validate(case, code, stdout, bad, False)


if __name__ == "__main__":
    unittest.main()
