import unittest

from c6_native_lifetimes import exact_pass


class NativeResultTests(unittest.TestCase):
    name = "win::updates::lifetime_tests::owned_case"

    def output(self, result="ok. 1 passed; 0 failed; 0 ignored; 16 filtered out", line="ok"):
        return f"running 1 test\ntest {self.name} ... {line}\ntest result: {result}; finished in 0.01s\n"

    def test_exact_named_case_and_interleaved_child_output(self):
        exact_pass(self.name, 0, self.output())
        exact_pass(self.name, 0, self.output(line="owned child boundary\nok"))

    def test_zero_match_and_ignored_cannot_report_pass(self):
        for output in (
            "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 17 filtered out;\n",
            self.output(result="ok. 0 passed; 0 failed; 1 ignored", line="ignored"),
            self.output().replace(self.name, "a_different_test"),
        ):
            with self.assertRaises(ValueError):
                exact_pass(self.name, 0, output)

    def test_failure_timeout_and_duplicate_summary_are_rejected(self):
        for code, output in (
            (101, self.output()),
            (None, self.output()),
            (0, self.output() + self.output()),
            (0, self.output(result="FAILED. 0 passed; 1 failed; 0 ignored", line="FAILED")),
        ):
            with self.assertRaises(ValueError):
                exact_pass(self.name, code, output)


if __name__ == "__main__":
    unittest.main()
