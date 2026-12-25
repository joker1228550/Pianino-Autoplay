"""Detached reader controls; no executable is launched and no network is used."""
import copy
import io
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

import delivery


def helper_fixture():
    expected = copy.deepcopy(delivery.pins()["helper_tests"])
    raw = ("running 60 tests\n" + "\n".join(f"test {name} ... {status}" for name, status in expected["statuses"].items())
           + "\ntest result: ok. 59 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.1s\n").encode()
    expected.update(bytes=len(raw), sha256=delivery.digest(raw))
    return raw, expected


def api():
    pin = delivery.pins()
    names = {"prepare": [], "delivery": [], "windows": [
        dict(name="Execute all 13 original native startup recovery trials on A and B", status="completed", conclusion="success"),
        dict(name="Read back original native evidence and unchanged inputs on Windows", status="completed", conclusion="failure")]}
    return dict(schema="pianino.t23-delivery.producer.v1", reader_commit="e" * 40, repository=pin["repository"],
                run=dict(id=pin["original_run"], run_attempt=1, head_sha=delivery.BASE, tree_id=delivery.TREE,
                         path=pin["original_workflow"], status="completed", conclusion="failure",
                         repository=pin["repository"], head_repository=pin["repository"]),
                jobs=[dict(id=row["id"], name=name, status="completed", conclusion=row["conclusion"], steps=names[name])
                      for name, row in pin["jobs"].items()], artifacts=pin["artifacts"])


class HelperManifest(unittest.TestCase):
    def test_exact_59_pass_and_one_named_child_ignored_are_separate(self):
        raw, expected = helper_fixture()
        result = delivery.helper_tests(raw, expected)
        self.assertEqual((result["passed"], result["ignored"]), (59, 1))
        self.assertFalse(result["child_ignored_counted_as_pass"])
        self.assertTrue(result["required_parent_passed"])
        self.assertFalse(result["separate_child_stdout_retained"])

    def test_wrong_zero_or_filtered_summary_refused_even_with_rebound_raw_hash(self):
        raw, expected = helper_fixture()
        for before, after in ((b"59 passed", b"0 passed"), (b"1 ignored", b"0 ignored"),
                              (b"1 ignored", b"2 ignored"), (b"0 filtered", b"1 filtered"),
                              (b"0 failed", b"1 failed")):
            changed = raw.replace(before, after)
            pin = dict(expected, bytes=len(changed), sha256=delivery.digest(changed))
            with self.subTest(after=after), self.assertRaises(ValueError): delivery.helper_tests(changed, pin)

    def test_other_ignored_test_is_never_accepted(self):
        raw, expected = helper_fixture()
        changed = raw.replace(b"test selector::tests::child ... ignored", b"test foreign::child ... ignored")
        pin = dict(expected, bytes=len(changed), sha256=delivery.digest(changed))
        with self.assertRaisesRegex(ValueError, "names/statuses"): delivery.helper_tests(changed, pin)

    def test_parent_missing_skipped_or_failed_refused(self):
        raw, expected = helper_fixture()
        parent = f"test {delivery.PARENT} ... ok".encode()
        for replacement in (b"", parent.replace(b"ok", b"ignored"), parent.replace(b"ok", b"FAILED")):
            changed = raw.replace(parent, replacement)
            pin = dict(expected, bytes=len(changed), sha256=delivery.digest(changed))
            with self.subTest(replacement=replacement), self.assertRaises(ValueError): delivery.helper_tests(changed, pin)

    def test_duplicate_or_missing_rows_and_summaries_refused(self):
        raw, expected = helper_fixture()
        child = b"test selector::tests::child ... ignored\n"
        for changed in (raw + child, raw.replace(child, b""), raw + raw, b"compiler crash\n"):
            pin = dict(expected, bytes=len(changed), sha256=delivery.digest(changed))
            with self.assertRaises(ValueError): delivery.helper_tests(changed, pin)

    def test_native_helper_log_is_pinned_in_addition_to_semantic_rows(self):
        raw, expected = helper_fixture()
        with self.assertRaisesRegex(ValueError, "log bytes"):
            delivery.helper_tests(raw + b"unexpected extra stdout\n", expected)


class EnvelopeControls(unittest.TestCase):
    def test_original_failure_and_delivery_skip_are_preserved(self):
        value = delivery.producer(api(), delivery.pins(), "e" * 40)
        self.assertEqual(value["run"]["conclusion"], "failure")
        self.assertEqual(next(j for j in value["jobs"] if j["name"] == "delivery")["conclusion"], "skipped")

    def test_wrong_run_attempt_commit_tree_or_outcome_refused(self):
        for key, value in (("id", 1), ("run_attempt", 2), ("head_sha", "0" * 40),
                           ("tree_id", "0" * 40), ("conclusion", "success"), ("run_attempt", True)):
            changed = api(); changed["run"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): delivery.producer(changed, delivery.pins(), "e" * 40)

    def test_actual_native_failure_or_unrelated_failure_is_not_rescued(self):
        for mode in ("native-failed", "native-pending", "other-failed", "missing-native", "missing-failure"):
            changed = api(); windows = next(j for j in changed["jobs"] if j["name"] == "windows")
            if mode == "native-failed": windows["steps"][0]["conclusion"] = "failure"
            elif mode == "native-pending": windows["steps"][0]["status"] = "in_progress"
            elif mode == "other-failed": windows["steps"][1]["name"] = "Compile helper"
            elif mode == "missing-native": windows["steps"].pop(0)
            else: windows["steps"][1]["conclusion"] = "success"
            with self.subTest(mode=mode), self.assertRaises(ValueError): delivery.producer(changed, delivery.pins(), "e" * 40)

    def test_missing_or_duplicate_jobs_and_changed_artifacts_refused(self):
        for mode in ("missing", "duplicate", "artifact"):
            changed = api()
            if mode == "missing": changed["jobs"].pop()
            elif mode == "duplicate": changed["jobs"][1] = copy.deepcopy(changed["jobs"][0])
            else: changed["artifacts"]["native"]["digest"] = "sha256:" + "0" * 64
            with self.subTest(mode=mode), self.assertRaises(ValueError): delivery.producer(changed, delivery.pins(), "e" * 40)

    def test_duplicate_json_and_nonfinite_numbers_refused(self):
        for raw in (b'{"a":1,"a":2}', b'{"a":NaN}'):
            with self.assertRaises(ValueError): delivery.parse(raw)

    def test_bounded_zip_refuses_wrong_sha_and_unsafe_names(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for index, name in enumerate(("safe.txt", "../escape.txt", "C:/escape.txt")):
                stream = io.BytesIO()
                with zipfile.ZipFile(stream, "w") as archive: archive.writestr(name, b"bounded")
                raw = stream.getvalue(); path = root / (str(index) + ".zip"); path.write_bytes(raw)
                expected = dict(size_in_bytes=len(raw), digest="sha256:" + delivery.digest(raw))
                if index == 0:
                    self.assertEqual(len(delivery.extract(path, expected, root / "valid")["files"]), 1)
                    expected["digest"] = "sha256:" + "0" * 64
                with self.assertRaises(ValueError): delivery.extract(path, expected, root / str(index))


if __name__ == "__main__":
    unittest.main()
