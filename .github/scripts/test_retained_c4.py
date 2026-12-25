"""Refusal controls for actual artifact/source boundaries of retained C4."""
import ast
import copy
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from types import SimpleNamespace
import zipfile

import retained_c4 as retained
import portable_resources_retained as resources


def pin():
    return dict(schema="pianino.retained-c4.inputs.v1", binding_state="bound",
                repository=retained.REPO, source_commit="1" * 40, source_tree="2" * 40,
                producer=dict(run_id=123, run_attempt=1, workflow_path=".github/workflows/pianino-rust3187-reference.yml",
                              native_job_id=456, artifact_id=789, artifact_name="windows-piano-proof-123-1",
                              artifact_bytes=100, artifact_sha256="3" * 64),
                portable=dict(bytes=50, sha256="4" * 64, exe_sha256="5" * 64, inventory_sha256="6" * 64))


def producer(value, proof="7" * 40):
    p = value["producer"]
    return dict(schema="pianino.retained-c4.producer.v1", repository=retained.REPO, proof_commit=proof,
                run=dict(id=p["run_id"], run_attempt=p["run_attempt"], head_sha=value["source_commit"],
                         tree_id=value["source_tree"], path=p["workflow_path"], status="completed", conclusion="success",
                         repository=retained.REPO, head_repository=retained.REPO),
                jobs=[dict(id=p["native_job_id"], name="verify", status="completed", conclusion="success"),
                      dict(id=457, name="soak", status="completed", conclusion="skipped")],
                artifact=dict(id=p["artifact_id"], name=p["artifact_name"], size_in_bytes=p["artifact_bytes"],
                              digest="sha256:" + p["artifact_sha256"], expired=False,
                              workflow_run=dict(id=p["run_id"], head_sha=value["source_commit"])))


