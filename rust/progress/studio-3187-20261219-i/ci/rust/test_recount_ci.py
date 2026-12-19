"""Offline receipt regression against H's retained raw metadata/logs."""
from copy import deepcopy
import json
from pathlib import Path
import unittest

import recount_ci as subject

H = Path(__file__).resolve().parent.parent / "h-ci"
COMMIT = "693e3546c1402e1c928e2e0689640e0c4c1b086a"
RUN = 50511905256


class Recount(unittest.TestCase):
    def args(self):
        return subject.arguments([str(H), "--run", str(RUN), "--commit", COMMIT, "--block", "H"])

    def test_exact_h_profiles_and_exclusions_are_unchanged(self):
        old = json.loads((H / "rust-ci-recount.json").read_bytes())
        new = subject.recount(self.args())
        self.assertEqual(new["workspace_profiles"], old["workspace_profiles"])
        self.assertEqual(new["excluded_nonworkspace_summaries"], old["excluded_nonworkspace_summaries"])
        self.assertEqual(len(new["excluded_nonworkspace_summaries"]["linux"]), 10)
        self.assertEqual(len(new["excluded_nonworkspace_summaries"]["windows"]), 15)

    def test_metadata_must_bind_commit_run_attempt_repository_and_all_jobs(self):
        run, jobs = subject.read_metadata(H)
        for key, value in (("head_sha", "0" * 40), ("id", RUN + 1),
                           ("run_attempt", 2), ("status", "in_progress"),
                           ("conclusion", "failure")):
            changed = dict(run, **{key: value})
            with self.subTest(key=key), self.assertRaises(ValueError):
                subject.validate_metadata(changed, jobs, self.args())
        for key, value in (("head_sha", "0" * 40), ("run_id", RUN + 1), ("run_attempt", 2)):
            changed = deepcopy(jobs)
            changed["jobs"][0][key] = value
            with self.subTest(job_key=key), self.assertRaises(ValueError):
                subject.validate_metadata(run, changed, self.args())
        changed = deepcopy(jobs)
        changed["total_count"] += 1
        with self.assertRaises(ValueError):
            subject.validate_metadata(run, changed, self.args())
        changed = deepcopy(run)
        changed["repository"]["full_name"] = "other/repository"
        with self.assertRaises(ValueError):
            subject.validate_metadata(changed, jobs, self.args())

    def test_missing_or_duplicated_workspace_section_is_rejected(self):
        raw = (H / "rust-linux.log").read_bytes()
        with self.assertRaises(ValueError):
            subject.profile_sections(raw.replace(b"matrix-debug.csv", b"removed-debug.csv"), "linux")
        with self.assertRaises(ValueError):
            subject.profile_sections(raw + b"\n" + raw, "linux")

    def test_filtered_workspace_results_cannot_be_counted_as_full_suite(self):
        raw = (H / "rust-linux.log").read_bytes()
        changed = raw.replace(b"0 measured; 0 filtered out;", b"0 measured; 1 filtered out;", 1)
        self.assertNotEqual(changed, raw)
        with self.assertRaises(ValueError):
            subject.profile_sections(changed, "linux")


if __name__ == "__main__":
    unittest.main()
