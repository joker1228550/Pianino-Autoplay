"""Reject absent tests, unrelated aborts and forged cleanup markers."""
import unittest

from settings_lifetime_proof import TESTS, adapt_legacy, validate


class NativeResult(unittest.TestCase):
    panel = "playback_settings"
    name = "win::playback_settings::lifetime_tests::native_case"

    def check(self, code, stdout, stderr, case=0, before=True):
        _, marker, kind, completion = TESTS[case]
        validate(code, stdout, stderr, self.name, self.panel, marker, kind, completion, before)

    def test_original_abort_requires_selected_panel_and_native_boundary(self):
        marker = TESTS[0][1]
        err = marker + "\nsrc/win/playback_settings.rs:1: RefCell already borrowed\npanic in a function that cannot unwind"
        self.check(-1, "running 1 test\n", err)
        for code, out, log in (
            (0, "running 1 test\n", err),
            (-1, "running 0 tests\n", err),
            (-1, "running 1 test\n", err.replace(marker, "")),
            (-1, "running 1 test\n", err.replace("playback_settings.rs", "other.rs")),
            (-1, "running 1 test\n", err.replace("already borrowed", "unrelated panic")),
            (-1, "running 1 test\n", err.replace("panic in a function that cannot unwind", "")),
        ):
            with self.subTest(log=log), self.assertRaises(ValueError):
                self.check(code, out, log)

    def test_layout_failures_require_the_exact_independent_gdi_or_window_assertion(self):
        out = "running 1 test\ntest result: FAILED. 0 passed; 1 failed; 0 ignored;"
        for case in (1, 2):
            err = TESTS[case][1] + "\nsettings_lifetime_tests.rs:1: " + TESTS[case][2]
            self.check(101, out, err, case)
            for code, stdout, stderr in (
                (-1, out, err), (101, out.replace("1 failed", "2 failed"), err),
                (101, out, err.replace(TESTS[case][2], "unrelated assertion")),
                (101, out, err.replace("settings_lifetime_tests.rs:", "other.rs:")),
            ):
                with self.subTest(case=case), self.assertRaises(ValueError):
                    self.check(code, stdout, stderr, case)

    def test_candidate_needs_one_selected_success_and_cleanup(self):
        out = f"running 1 test\ntest {self.name} ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;"
        for case in range(3):
            err = TESTS[case][1] + "\n" + TESTS[case][3]
            self.check(0, out, err, case, False)
            for code, stdout, stderr in (
                (1, out, err), (0, out.replace(self.name, "other"), err),
                (0, out.replace("1 passed", "0 passed"), err),
                (0, out, err + "\npanicked"), (0, out, TESTS[case][1]),
            ):
                with self.subTest(case=case), self.assertRaises(ValueError):
                    self.check(code, stdout, stderr, case, False)

    def test_legacy_adapter_preserves_the_original_lifecycle_tail(self):
        original = (b"fn old() {\n    let expected = editor.semantic_revision();\n"
                    b"    let preference = path(app.ci);\n    let page = Panel { ci: app.ci, };\n"
                    b"    original_lifecycle();\n}\n"
                    b"\npub(super) fn dialog_message() { later(path(app.ci)); }\n")
        adapted = adapt_legacy(original)
        self.assertIn(b"open_panel(owner, app.ci, rules, expected)", adapted)
        self.assertIn(b"let preference = path(ci);", adapted)
        self.assertIn(b"original_lifecycle();\n}\n", adapted)
        self.assertTrue(adapted.endswith(b"fn dialog_message() { later(path(app.ci)); }\n"))
        with self.assertRaises(ValueError):
            adapt_legacy(original.replace(b"path(app.ci)", b"other(app.ci)"))


if __name__ == "__main__":
    unittest.main()