class PinsAndProducer(unittest.TestCase):
    def test_unbound_refuses_before_any_artifact_or_process(self):
        with patch.object(retained, "portable_bytes", side_effect=AssertionError("artifact access")), \
             patch.object(retained.subprocess, "Popen", side_effect=AssertionError("process start")):
            with self.assertRaisesRegex(ValueError, "UNBOUND"):
                retained.pins(dict(binding_state="unbound"))

    def test_exact_success_with_explicit_skipped_dependencies_is_admitted(self):
        p = retained.pins(pin())
        self.assertEqual(retained.producer(producer(p), p, "7" * 40), 456)

    def test_each_external_identity_field_is_required(self):
        for field in ("source_commit", "source_tree"):
            p = pin()
            p[field] = "0" * 40
            with self.subTest(field=field), self.assertRaises(ValueError):
                retained.pins(p)
        for field in ("run_id", "run_attempt", "artifact_id", "native_job_id", "artifact_bytes"):
            p = pin()
            p["producer"][field] = True
            with self.subTest(field=field), self.assertRaises(ValueError):
                retained.pins(p)
        p = pin()
        p["producer"]["artifact_name"] = "latest"
        with self.assertRaises(ValueError):
            retained.pins(p)

    def test_producer_refuses_wrong_run_attempt_source_tree_or_workflow(self):
        p = pin()
        for key, value in (("id", 124), ("run_attempt", 2), ("head_sha", "8" * 40),
                           ("tree_id", "8" * 40), ("path", ".github/workflows/other.yml"),
                           ("status", "in_progress"), ("conclusion", "failure"),
                           ("head_repository", "another/repository")):
            api = producer(p)
            api["run"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                retained.producer(api, p, "7" * 40)

    def test_producer_refuses_failed_or_duplicate_native_jobs(self):
        p = pin()
        variants = []
        api = producer(p)
        api["jobs"][0]["conclusion"] = "skipped"
        variants.append(api)
        api = producer(p)
        api["jobs"][1]["conclusion"] = "failure"
        variants.append(api)
        api = producer(p)
        api["jobs"].append(copy.deepcopy(api["jobs"][0]))
        variants.append(api)
        for api in variants:
            with self.subTest(api=api["jobs"]), self.assertRaises(ValueError):
                retained.producer(api, p, "7" * 40)

    def test_expired_rebound_or_wrong_digest_artifact_is_refused(self):
        p = pin()
        for key, value in (("id", 790), ("expired", True), ("size_in_bytes", 101),
                           ("digest", "sha256:" + "9" * 64),
                           ("workflow_run", dict(id=124, head_sha=p["source_commit"]))):
            api = producer(p)
            api["artifact"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                retained.producer(api, p, "7" * 40)


class ArtifactAndPayload(unittest.TestCase):
    def artifact(self, root, entries):
        path = root / "source.zip"
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as stream:
            for name, data in entries:
                stream.writestr(name, data)
        p = pin()
        p["producer"]["artifact_bytes"] = path.stat().st_size
        p["producer"]["artifact_sha256"] = retained.digest(path.read_bytes())
        p["portable"]["bytes"] = 8
        p["portable"]["sha256"] = retained.digest(b"portable")
        return path, p

    def test_extracts_only_the_exact_original_inner_zip(self):
        with tempfile.TemporaryDirectory() as directory:
            path, p = self.artifact(Path(directory), [(retained.PACKAGE, b"portable"), ("proof/result.json", b"{}")])
            self.assertEqual(retained.portable_bytes(path, p), b"portable")

    def test_wrong_outer_or_inner_bytes_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            path, p = self.artifact(Path(directory), [(retained.PACKAGE, b"portable")])
            for group in ("producer", "portable"):
                changed = copy.deepcopy(p)
                changed[group]["artifact_sha256" if group == "producer" else "sha256"] = "a" * 64
                with self.subTest(group=group), self.assertRaises(ValueError):
                    retained.portable_bytes(path, changed)

    def test_unsafe_extra_member_and_duplicate_case_are_refused(self):
        for name in ("../escape", "/absolute", "proof/../escape", "proof\\escape", retained.PACKAGE.upper()):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                path, p = self.artifact(Path(directory), [(retained.PACKAGE, b"portable"), (name, b"x")])
                with self.assertRaises(ValueError):
                    retained.portable_bytes(path, p)

    def test_crc_refusal_is_not_replaced_by_matching_outer_hash(self):
        with tempfile.TemporaryDirectory() as directory:
            path, p = self.artifact(Path(directory), [(retained.PACKAGE, b"portable")])
            data = bytearray(path.read_bytes())
            index = data.index(b"portable")
            data[index] ^= 1
            path.write_bytes(data)
            p["producer"]["artifact_sha256"] = retained.digest(data)
            with self.assertRaisesRegex(ValueError, "CRC"):
                retained.portable_bytes(path, p)

    def test_payload_inventory_rejects_modified_missing_and_extra_files(self):
        files = {"Pianino_Studio.exe": b"owned-exe", "fonts/font.ttf": b"owned-font"}
        for mutation in ("changed", "missing", "extra"):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / "fonts").mkdir()
                for name, data in files.items():
                    (root / name).write_bytes(data)
                self.assertEqual(retained.inventory(root, files), retained.expected_inventory(files))
                if mutation == "changed":
                    (root / "Pianino_Studio.exe").write_bytes(b"changed")
                elif mutation == "missing":
                    (root / "fonts/font.ttf").unlink()
                else:
                    (root / "extra.dll").write_bytes(b"extra")
                with self.assertRaises(ValueError):
                    retained.inventory(root, files)


class GitBinding(unittest.TestCase):
    def git(self, root, *args):
        return subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True).stdout.decode().strip()

    def fixture(self, root, extra_files=()):
        self.git(root, "init", "-q")
        for name in (*retained.CI_FILES, *retained.SOURCE_FILES, *extra_files):
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("import json\nNATIVE_LIMIT = 1\n\ndef source_binding(commit):\n    return commit\n\n"
                            "def verify(value):\n    assert value == NATIVE_LIMIT\n"
                            if name == retained.HOME_OBSERVATION_READER else "source:" + name + "\n")
        (root / ".gitignore").write_text("__pycache__/\n")
        self.commit(root, "product")
        p = pin()
        p["source_commit"] = self.git(root, "rev-parse", "HEAD")
        p["source_tree"] = self.git(root, "rev-parse", "HEAD^{tree}")
        (root / retained.PIN_FILE).write_text("actual final pinned producer\n")
        self.commit(root, "pin only")
        return p, self.git(root, "rev-parse", "HEAD")

    def commit(self, root, message):
        self.git(root, "add", ".")
        self.git(root, "-c", "user.name=Pianino fixture", "-c", "user.email=fixture@example.invalid",
                 "commit", "-qm", message)

    def test_only_post_m0_pin_change_is_allowed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            p, proof = self.fixture(root)
            result = retained.source_binding(root, proof, p)
            self.assertEqual(result["source_commit"], p["source_commit"])
            self.assertEqual(len(result["proof_files"]), len(retained.CI_FILES))
            (root / retained.SOURCE_FILES[0]).write_text("changed workload\n")
            self.commit(root, "forbidden helper change")
            with self.assertRaisesRegex(ValueError, "only the final input pin"):
                retained.source_binding(root, self.git(root, "rev-parse", "HEAD"), p)

    def test_uncommitted_and_ignored_import_shadow_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            p, proof = self.fixture(root)
            shadow = root / ".github/scripts/__pycache__"
            shadow.mkdir()
            (shadow / "rogue.pyc").write_bytes(b"untracked import")
            with self.assertRaisesRegex(ValueError, "Ignored untracked"):
                retained.source_binding(root, proof, p)
            (shadow / "rogue.pyc").unlink()
            shadow.rmdir()
            (root / retained.SOURCE_FILES[0]).write_text("dirty workload\n")
            with self.assertRaisesRegex(ValueError, "Dirty tracked"):
                retained.source_binding(root, proof, p)

    def test_wrong_proof_head_and_source_tree_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            p, proof = self.fixture(root)
            with self.assertRaisesRegex(ValueError, "Proof HEAD"):
                retained.source_binding(root, "9" * 40, p)
            p["source_tree"] = "a" * 40
            with self.assertRaisesRegex(ValueError, "source tree"):
                retained.source_binding(root, proof, p)


