"""Bounded offline negative controls; no Windows process or music corpus is used."""
import ast
import copy
import io
import json
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest
import warnings
import zipfile

import portable_lessons_retained as proof


def pin_fixture():
    value = json.loads(r'''{
  "schema": "pianino.retained-lessons.inputs.v2",
  "repository": "joker1228550/Pianino-Autoplay",
  "source_commit": "934dd23f07d90e4fc9f4ef4d8bef770670bcd4bb",
  "source_tree": "1dd6ca17f6eb93c059d4810620bd1ccaebe52058",
  "producer": {
    "run_id": 51764298577,
    "run_attempt": 1,
    "workflow_path": ".github/workflows/pianino-rust3187-reference.yml",
    "artifact_id": 17841756583,
    "artifact_name": "windows-piano-proof-51764298577-1",
    "artifact_bytes": 85060400,
    "artifact_sha256": "e782a0c3b23ad5e2bbeadfaeb54c4a739445d4f3adec9a9c23fbcaab856169e8",
    "native_job_id": 160026491574
  },
  "portable": {
    "bytes": 30327625,
    "sha256": "1baa7dd8f472fd32f730af6331d4c7cf462b18be2e6f8669edac21dac33a3ff2",
    "exe_sha256": "b1abdcf1ea58e19223b2ec21e6827ac62be6830cd35444c0789cf5e1345a26d4",
    "inventory_sha256": "e983ea95ab6deb8efc9b76fa0137a7e562f07a2ef74343bdf7d108b750de1302"
  },
  "binding_state": "bound"
}''')
    value["producer"].update(native_job_id=123, artifact_id=1234, artifact_bytes=10, artifact_sha256="a" * 64)
    value["portable"].update(bytes=10, sha256="b" * 64, exe_sha256="c" * 64, inventory_sha256="d" * 64)
    return value


def producer_fixture(pin):
    p = pin["producer"]
    return dict(schema="pianino.retained-lessons.producer.v1", repository=proof.REPO, proof_commit="e" * 40,
                run=dict(id=p["run_id"], run_attempt=p["run_attempt"], head_sha=pin["source_commit"], tree_id=pin["source_tree"],
                         path=p["workflow_path"], status="completed", conclusion="success",
                         repository=proof.REPO, head_repository=proof.REPO),
                jobs=[dict(id=123, name="verify", status="completed", conclusion="success")],
                artifact=dict(id=p["artifact_id"], name=p["artifact_name"], size_in_bytes=p["artifact_bytes"],
                              digest="sha256:" + p["artifact_sha256"], expired=False,
                              workflow_run=dict(id=p["run_id"], head_sha=pin["source_commit"])))


def receipt_fixture():
    grid = proof.plan()
    value = dict(slot="A", exe="c" * 64, synthetic=True, physical_input=False, full_T35_accepted=False,
                 cases=[dict(texture=t, speed=s, level=l, notes=n, human=1,
                             source=proof.FIXTURES[t], start_to_probe_ms=1.0) for t, s, l, n in grid])
    stdout = ("\n".join(f"T35 A {t} {s} {l}" for t, s, l, _ in grid) +
              "\nPORTABLE_LESSONS_PASS A 100 starts and stops " + value["exe"] + "\n").encode()
    return value, grid, stdout


