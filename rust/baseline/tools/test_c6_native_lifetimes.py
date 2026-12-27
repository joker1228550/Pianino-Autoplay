import unittest
from copy import deepcopy
import json
from pathlib import Path
import re
import tempfile
from unittest.mock import patch

from c6_native_lifetimes import CASES, ROOT, SCHEMA, digest, exact_pass, verify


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
            (False, self.output()),
            (None, self.output()),
            (0, self.output() + self.output()),
            (0, self.output(result="FAILED. 0 passed; 1 failed; 0 ignored", line="FAILED")),
        ):
            with self.assertRaises(ValueError):
                exact_pass(self.name, code, output)

    def test_owned_worker_inventory_covers_every_real_case(self):
        # These owners must each have an isolated retained process log. A new
        # Rust test is not picked up by an exact-filter runner automatically.
        names = [name for name, _ in CASES]
        self.assertEqual(len(names), len(set(names)))
        for module, tests, filename in (
                ("win/help", "navigation_tests", "win/help/navigation_tests.rs"),
                ("win/accessibility", "appearance_tests", "win/accessibility/appearance_tests.rs"),
                ("win/recognition/navigation", "tests", "win/recognition/navigation/tests.rs"),
                ("win/accessibility", "data_tests", "win/accessibility/data_tests.rs"),
                ("win/music", "route_tests", "win/music/route_tests.rs"),
                ("win/workspace/clear", "tests", "win/workspace/clear/tests.rs"),
                ("win/keyboard_timing_settings", "lifetime_tests", "win/settings_lifetime_regression.rs"),
                ("win/preparation_settings", "lifetime_tests", "win/settings_lifetime_regression.rs"),
                ("win/midi_import_settings", "lifetime_tests", "win/midi_import_settings/lifetime_tests.rs"),
                ("win/document/loading", "lifetime_tests", "win/document/loading/lifetime_tests.rs"),
                ("win/sound", "lifetime_tests", "win/sound/lifetime_tests.rs"),
                ("win/sound/output", "tests", "win/sound/output.rs"),
                ("win/sound", "output_tests", "win/sound/output_tests.rs"),
                ("win/workspace/export", "tests", "win/workspace/export/tests.rs"),
                ("win/accessibility", "export_tests", "win/accessibility/export_tests.rs"),
                ("win/accessibility", "owner_metrics_tests", "win/accessibility/owner_metrics_tests.rs"),
                ("win/accessibility", "piano_edit_tests", "win/accessibility/piano_edit_tests.rs"),
                ("win/accessibility", "shortcut_confirmation_tests", "win/accessibility/shortcut_confirmation_tests.rs"),
                ("win/accessibility", "source_archive_tests", "win/accessibility/source_archive_tests.rs"),
                ("win/accessibility/source_archive_tests", "material_tests", "win/accessibility/source_archive/material_tests.rs"),
                ("win/accessibility/source_archive_tests", "stream_tests", "win/accessibility/source_archive/stream_tests.rs"),
                ("win/accessibility", "export_replace_tests", "win/accessibility/export_replace_tests.rs"),
                ("export_plan/replace", "tests", "export_plan/replace/tests.rs"),
                ("win/game/acapella/window_close", "tests", "win/game/acapella/window_close.rs"),
                ("win/versions", "tests", "win/versions/tests.rs"),
                ("win/rehearsal", "lifetime_tests", "win/rehearsal/lifetime_tests.rs"),
                ("midi_in", "tests", "midi_in.rs"),
                ("win/calibrate", "lifetime_tests", "win/calibrate/lifetime_tests.rs"),
                ("win/accessibility/scene/catalog_scene", "restore_tests", "win/accessibility/catalog_restore_tests.rs"),
                ("win/catalog", "lifetime_tests", "win/catalog/lifetime_tests.rs"),
                ("win/catalog/material", "lifetime_tests", "win/catalog/material_lifetime_tests.rs"),
                ("runtime", "shutdown_tests", "runtime/shutdown_tests.rs"),
                ("win/source/audition/owner", "tests", "win/source/audition/owner_tests.rs"),
                ("win/source/lifecycle", "tests", "win/source/lifecycle_tests.rs"),
                ("win/playlist", "ownership_tests", "win/playlist/ownership_tests.rs"),
                ("win/playlist", "native_tests", "win/playlist/native_tests.rs"),
                ("win/shortcuts/navigation", "tests", "win/shortcuts/navigation/tests.rs")):
            prefix = module.replace("/", "::") + "::" + tests + "::"
            source = ROOT / "rust/crates/neon/src" / filename
            selected = [(name, ignored) for name, ignored in CASES if name.startswith(prefix) and "::" not in name[len(prefix):]]
            functions = re.findall(r"#\[test\]((?:\s*#\[[^\]]*\])*)\s*fn\s+(\w+)\s*\(",
                                   source.read_text("utf-8"))
            self.assertTrue(functions, "no owner tests discovered: " + module)
            expected = [(prefix + name, bool(re.search(r"#\[ignore(?:\s*=|\])", attributes)))
                        for attributes, name in functions
                        if "#[cfg(unix)]" not in attributes]
            self.assertEqual(selected, expected)

    def test_detached_reader_requires_every_exact_case_and_original_bytes(self):
        # Deliberately synthetic small files exercise the refusal reader only.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "bin").mkdir()
            proof = dict(schema=SCHEMA, commit="a"*40, tree="b"*40, sources=[{"synthetic": True}],
                         completed=True, passed=True, errors=[], platform="Windows-test-control",
                         physical_input=False, physical_sound=False, owner_acceptance=False,
                         full_tz_accepted=False, binaries=[], tests=[])
            for name in ("pianino-neon-lifetimes.exe", "pianino-profile.exe"):
                raw = b"MZ synthetic negative-control bytes"
                (root / "bin" / name).write_bytes(raw)
                proof["binaries"].append(dict(file="bin/"+name, bytes=len(raw), sha256=digest(raw)))
            for index, (name, ignored) in enumerate(CASES):
                raw = (f"running 1 test\ntest {name} ... ok\n"
                       "test result: ok. 1 passed; 0 failed; 0 ignored; 16 filtered out; finished in 0.01s\n").encode()
                path = f"case-{index+1:02d}.log"
                (root / path).write_bytes(raw)
                proof["tests"].append(dict(name=name, ignored_selected=ignored, passed=True, pid=100+index,
                    seconds=.01, file=path, bytes=len(raw), sha256=digest(raw), exit_code=0))
            def read(value):
                (root / "readback.json").write_text(json.dumps(value))
                return verify(root, "a"*40)
            with patch("c6_native_lifetimes.source_binding", return_value=proof["sources"]), \
                    patch("c6_native_lifetimes.subprocess.check_output", return_value="b"*40+"\n"):
                self.assertEqual(read(proof)["native_cases"], len(CASES))
                for key, value in (("passed", False), ("full_tz_accepted", True), ("platform", "Linux"),
                        ("tests", proof["tests"][:-1]), ("sources", [])):
                    with self.subTest(report=key), self.assertRaises(ValueError):
                        read(dict(proof, **{key: value}))
                for key, value in (("passed", False), ("exit_code", False), ("name", "other-case"),
                        ("ignored_selected", False), ("seconds", 121), ("seconds", float("nan")),
                        ("sha256", "0"*64), ("file", "../case-01.log"), ("termination", {})):
                    changed = deepcopy(proof)
                    changed["tests"][0][key] = value
                    with self.subTest(case=key), self.assertRaises(ValueError):
                        read(changed)
                path = root / proof["tests"][0]["file"]
                path.write_bytes(path.read_bytes().replace(b"running 1 test", b"running 0 tests"))
                changed = deepcopy(proof)
                changed["tests"][0].update(bytes=path.stat().st_size, sha256=digest(path.read_bytes()))
                with self.assertRaisesRegex(ValueError, "exactly one test"):
                    read(changed)


if __name__ == "__main__":
    unittest.main()