class HomeObservationAmendment(unittest.TestCase):
    git = GitBinding.git
    commit = GitBinding.commit

    def fixture(self, root):
        p, _ = GitBinding.fixture(self, root, retained.HOME_OBSERVATION_FILES)
        (root / retained.PIN_FILE).write_text(json.dumps(p, indent=2) + "\n")
        self.commit(root, "actual failed pin-only proof")
        failed = self.git(root, "rev-parse", "HEAD")
        for name in retained.HOME_OBSERVATION_FILES:
            path = root / name
            path.write_text(path.read_text().replace("    return commit\n", "    return ('bound', commit)\n")
                            if name == retained.HOME_OBSERVATION_READER
                            else path.read_text() + "bounded Home-observation amendment\n")
        self.commit(root, "explicit bounded harness successor")
        return p, failed, self.git(root, "rev-parse", "HEAD")

    def admission(self, root, p, failed, proof):
        with patch.object(retained, "HOME_OBSERVATION_SOURCE", p["source_commit"]), \
             patch.object(retained, "HOME_OBSERVATION_TREE", p["source_tree"]), \
             patch.object(retained, "HOME_OBSERVATION_FAILED_PROOF", failed):
            return retained.source_binding(root, proof, p)

    def test_explicit_successor_records_failure_and_every_old_and_new_harness_blob(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            p, failed, proof = self.fixture(root)
            result = self.admission(root, p, failed, proof)
            self.assertEqual(result["source_contract"], "pianino.retained-c4.home-observation.v2")
            amendment = result["amendment"]
            self.assertEqual(amendment["failed_proof_commit"], failed)
            self.assertEqual(amendment["failed_run_id"], 51853010079)
            self.assertEqual(amendment["failed_run_conclusion"], "failure")
            self.assertTrue(amendment["original_failure_preserved"])
            self.assertTrue(amendment["independent_native_assertions_unchanged"])
            self.assertEqual(amendment["reader_provenance"], dict(
                path=retained.HOME_OBSERVATION_READER, allowed_function="source_binding",
                ast_outside_function_identical=True))
            self.assertEqual(amendment["literal_input_pin_sha256"],
                             retained.digest((root / retained.PIN_FILE).read_bytes()))
            self.assertEqual({row["path"] for row in amendment["harness_changes"]},
                             set(retained.HOME_OBSERVATION_FILES))
            for row in amendment["harness_changes"]:
                for field, commit in (("previous", failed), ("current", proof)):
                    expected = retained.git(root, "show", commit + ":" + row["path"])
                    self.assertEqual(row[field]["bytes"], len(expected))
                    self.assertEqual(row[field]["sha256"], retained.digest(expected))
                    self.assertEqual(row[field]["git_blob"],
                                     self.git(root, "rev-parse", commit + ":" + row["path"]))
            self.assertEqual(len(result["frozen_helpers"]), len(retained.SOURCE_FILES))

    def test_wrong_product_source_is_refused_even_with_the_declared_file_set(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            p, failed, proof = self.fixture(root)
            with patch.object(retained, "HOME_OBSERVATION_SOURCE", "a" * 40), \
                 patch.object(retained, "HOME_OBSERVATION_TREE", p["source_tree"]), \
                 patch.object(retained, "HOME_OBSERVATION_FAILED_PROOF", failed), \
                 self.assertRaisesRegex(ValueError, "another product source"):
                retained.source_binding(root, proof, p)

    def test_successor_must_descend_from_the_exact_failed_proof(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            p, failed, proof = self.fixture(root)
            files = {name: (root / name).read_bytes()
                     for name in (retained.PIN_FILE, *retained.HOME_OBSERVATION_FILES)}
            self.git(root, "reset", "--hard", p["source_commit"])
            for name, raw in files.items():
                (root / name).write_bytes(raw)
            self.commit(root, "same tree but unrelated to failed proof")
            unrelated = self.git(root, "rev-parse", "HEAD")
            with self.assertRaises(subprocess.CalledProcessError):
                self.admission(root, p, failed, unrelated)

    def test_literal_pin_reformat_or_producer_or_portable_drift_is_refused(self):
        for drift in ("format", "producer", "portable"):
            with self.subTest(drift=drift), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                p, failed, _ = self.fixture(root)
                changed = copy.deepcopy(p)
                if drift == "producer":
                    changed["producer"]["run_id"] += 1
                elif drift == "portable":
                    changed["portable"]["sha256"] = "c" * 64
                path = root / retained.PIN_FILE
                path.write_text(json.dumps(changed, sort_keys=True) + "\n")
                self.commit(root, "forbidden pin drift")
                with self.assertRaisesRegex(ValueError, "literal input pin"):
                    self.admission(root, changed, failed, self.git(root, "rev-parse", "HEAD"))

    def test_runtime_independent_reader_workflow_and_resource_changes_are_refused(self):
        forbidden = (
            "rust/crates/neon/src/win/main.rs",
            "rust/baseline/tools/attempt_review_receipt.py",
            ".github/workflows/pianino-assist-owner-retained.yml",
            ".github/scripts/assist_owner_retained.py",
            "rust/baseline/tools/diagnostic_cycle_receipt.py",
            ".github/scripts/portable_resources_retained.py",
        )
        for name in forbidden:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                p, failed, _ = self.fixture(root)
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("forbidden drift\n")
                self.commit(root, "forbidden runtime reader workflow or resource drift")
                with self.assertRaisesRegex(ValueError, "exact Home-observation amendment files"):
                    self.admission(root, p, failed, self.git(root, "rev-parse", "HEAD"))

    def test_reader_native_assertion_constant_import_or_signature_changes_are_refused(self):
        changes = (
            ("assert value == NATIVE_LIMIT", "assert value <= NATIVE_LIMIT"),
            ("NATIVE_LIMIT = 1", "NATIVE_LIMIT = 2"),
            ("import json", "import json\nimport os"),
            ("def source_binding(commit):", "def source_binding(commit, override=False):"),
            ("def verify(value):", "def extra():\n    return True\n\ndef verify(value):"),
        )
        for before, after in changes:
            with self.subTest(change=before), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                p, failed, _ = self.fixture(root)
                path = root / retained.HOME_OBSERVATION_READER
                path.write_text(path.read_text().replace(before, after))
                self.commit(root, "forbidden reader change outside provenance body")
                with self.assertRaisesRegex(ValueError, "reader changed outside source_binding"):
                    self.admission(root, p, failed, self.git(root, "rev-parse", "HEAD"))

    def test_actual_reader_provenance_binds_three_harness_rows_to_real_git_head(self):
        # Execute the actual source_binding function against a real temporary
        # Git history. Its importlib path loads the real retained module; no
        # load_binding mock or source-check bypass is used.
        reader_path = retained.ROOT / retained.HOME_OBSERVATION_READER
        actual_source = reader_path.read_text(encoding="utf-8")
        actual_tree = ast.parse(actual_source)
        function = next(node for node in actual_tree.body
                        if isinstance(node, ast.FunctionDef) and node.name == "source_binding")
        function_source = ast.get_source_segment(actual_source, function)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            p, failed, _ = self.fixture(root)
            path = root / retained.HOME_OBSERVATION_READER
            fixture_source = path.read_text()
            fixture_function = next(node for node in ast.parse(fixture_source).body
                                    if isinstance(node, ast.FunctionDef) and node.name == "source_binding")
            lines = fixture_source.splitlines(keepends=True)
            path.write_text("".join(lines[:fixture_function.lineno-1]) + function_source + "\n"
                            + "".join(lines[fixture_function.end_lineno:]))
            helper = Path(retained.__file__).read_text(encoding="utf-8")
            for name, old, new in (
                ("HOME_OBSERVATION_SOURCE", retained.HOME_OBSERVATION_SOURCE, p["source_commit"]),
                ("HOME_OBSERVATION_TREE", retained.HOME_OBSERVATION_TREE, p["source_tree"]),
                ("HOME_OBSERVATION_FAILED_PROOF", retained.HOME_OBSERVATION_FAILED_PROOF, failed),
            ):
                helper = helper.replace(name + ' = "' + old + '"', name + ' = "' + new + '"')
            (root / ".github/scripts/retained_c4.py").write_text(helper)
            self.commit(root, "actual bounded provenance implementation")
            proof = self.git(root, "rev-parse", "HEAD")
            harness = ("rust/baseline/tools/assist_owner_window.py", retained.HOME_OBSERVATION_READER,
                       "rust/baseline/tools/test_assist_owner_receipt.py")
            names = (*harness, retained.SOURCE_FILES[0])
            namespace = dict(ROOT=root, sources=lambda: names, require=retained.need,
                             digest=retained.digest, subprocess=subprocess, re=retained.re)
            exec(compile(ast.Module(body=[function], type_ignores=[]), str(reader_path), "exec"), namespace)
            rows = namespace["source_binding"](p["source_commit"])
            self.assertEqual(len(rows), len(names))
            for row in rows[:3]:
                self.assertEqual(row["proof_commit"], proof)
                self.assertEqual(row["product_commit"], p["source_commit"])
                self.assertEqual(row["sha256"], retained.digest((root / row["file"]).read_bytes()))
                self.assertEqual(row["product_sha256"], retained.digest(
                    retained.git(root, "show", p["source_commit"] + ":" + row["file"])))
            self.assertEqual(set(rows[3]), {"file", "bytes", "sha256"})
            # The unchanged product-only route preserves its original rows.
            self.git(root, "reset", "--hard", p["source_commit"])
            self.assertTrue(all(set(row) == {"file", "bytes", "sha256"}
                                for row in namespace["source_binding"](p["source_commit"])))

    def test_partial_amendment_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            p, failed, _ = self.fixture(root)
            name = retained.HOME_OBSERVATION_FILES[-1]
            (root / name).write_bytes(retained.git(root, "show", p["source_commit"] + ":" + name))
            self.commit(root, "missing declared harness change")
            with self.assertRaisesRegex(ValueError, "exact Home-observation amendment files"):
                self.admission(root, p, failed, self.git(root, "rev-parse", "HEAD"))

    def test_original_pin_only_result_keeps_its_original_contract(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            p, failed, _ = self.fixture(root)
            self.git(root, "reset", "--hard", failed)
            result = retained.source_binding(root, failed, p)
            self.assertNotIn("amendment", result)
            self.assertNotIn("source_contract", result)


class OriginalReaderBoundary(unittest.TestCase):
    def test_completed_failure_calls_original_strict_reader_and_stays_failed(self):
        calls = []
        def verify(*args, **kwargs):
            calls.append(kwargs)
            if kwargs.get("diagnose"):
                return dict(passed=False)
            raise ValueError("recomputed settled resource limit failed")
        diagnostic, strict, refusal = resources.original_readers(SimpleNamespace(verify=verify), (), False)
        self.assertFalse(diagnostic["passed"])
        self.assertIsNone(strict)
        self.assertEqual(refusal, "recomputed settled resource limit failed")
        self.assertEqual(calls, [dict(steady=False, diagnose=True), dict(steady=False)])

    def test_unexpected_reader_failure_is_not_a_completed_resource_refusal(self):
        def verify(*args, **kwargs):
            if kwargs.get("diagnose"):
                return dict(passed=False)
            raise ValueError("wrong owner or close action")
        with self.assertRaisesRegex(ValueError, "Unexpected original strict"):
            resources.original_readers(SimpleNamespace(verify=verify), (), True)

    def test_disagreement_cannot_become_success(self):
        reader = SimpleNamespace(verify=lambda *args, **kwargs: dict(passed=False))
        with self.assertRaisesRegex(ValueError, "readers disagree"):
            resources.original_readers(reader, (), False)

    def test_original_success_is_retained_without_new_thresholds(self):
        reader = SimpleNamespace(verify=lambda *args, **kwargs: dict(passed=True, cycles=1000))
        diagnosis, strict, refusal = resources.original_readers(reader, (), True)
        self.assertEqual(diagnosis, strict)
        self.assertIsNone(refusal)


if __name__ == "__main__":
    unittest.main()