class RetainedLessons(unittest.TestCase):
    def test_unbound_pin_template_fails_before_any_artifact_or_exe_access(self):
        for value in (None, {}, {"binding_state": "unbound"}):
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "UNBOUND"):
                proof.pins(value)

    def test_nonfirst_attempt_requires_its_own_exact_job_and_artifact(self):
        pin = pin_fixture()
        pin["producer"].update(run_attempt=2, artifact_name=f'windows-piano-proof-{pin["producer"]["run_id"]}-2')
        proof.pins(pin)
        api = producer_fixture(pin)
        self.assertEqual(proof.producer(api, pin, "e" * 40), 123)
        api["run"]["run_attempt"] = 1
        with self.assertRaises(ValueError):
            proof.producer(api, pin, "e" * 40)

    def test_wrong_job_id_and_boolean_api_fields_cannot_match_integer_pins(self):
        pin = pin_fixture()
        for mode in ("job", "attempt", "expired"):
            value = producer_fixture(pin)
            if mode == "job": value["jobs"][0]["id"] += 1
            if mode == "attempt": value["run"]["run_attempt"] = True
            if mode == "expired": value["artifact"]["expired"] = 0
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                proof.producer(value, pin, "e" * 40)

    def test_exact_combined_successor_preserves_product_and_helper_bytes(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            def git(*args):
                return subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True).stdout
            git("init", "-q")
            git("config", "user.name", "Offline source control")
            git("config", "user.email", "control@example.invalid")
            for name in (*proof.SOURCE_FILES, "rust/crates/neon/src/control.rs"):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"source binding control; never executed\n")
            git("add", "."); git("commit", "-qm", "Synthetic product")
            pin = pin_fixture()
            pin["source_commit"] = git("rev-parse", "HEAD").decode().strip()
            pin["source_tree"] = git("rev-parse", "HEAD^{tree}").decode().strip()
            for name in proof.CI_FILES:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"synthetic proof file; never executed\n")
            git("add", "."); git("commit", "-qm", "Exact nine-file successor")
            head = git("rev-parse", "HEAD").decode().strip()
            result = proof.source_binding(root, head, pin)
            self.assertEqual(len(result["proof_files"]), 9)
            self.assertEqual(result["source_commit"], pin["source_commit"])
            (root / "rust/crates/neon/src/control.rs").write_bytes(b"changed product\n")
            git("add", "."); git("commit", "-qm", "Forbidden product change")
            with self.assertRaisesRegex(ValueError, "nine CI files"):
                proof.source_binding(root, git("rev-parse", "HEAD").decode().strip(), pin)

    def test_complete_pins_and_actual_successful_producer(self):
        pin = proof.pins(pin_fixture())
        self.assertEqual(proof.producer(producer_fixture(pin), pin, "e" * 40), 123)

    def test_missing_pins_fail_before_any_artifact_or_exe_access(self):
        for target, key in (("producer", "artifact_id"), ("producer", "artifact_sha256"), ("portable", "sha256")):
            with self.subTest(target=target, key=key):
                value = pin_fixture()
                value[target][key] = None
                with self.assertRaisesRegex(ValueError, "Missing or invalid published"):
                    proof.pins(value)

    def test_wrong_producer_source_attempt_and_terminal_outcome_refused(self):
        pin = pin_fixture()
        for key, value in (("head_sha", "0" * 40), ("tree_id", "0" * 40), ("run_attempt", 2),
                           ("status", "in_progress"), ("conclusion", "failure"), ("repository", "other/repo")):
            with self.subTest(key=key):
                api = producer_fixture(pin)
                api["run"][key] = value
                with self.assertRaisesRegex(ValueError, "exact successful M0"):
                    proof.producer(api, pin, "e" * 40)

    def test_missing_duplicate_or_failed_native_job_refused(self):
        pin = pin_fixture()
        for mode in ("missing", "duplicate", "failure"):
            with self.subTest(mode=mode):
                api = producer_fixture(pin)
                if mode == "missing":
                    api["jobs"][0]["name"] = "other"
                elif mode == "duplicate":
                    api["jobs"].append(copy.deepcopy(api["jobs"][0]))
                else:
                    api["jobs"][0]["conclusion"] = "failure"
                with self.assertRaisesRegex(ValueError, "native M0 job"):
                    proof.producer(api, pin, "e" * 40)

    def test_wrong_artifact_id_digest_or_expiration_refused(self):
        pin = pin_fixture()
        for key, value in (("id", 99), ("digest", "sha256:" + "0" * 64), ("expired", True)):
            with self.subTest(key=key):
                api = producer_fixture(pin)
                api["artifact"][key] = value
                with self.assertRaisesRegex(ValueError, "producer artifact differs"):
                    proof.producer(api, pin, "e" * 40)

    def test_original_artifact_pin_and_exact_nested_member_are_both_required(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "artifact.zip"
            for names in ((proof.PACKAGE,), ("other.zip",), (proof.PACKAGE, "../escape")):
                stream = io.BytesIO()
                with zipfile.ZipFile(stream, "w") as archive:
                    for name in names:
                        archive.writestr(name, b"bounded-test-member")
                raw = stream.getvalue()
                path.write_bytes(raw)
                pin = pin_fixture()
                pin["producer"].update(artifact_bytes=len(raw), artifact_sha256=proof.digest(raw))
                pin["portable"].update(bytes=len(b"bounded-test-member"), sha256=proof.digest(b"bounded-test-member"))
                if names == (proof.PACKAGE,):
                    self.assertEqual(proof.portable_bytes(path, pin), b"bounded-test-member")
                    pin["producer"]["artifact_sha256"] = "0" * 64
                    with self.assertRaisesRegex(ValueError, "Original artifact bytes"):
                        proof.portable_bytes(path, pin)
                else:
                    with self.assertRaises(ValueError):
                        proof.portable_bytes(path, pin)

    def test_duplicate_portable_and_crc_corruption_refused_with_matching_outer_sha(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "artifact.zip"
            for mode in ("duplicate", "crc"):
                with self.subTest(mode=mode):
                    stream = io.BytesIO()
                    with warnings.catch_warnings():
                        warnings.simplefilter("ignore", UserWarning)
                        with zipfile.ZipFile(stream, "w", compression=zipfile.ZIP_STORED) as archive:
                            archive.writestr(proof.PACKAGE, b"bounded-test-member")
                            if mode == "duplicate":
                                archive.writestr(proof.PACKAGE, b"bounded-test-member")
                    raw = stream.getvalue()
                    if mode == "crc":
                        self.assertEqual(raw.count(b"bounded-test-member"), 1)
                        raw = raw.replace(b"bounded-test-member", b"changed-test-member")
                    path.write_bytes(raw)
                    pin = pin_fixture()
                    pin["producer"].update(artifact_bytes=len(raw), artifact_sha256=proof.digest(raw))
                    pin["portable"].update(bytes=19, sha256=proof.digest(b"bounded-test-member"))
                    with self.assertRaises((ValueError, zipfile.BadZipFile)):
                        proof.portable_bytes(path, pin)

    def test_complete_native_receipt_and_logs(self):
        value, grid, stdout = receipt_fixture()
        result = proof.lessons(value, grid, value["exe"], stdout, b"", 0)
        self.assertEqual((result["starts"], result["stops"], result["clean_exits"]), (100, 100, 100))
        self.assertFalse(result["full_T35_accepted"])

    def test_missing_duplicate_and_reordered_cases_refused(self):
        for mode in ("missing", "duplicate", "reordered"):
            with self.subTest(mode=mode):
                value, grid, stdout = receipt_fixture()
                if mode == "missing":
                    value["cases"].pop()
                elif mode == "duplicate":
                    value["cases"][-1] = copy.deepcopy(value["cases"][0])
                else:
                    value["cases"].reverse()
                with self.assertRaises(ValueError):
                    proof.lessons(value, grid, value["exe"], stdout, b"", 0)

    def test_evidence_drift_or_nonzero_native_exit_refused(self):
        for mode in ("source", "exe", "scope", "stdout", "exit", "nan", "missing-marker"):
            with self.subTest(mode=mode):
                value, grid, stdout = receipt_fixture()
                exe, code = value["exe"], 0
                if mode == "source": value["cases"][0]["source"] = "0" * 64
                if mode == "exe": value["exe"] = "0" * 64
                if mode == "scope": value["physical_input"] = True
                if mode == "stdout": stdout = b"T35 A duplicate 50 easy\n" + stdout
                if mode == "exit": code = 1
                if mode == "nan": value["cases"][0]["start_to_probe_ms"] = float("nan")
                if mode == "missing-marker": stdout = stdout.split(b"PORTABLE_LESSONS_PASS")[0]
                with self.assertRaises(ValueError):
                    proof.lessons(value, grid, exe, stdout, b"", code)

    def test_generated_fixture_hashes_match_actual_existing_driver_functions(self):
        # Execute these two unchanged pure definitions, not a reimplementation;
        # importing the full module would require native Win32 on Linux.
        path = proof.ROOT / ".github/scripts/portable_lessons.py"
        definitions = [n for n in ast.parse(path.read_text()).body
                       if isinstance(n, ast.FunctionDef) and n.name in ("vlq", "midi")]
        self.assertEqual([n.name for n in definitions], ["vlq", "midi"])
        scope = dict(struct=struct, check=proof.need)
        exec(compile(ast.Module(body=definitions, type_ignores=[]), str(path), "exec"), scope)
        self.assertEqual({t: proof.digest(scope["midi"](t)) for t in proof.TEXTURES}, proof.FIXTURES)

    def test_before_after_inventory_refuses_exe_drift_and_extra_files(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "fonts").mkdir()
            files = {"Pianino_Studio.exe": b"non-executable control", "fonts/control": b"font control"}
            for name, raw in files.items(): (root / name).write_bytes(raw)
            self.assertEqual(len(proof.inventory(root, files)), 2)
            (root / "Pianino_Studio.exe").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "bytes changed"):
                proof.inventory(root, files)
            (root / "Pianino_Studio.exe").write_bytes(files["Pianino_Studio.exe"])
            (root / "extra").write_bytes(b"x")
            with self.assertRaisesRegex(ValueError, "missing or extra"):
                proof.inventory(root, files)

    def test_working_and_staged_source_drift_cannot_replace_git_head_bytes(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            def git(*args):
                return subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True).stdout
            git("init", "-q")
            git("config", "user.name", "Offline control")
            git("config", "user.email", "control@example.invalid")
            path = root / "helper.py"
            path.write_bytes(b"bound source\n")
            git("add", "helper.py")
            git("commit", "-qm", "Synthetic source control")
            head = git("rev-parse", "HEAD").decode().strip()
            self.assertEqual(len(proof.source_files(root, head, ("helper.py",))), 1)
            path.write_bytes(b"substituted source\n")
            git("add", "helper.py")
            with self.assertRaisesRegex(ValueError, "Source differs from Git"):
                proof.source_files(root, head, ("helper.py",))

    def test_dirty_staged_untracked_and_ignored_import_shadow_are_refused(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            def git(*args):
                return subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True).stdout
            git("init", "-q")
            git("config", "user.name", "Offline control")
            git("config", "user.email", "control@example.invalid")
            tracked = root / "helper.py"
            tracked.write_bytes(b"bound source\n")
            (root / ".gitignore").write_text("\n".join(p + "/shadow.py" for p in proof.IMPORT_DIRS) + "\n")
            git("add", "helper.py", ".gitignore")
            git("commit", "-qm", "Synthetic import closure control")
            proof.clean_inputs(root)
            tracked.write_bytes(b"dirty source\n")
            with self.assertRaisesRegex(ValueError, "Dirty tracked"):
                proof.clean_inputs(root)
            git("add", "helper.py")
            with self.assertRaisesRegex(ValueError, "Dirty tracked"):
                proof.clean_inputs(root)
            git("restore", "--source=HEAD", "--staged", "--worktree", "helper.py")
            extra = root / "extra.py"
            extra.write_bytes(b"untracked shadow; never imported")
            with self.assertRaisesRegex(ValueError, "Untracked source/import"):
                proof.clean_inputs(root)
            extra.unlink()
            for directory in proof.IMPORT_DIRS:
                with self.subTest(directory=directory):
                    shadow = root / directory / "shadow.py"
                    shadow.parent.mkdir(parents=True, exist_ok=True)
                    shadow.write_bytes(b"ignored shadow; never imported")
                    with self.assertRaisesRegex(ValueError, "Ignored untracked import"):
                        proof.clean_inputs(root)
                    shadow.unlink()
            proof.clean_inputs(root)

    def test_duplicate_json_fields_refused(self):
        with self.assertRaisesRegex(ValueError, "Duplicate JSON"):
            proof.parse(b'{"passed":false,"passed":true}')


if __name__ == "__main__":
    unittest.main()
