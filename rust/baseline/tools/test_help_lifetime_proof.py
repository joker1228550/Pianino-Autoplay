"""Prevent unrelated failures and missing native tests from becoming evidence."""
import unittest

from help_lifetime_proof import validate


class NativeResult(unittest.TestCase):
    name = "win::help::lifetime_tests::native_case"
    marker = "PN_HELP_UPDATE_DESTROY_BOUNDARY"
    completed = "PN_HELP_UPDATE_REAP font=0 owner_enabled=1"

    def check(self, code, stdout, stderr, kind="borrow", before=True):
        validate(code, stdout, stderr, self.name, self.marker, kind, before)

    def test_actual_original_borrow_abort_is_distinct_from_other_failures(self):
        log = self.marker + "\ncrates/neon/src/win/help.rs:99:3: RefCell already borrowed\npanic in a function that cannot unwind"
        self.check(-1, "running 1 test\n", log)
        for code, out, err in ((0, "running 1 test\n", log),
                               (-1, "running 0 tests\n", log),
                               (-1, "running 1 test\n", log.replace(self.marker, "")),
                               (-1, "running 1 test\n", self.name + "\n" + log.replace("help.rs", "other.rs")),
                               (-1, "running 1 test\n", log.replace("already borrowed", "out of memory")),
                               (-1, "running 1 test\n", log.replace("panic in a function that cannot unwind", ""))):
            with self.subTest(code=code, out=out, err=err), self.assertRaises(ValueError):
                self.check(code, out, err)

    def test_font_case_requires_its_own_assertion_and_exact_one_failure(self):
        out = "running 1 test\ntest result: FAILED. 0 passed; 1 failed; 0 ignored;"
        err = self.marker + "\nhelp/lifetime_tests.rs: PN_HELP_UNADOPTED_FONT_LEAK"
        self.check(101, out, err, "font")
        for code, stdout, stderr in ((-1, out, err), (101, out.replace("1 failed", "2 failed"), err),
                                     (101, out, err.replace("PN_HELP_UNADOPTED_FONT_LEAK", "unexpected"))):
            with self.subTest(code=code), self.assertRaises(ValueError):
                self.check(code, stdout, stderr, "font")

    def test_candidate_requires_the_exact_selected_test_and_success(self):
        out = f"running 1 test\ntest {self.name} ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;"
        self.check(0, out, self.marker + "\n" + self.completed, before=False)
        for code, stdout, stderr in ((1, out, self.marker),
                                     (0, out.replace(self.name, "another_test"), self.marker),
                                     (0, out.replace("1 passed", "0 passed"), self.marker),
                                     (0, out, self.marker + "\npanicked"), (0, out, ""),
                                     (0, out, self.marker)):
            with self.subTest(code=code), self.assertRaises(ValueError):
                self.check(code, stdout, stderr, before=False)

    def test_unknown_original_failure_is_refused(self):
        with self.assertRaisesRegex(ValueError, "Unknown"):
            self.check(101, "running 1 test\n", self.marker + " help.rs", "unknown")

    def test_layout_candidate_must_check_deferred_close_as_well_as_forced_destruction(self):
        out = f"running 1 test\ntest {self.name} ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;"
        marker = "PN_HELP_LAYOUT_DESTROY_BOUNDARY"
        err = marker + "\nPN_HELP_LAYOUT_REAP new_font=0 old_font=0 owner_enabled=1"
        with self.assertRaisesRegex(ValueError, "deferred close"):
            validate(0, out, err, self.name, marker, "font", False)
        validate(0, out, err + "\nPN_HELP_LAYOUT_DEFERRED_CLOSE font_retained_until_destroy=1",
                 self.name, marker, "font", False)

    def test_each_original_assertion_requires_its_own_marker(self):
        out = "running 1 test\ntest result: FAILED. 0 passed; 1 failed; 0 ignored;"
        for kind, failure in (("close", "PN_HELP_CLOSE_REQUEST_LOST"),
                              ("shared", "PN_HELP_SHARED_FONT_RELEASED"),
                              ("owner", "PN_HELP_OWNER_CLOSE_REQUEST_LOST")):
            err = self.marker + "\nhelp/lifetime_tests.rs: " + failure
            self.check(101, out, err, kind)
            with self.assertRaises(ValueError):
                self.check(101, out, err.replace(failure, "PN_HELP_UNADOPTED_FONT_LEAK"), kind)


if __name__ == "__main__":
    unittest.main()
