"""Missing callbacks and unrelated failures must not become native evidence."""
import unittest

from transfer_lifetime_proof import DECLARATION, TESTS, adapt_entry, validate


class NativeResult(unittest.TestCase):
    name = "win::catalog::transfer::lifetime_tests::native_case"

    def check(self, code, stdout, stderr, case=0, before=True):
        _, marker, kind, completion = TESTS[case]
        validate(code, stdout, stderr, self.name, marker, kind, completion, before)

    def test_original_abort_requires_transfer_and_the_selected_native_boundary(self):
        for case in (0, 1):
            marker = TESTS[case][1]
            err = marker + "\nsrc/win/catalog/transfer.rs:1: RefCell already borrowed\npanic in a function that cannot unwind"
            self.check(-1, "running 1 test\n", err, case)
            for code, out, log in (
                (0, "running 1 test\n", err),
                (-1, "running 0 tests\n", err),
                (-1, "running 1 test\n", err.replace(marker, "")),
                (-1, "running 1 test\n", err + "\n" + marker),
                (-1, "running 1 test\n", err.replace("catalog/transfer.rs", "help.rs")),
                (-1, "running 1 test\n", err.replace("already borrowed", "unrelated panic")),
                (-1, "running 1 test\n", err.replace("panic in a function that cannot unwind", "")),
                (-1, "running 1 test\n", err + "\n" + TESTS[case][3]),
            ):
                with self.subTest(case=case, log=log), self.assertRaises(ValueError):
                    self.check(code, out, log, case)

    def test_original_layout_requires_the_exact_independent_gdi_assertion(self):
        out = "running 1 test\ntest result: FAILED. 0 passed; 1 failed; 0 ignored;"
        err = TESTS[2][1] + "\ncatalog/transfer/lifetime_tests.rs:1: " + TESTS[2][2]
        self.check(101, out, err, 2)
        for code, stdout, stderr in (
            (-1, out, err), (101, out.replace("1 failed", "2 failed"), err),
            (101, out, err.replace(TESTS[2][2], "unrelated assertion")),
            (101, out, err.replace("catalog/transfer/lifetime_tests.rs:", "other.rs:")),
        ):
            with self.subTest(stderr=stderr), self.assertRaises(ValueError):
                self.check(code, stdout, stderr, 2)

    def test_candidate_requires_the_exact_test_and_native_cleanup(self):
        out = f"running 1 test\ntest {self.name} ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;"
        for case in range(3):
            err = TESTS[case][1] + "\n" + TESTS[case][3]
            if case == 0:
                err += "\nPN_TRANSFER_COMMAND_CANCEL_BOUNDARY"
            self.check(0, out, err, case, False)
            for code, stdout, stderr in (
                (1, out, err), (0, out.replace(self.name, "other"), err),
                (0, out.replace("1 passed", "0 passed"), err),
                (0, out, err + "\npanicked"), (0, out, TESTS[case][1]),
                (0, out, err + "\n" + TESTS[case][3]),
            ):
                with self.subTest(case=case), self.assertRaises(ValueError):
                    self.check(code, stdout, stderr, case, False)
            if case == 0:
                with self.assertRaises(ValueError):
                    self.check(0, out, err.replace("PN_TRANSFER_COMMAND_CANCEL_BOUNDARY", ""), case, False)

    def test_entry_adapter_preserves_callbacks_and_changes_only_detached_parameters(self):
        marker = b"    let work = Work::spawn(source.clone(), target)?;\n"
        prefix = b"fn proc() { original_callback(); }\nfn open() {\n"
        body = b"    let p = Panel { ci: app.ci, work: Some(work), };\n    original_layout();\n}\n"
        tail = b"\npub(in crate::win) fn dialog_message() { original_dialog(); }\nfn close_all() { original_destroy(); }\n"
        original = prefix + marker + body + tail
        adapted = adapt_entry(original)
        self.assertTrue(adapted.startswith(prefix + marker))
        self.assertIn(b"open_panel(owner, app.ci, source, Some(work))", adapted)
        self.assertIn(body.replace(b"ci: app.ci,", b"ci,", 1)
                      .replace(b"work: Some(work),", b"work,", 1), adapted)
        self.assertTrue(adapted.endswith(tail + DECLARATION))
        for bad in (original.replace(marker, b""), original + marker,
                    original.replace(b"ci: app.ci,", b"ci: false,"),
                    original.replace(b"work: Some(work),", b"work: None,"),
                    original + b"fn open_panel() {}", original + b"mod lifetime_tests;"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                adapt_entry(bad)


if __name__ == "__main__":
    unittest.main()
