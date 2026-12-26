"""Negative controls cannot stand in for execution of a Windows scenario."""
import unittest

import recognition_lifecycle as reader


def fixture(case):
    name, test, ignored, marker, count = case
    stdout = (f"running 1 test\ntest {test} ... ok\n\n"
              "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 19 filtered out; finished in 0.01s\n").encode()
    stderr = ((marker + "\n") * count).encode() if marker else b""
    row = dict(name=name, test=test, ignored_selection=ignored, exit=0, elapsed_ms=10,
               stdout_sha256=reader.digest(stdout), stderr_sha256=reader.digest(stderr))
    return row, stdout, stderr


class IsolatedNativeEvidence(unittest.TestCase):
    def test_all_actual_case_shapes_are_read(self):
        for case in reader.CASES:
            row, out, err = fixture(case)
            reader.check_case(row, case, out, err)

    def test_zero_selected_tests_or_an_ignored_test_is_refused(self):
        case = reader.CASES[0]
        for old, new in [(b"running 1 test", b"running 0 tests"),
                         (b"1 passed; 0 failed; 0 ignored", b"0 passed; 0 failed; 1 ignored"),
                         (case[1].encode(), b"some_other_test")]:
            row, out, err = fixture(case)
            out = out.replace(old, new)
            row["stdout_sha256"] = reader.digest(out)
            with self.assertRaises(ValueError):
                reader.check_case(row, case, out, err)

    def test_failure_timeout_wrong_identity_and_changed_output_are_refused(self):
        case = reader.CASES[0]
        for key, value in [("exit", 101), ("exit", False), ("exit", "timeout"),
                           ("elapsed_ms", 45001), ("ignored_selection", False),
                           ("test", "different"), ("stdout_sha256", "0" * 64)]:
            row, out, err = fixture(case)
            row[key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                reader.check_case(row, case, out, err)

    def test_forced_transition_and_repeated_close_markers_are_required(self):
        for case in (case for case in reader.CASES if case[3]):
            row, out, err = fixture(case)
            err = err.split(b"\n", 1)[1]
            row["stderr_sha256"] = reader.digest(err)
            with self.assertRaises(ValueError):
                reader.check_case(row, case, out, err)

    def test_extra_duplicate_or_zero_test_run_cannot_hide_behind_one_pass(self):
        case = reader.CASES[0]
        for suffix in (
            fixture(case)[1],
            fixture(reader.CASES[1])[1],
            b"running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        ):
            row, out, err = fixture(case)
            out += suffix
            row["stdout_sha256"] = reader.digest(out)
            with self.assertRaises(ValueError):
                reader.check_case(row, case, out, err)


if __name__ == "__main__":
    unittest.main()
