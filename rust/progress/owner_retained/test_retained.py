"""Offline source/artifact/refusal controls; no real artifact or PE is used."""
import copy
import io
import json
from pathlib import Path
import stat
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import warnings
import zipfile

import retained

COMMIT = "e" * 40


def fixture_bytes():
    return {name: ("offline fixture only: " + name).encode() for name in retained.FIXTURE_FILES}


def pins():
    slots = {}
    for index, slot in enumerate("AB", 1):
        run = 100 + index
        slots[slot] = dict(source_commit=str(index) * 40, source_tree=str(index + 2) * 40, sequence=index,
            producer=dict(run_id=run, run_attempt=1, workflow_path=retained.handoff.SOURCE_WORKFLOW,
                native_job_id=200 + index, artifact_id=300 + index, artifact_name=f"windows-piano-proof-{run}-1",
                artifact_bytes=1000 + index, artifact_sha256=str(index + 4) * 64),
            portable=dict(bytes=100 + index, sha256=str(index) * 64,
                exe_sha256=str(index + 2) * 64, inventory_sha256=str(index + 4) * 64))
    return dict(schema="pianino.retained-owner.inputs.v1", binding_state="bound",
        scope="internal-software-fixture-only", repository=retained.REPOSITORY,
        product_commit=slots["B"]["source_commit"], product_tree=slots["B"]["source_tree"], slots=slots,
        fixture={name: dict(bytes=len(raw), sha256=retained.digest(raw)) for name, raw in fixture_bytes().items()})


def api(pin=None, slot="B"):
    selected = (pins() if pin is None else pin)["slots"][slot]
    p = selected["producer"]
    return dict(schema="pianino.retained-owner.producer.v1", repository=retained.REPOSITORY,
        proof_commit=COMMIT, slot=slot,
        run=dict(id=p["run_id"], run_attempt=p["run_attempt"], head_sha=selected["source_commit"],
            tree_id=selected["source_tree"], path=p["workflow_path"], status="completed", conclusion="success",
            repository=retained.REPOSITORY, head_repository=retained.REPOSITORY),
        jobs=[dict(id=p["native_job_id"], name="verify", status="completed", conclusion="success")],
        artifact=dict(id=p["artifact_id"], name=p["artifact_name"], size_in_bytes=p["artifact_bytes"],
            digest="sha256:" + p["artifact_sha256"], expired=False,
            workflow_run=dict(id=p["run_id"], head_sha=selected["source_commit"])))


def archive(names=None, *, corrupt=False, symlink=False):
    raw_portable = b"opaque Portable fixture bytes; never executable"
    files = {retained.PACKAGE: raw_portable, **fixture_bytes()}
    stream = io.BytesIO()
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", UserWarning)
        with zipfile.ZipFile(stream, "w") as output:
            for name in names or files:
                item = zipfile.ZipInfo(name)
                item.create_system = 3
                item.external_attr = (stat.S_IFLNK if symlink else stat.S_IFREG) << 16
                output.writestr(item, files.get(name, b"unexpected fixture"))
    raw = stream.getvalue()
    if corrupt:
        offset = raw.index(raw_portable)
        raw = raw[:offset] + bytes([raw[offset] ^ 1]) + raw[offset + 1:]
    pin = pins()
    selected = pin["slots"]["B"]
    selected["producer"].update(artifact_bytes=len(raw), artifact_sha256=retained.digest(raw))
    selected["portable"].update(bytes=len(raw_portable), sha256=retained.digest(raw_portable))
    return raw, pin, files


class InputControls(unittest.TestCase):
    def test_unbound_inputs_refuse_before_artifact_access(self):
        for value in (None, {}, {"binding_state": "unbound"}):
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "UNBOUND"):
                retained.pins(value)

    def test_complete_fixture_projects_to_all_three_unchanged_pin_contracts(self):
        pin = retained.pins(pins())
        documents = retained.legacy_pins(pin)
        full = retained.full.pins_value(documents[retained.full.PIN_SOURCE])
        owner = retained.handoff.pins_value(documents[retained.handoff.PIN_SOURCE])
        returning = retained.returning.pins_value(documents[retained.returning.PIN_SOURCE])
        self.assertEqual(full, returning)
        self.assertEqual(owner, full["B"])
        self.assertEqual(len(retained.CI_FILES), 11)

    def test_old_or_extra_pin_fields_scope_and_current_source_refused(self):
        actions = (lambda p: p.update(schema="old"), lambda p: p.update(extra=True),
                   lambda p: p.update(scope="publisher"), lambda p: p.update(product_commit="a" * 40),
                   lambda p: p.update(product_tree="b" * 40), lambda p: p["slots"].pop("A"))
        for change in actions:
            value = pins(); change(value)
            with self.subTest(change=change), self.assertRaises(ValueError):
                retained.pins(value)

    def test_missing_boolean_or_bad_identity_pins_refused(self):
        cases = (("producer", "run_id", True), ("producer", "run_attempt", 0),
                 ("producer", "native_job_id", 1.0), ("producer", "artifact_id", None),
                 ("producer", "artifact_bytes", 1 << 31), ("producer", "artifact_sha256", "0" * 64),
                 ("producer", "artifact_name", "wrong-attempt"), ("portable", "bytes", False),
                 ("portable", "exe_sha256", "x" * 64))
        for section, key, value in cases:
            pin = pins(); pin["slots"]["B"][section][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                retained.pins(pin)

    def test_two_distinct_applications_and_consecutive_internal_sequences_required(self):
        actions = (lambda p: p["slots"]["B"].update(sequence=4),
                   lambda p: p["slots"]["B"].update(sequence=2.0),
                   lambda p: p["slots"]["A"].update(source_commit=p["slots"]["B"]["source_commit"]),
                   lambda p: p["slots"]["A"]["producer"].update(run_id=p["slots"]["B"]["producer"]["run_id"]),
                   lambda p: p["slots"]["A"]["portable"].update(sha256=p["slots"]["B"]["portable"]["sha256"]),
                   lambda p: p["slots"]["A"]["portable"].update(exe_sha256=p["slots"]["B"]["portable"]["exe_sha256"]))
        for change in actions:
            pin = pins(); change(pin)
            with self.subTest(change=change), self.assertRaises(ValueError):
                retained.pins(pin)

    def test_fixture_manifest_archive_and_original_receipt_are_independent_pins(self):
        for name in retained.FIXTURE_FILES:
            for change in (lambda p, n=name: p["fixture"].pop(n),
                           lambda p, n=name: p["fixture"][n].update(sha256=None),
                           lambda p, n=name: p["fixture"][n].update(bytes=True)):
                value = pins(); change(value)
                with self.subTest(name=name), self.assertRaises(ValueError):
                    retained.pins(value)

    def test_published_legacy_pins_must_equal_the_same_bound_a_and_b(self):
        pin = pins()
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for name, value in retained.legacy_pins(pin).items():
                retained.write(root / name, value)
            self.assertEqual(retained.published_pins(root, pin), retained.legacy_pins(pin))
            path = root / retained.handoff.PIN_SOURCE
            changed = json.loads(path.read_text())
            changed["slots"]["C"]["portable_sha256"] = "f" * 64
            path.write_text(json.dumps(changed))
            with self.assertRaisesRegex(ValueError, "published unchanged reader pins"):
                retained.published_pins(root, pin)

    def test_exact_producer_and_nonfirst_attempt(self):
        for slot in "AB":
            pin = pins()
            self.assertEqual(retained.producer(api(pin, slot), pin["slots"][slot], COMMIT, slot), api(pin, slot))
        pin = pins(); p = pin["slots"]["B"]["producer"]
        p.update(run_attempt=2, artifact_name=f'windows-piano-proof-{p["run_id"]}-2')
        retained.pins(pin)
        retained.producer(api(pin), pin["slots"]["B"], COMMIT, "B")
        value = api(pin); value["run"]["run_attempt"] = 1
        with self.assertRaises(ValueError):
            retained.producer(value, pin["slots"]["B"], COMMIT, "B")

    def test_wrong_run_head_tree_attempt_repository_or_terminal_result_refused(self):
        cases = (("id", 1), ("run_attempt", True), ("head_sha", "f" * 40), ("tree_id", "f" * 40),
                 ("path", "another.yml"), ("status", "in_progress"), ("conclusion", "failure"),
                 ("repository", "foreign/repo"), ("head_repository", "foreign/repo"))
        for key, value in cases:
            document = api(); document["run"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                retained.producer(document, pins()["slots"]["B"], COMMIT, "B")

    def test_native_job_must_be_unique_exact_successful_and_complete(self):
        for mode in ("absent", "duplicate", "wrong-id", "bool-id", "failure", "pending", "skipped"):
            value = api(); row = value["jobs"][0]
            if mode == "absent": row["name"] = "different"
            elif mode == "duplicate": value["jobs"].append(copy.deepcopy(row))
            elif mode == "wrong-id": row["id"] += 1
            elif mode == "bool-id": row["id"] = True
            elif mode == "pending": row["status"] = "in_progress"
            else: row["conclusion"] = mode
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                retained.producer(value, pins()["slots"]["B"], COMMIT, "B")

    def test_artifact_origin_cannot_move_between_sources_or_attempts(self):
        for key, value in (("id", 1), ("size_in_bytes", 1), ("digest", "sha256:" + "a" * 64),
                           ("expired", True), ("expired", 0), ("name", "wrong-name"),
                           ("workflow_run", dict(id=1, head_sha="a" * 40))):
            document = api(); document["artifact"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                retained.producer(document, pins()["slots"]["B"], COMMIT, "B")

    def test_original_readers_accept_exact_provenance_adapter_without_guard_changes(self):
        pin = pins()
        old = retained.legacy_pins(pin)
        for mode, module, source, slot in (
            ("full", retained.full, retained.full.PIN_SOURCE, "B"),
            ("handoff", retained.handoff, retained.handoff.PIN_SOURCE, "C"),
            ("return", retained.returning, retained.returning.PIN_SOURCE, "B")):
            document = retained.legacy_origin(api(pin), mode)
            row = old[source]["slots"][slot]
            module.artifact_origin(document, row, COMMIT)
            document["artifact"]["source_commit"] = "a" * 40
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                module.artifact_origin(document, row, COMMIT)

    def test_original_zip_and_selected_fixture_bytes_are_both_checked(self):
        raw, pin, files = archive()
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "artifact.zip"; path.write_bytes(raw)
            self.assertEqual(retained.archive_members(path, pin["slots"]["B"], pin["fixture"]), files)
            bad = copy.deepcopy(pin); bad["slots"]["B"]["producer"]["artifact_sha256"] = "f" * 64
            with self.assertRaisesRegex(ValueError, "original artifact bytes"):
                retained.archive_members(path, bad["slots"]["B"], bad["fixture"])
            bad = copy.deepcopy(pin); bad["fixture"]["full-fixture.json"]["sha256"] = "f" * 64
            with self.assertRaisesRegex(ValueError, "original fixture bytes"):
                retained.archive_members(path, bad["slots"]["B"], bad["fixture"])

    def test_crc_duplicate_traversal_links_and_missing_members_refused(self):
        all_names = (retained.PACKAGE, *retained.FIXTURE_FILES)
        cases = (dict(corrupt=True), dict(symlink=True), dict(names=all_names + (retained.PACKAGE,)),
                 dict(names=all_names + ("../escape",)), dict(names=all_names + ("C:escape",)),
                 dict(names=all_names + ("\\escape",)), dict(names=all_names[1:]))
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "artifact.zip"
            for case in cases:
                raw, pin, _ = archive(**case); path.write_bytes(raw)
                with self.subTest(case=case), self.assertRaises((ValueError, zipfile.BadZipFile)):
                    retained.archive_members(path, pin["slots"]["B"], pin["fixture"])

    def test_fixture_scope_cannot_be_promoted_to_a_private_full(self):
        package = SimpleNamespace(files={"build.json": b'{"current_bundle_scope":"personal-full"}'})
        with self.assertRaisesRegex(ValueError, "synthetic Full scope"):
            retained.inspect_fixture(fixture_bytes(), package)

    def test_duplicate_json_and_nonfinite_values_refused(self):
        for raw in (b'{"x":1,"x":2}', b'{"x":NaN}', b'{"x":Infinity}'):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                retained.parse(raw)


class SourceAndStageControls(unittest.TestCase):
    def git(self, root, *args):
        return subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True).stdout.decode().strip()

    def repository(self, root):
        self.git(root, "init", "-q")
        self.git(root, "config", "user.name", "Offline source control")
        self.git(root, "config", "user.email", "control@example.invalid")
        (root / "helper.py").write_text("synthetic source A\n")
        for path in (retained.full.PIN_SOURCE, retained.handoff.PIN_SOURCE, retained.returning.PIN_SOURCE):
            retained.write(root / path, {"old": "unbound synthetic source control"})
        (root / ".gitignore").write_text("rust/progress/owner_retained/shadow.pyc\n")
        self.git(root, "add", "."); self.git(root, "commit", "-qm", "Synthetic A")
        pin = pins()
        pin["slots"]["A"].update(source_commit=self.git(root, "rev-parse", "HEAD"),
                                  source_tree=self.git(root, "rev-parse", "HEAD^{tree}"))
        (root / "helper.py").write_text("synthetic source B\n")
        self.git(root, "add", "."); self.git(root, "commit", "-qm", "Synthetic B")
        pin["slots"]["B"].update(source_commit=self.git(root, "rev-parse", "HEAD"),
                                  source_tree=self.git(root, "rev-parse", "HEAD^{tree}"))
        pin.update(product_commit=pin["slots"]["B"]["source_commit"], product_tree=pin["slots"]["B"]["source_tree"])
        for name in retained.CI_FILES:
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("synthetic CI source; never imported\n")
        for path, value in retained.legacy_pins(pin).items():
            (root / path).write_text(json.dumps(value))
        (root / retained.PIN_FILE).write_text(json.dumps(pin))
        self.git(root, "add", "."); self.git(root, "commit", "-qm", "Exact eleven-file proof")
        return pin, self.git(root, "rev-parse", "HEAD")

    def test_actual_git_admission_accepts_only_eleven_ci_paths(self):
        with tempfile.TemporaryDirectory() as temp, patch.object(retained, "LEGACY_FILES", ("helper.py",)):
            root = Path(temp); pin, head = self.repository(root)
            source = retained.source_binding(root, head, pin)
            self.assertEqual(len(source["ci_sources"]), 11)
            self.assertEqual(source["product_commit"], pin["product_commit"])
            bound = {row["path"]: row for row in source["ci_sources"]}
            for name in retained.READER_FIX_FILES:
                raw = (root / name).read_bytes()
                self.assertEqual(bound[name]["sha256"], retained.digest(raw))
                self.assertEqual(bound[name]["git_blob"], self.git(root, "rev-parse", head + ":" + name))
            (root / "product.rs").write_text("forbidden product change\n")
            self.git(root, "add", "."); self.git(root, "commit", "-qm", "Not a CI-only successor")
            with self.assertRaisesRegex(ValueError, "eleven-file"):
                retained.source_binding(root, self.git(root, "rev-parse", "HEAD"), pin)

    def test_dirty_staged_untracked_and_ignored_imports_refused(self):
        with tempfile.TemporaryDirectory() as temp, patch.object(retained, "LEGACY_FILES", ("helper.py",)):
            root = Path(temp); pin, head = self.repository(root)
            (root / "helper.py").write_text("changed")
            with self.assertRaisesRegex(ValueError, "Dirty"):
                retained.source_binding(root, head, pin)
            self.git(root, "add", "helper.py")
            with self.assertRaisesRegex(ValueError, "Dirty"):
                retained.source_binding(root, head, pin)
            self.git(root, "restore", "--source=HEAD", "--staged", "--worktree", "helper.py")
            path = root / "shadow.py"; path.write_text("untracked")
            with self.assertRaisesRegex(ValueError, "Untracked"):
                retained.source_binding(root, head, pin)
            path.unlink()
            path = root / "rust/progress/owner_retained/shadow.pyc"; path.write_bytes(b"ignored")
            with self.assertRaisesRegex(ValueError, "Ignored"):
                retained.source_binding(root, head, pin)

    def test_batch_blob_reader_binds_exact_git_bytes_and_uses_stdin(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); _, head = self.repository(root)
            original = retained.git
            calls = []
            def run(folder, *args, data=None):
                calls.append((args, data))
                return original(folder, *args, data=data)
            with patch.object(retained, "git", side_effect=run):
                rows = retained.source_files(root, head, ("helper.py",))
            self.assertEqual(rows[0]["sha256"], retained.digest((root / "helper.py").read_bytes()))
            self.assertEqual(calls[-1], (("cat-file", "--batch"), (head + ":helper.py\n").encode()))
            (root / "helper.py").write_text("changed and staged")
            self.git(root, "add", "helper.py")
            with self.assertRaisesRegex(ValueError, "source differs from Git"):
                retained.source_files(root, head, ("helper.py",))

    def test_native_stage_keeps_the_original_portable_and_legacy_origin_schema(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); folder = root / "prepared"; folder.mkdir()
            for slot in "AB":
                (folder / ("portable-" + slot + ".zip")).write_bytes(("opaque fixture " + slot).encode())
                retained.write(folder / ("producer-" + slot + ".json"), api(slot=slot))
            for name, raw in fixture_bytes().items():
                path = folder / name; path.parent.mkdir(parents=True, exist_ok=True); path.write_bytes(raw)
            binding = {"offline": "verified input fixture"}
            with patch.object(retained, "verify_inputs", return_value=binding):
                for mode in retained.CASES:
                    destination = root / mode
                    retained.stage(folder, destination, COMMIT, mode)
                    if mode == "handoff":
                        self.assertEqual((destination / "input" / retained.PACKAGE).read_bytes(), b"opaque fixture B")
                        self.assertEqual(json.loads((destination / "input/artifact.json").read_text()),
                                         retained.legacy_origin(api(), mode))
                    else:
                        for slot in "AB":
                            self.assertEqual((destination / ("input/portable-" + slot + ".zip")).read_bytes(),
                                             ("opaque fixture " + slot).encode())
                            self.assertEqual(json.loads((destination / ("input/artifact-" + slot + ".json")).read_text()),
                                             retained.legacy_origin(api(slot=slot), mode))
                    with self.assertRaises(ValueError):
                        retained.stage(folder, destination, COMMIT, mode)

    def test_refused_input_binding_creates_no_native_directory(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with patch.object(retained, "verify_inputs", side_effect=ValueError("unverified input")):
                with self.assertRaisesRegex(ValueError, "unverified"):
                    retained.stage(root / "missing", root / "native", COMMIT, "full")
            self.assertFalse((root / "native").exists())

    def test_prepare_and_independent_readback_keep_a_closed_immutable_input_inventory(self):
        # Exercise transport glue only. The existing Portable/resource readers
        # have their own real contract controls; no fake PE is executed here.
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); source = root / "source"; source.mkdir()
            work = root / "downloads"; work.mkdir()
            output = root / "prepared"
            pin = pins()
            for slot in "AB":
                raw_portable = ("opaque " + slot + " not an executable").encode()
                stream = io.BytesIO()
                with zipfile.ZipFile(stream, "w") as bundle:
                    bundle.writestr(retained.PACKAGE, raw_portable)
                    if slot == "B":
                        for name, raw in fixture_bytes().items():
                            bundle.writestr(name, raw)
                raw = stream.getvalue()
                selected = pin["slots"][slot]
                selected["producer"].update(artifact_bytes=len(raw), artifact_sha256=retained.digest(raw))
                selected["portable"].update(bytes=len(raw_portable), sha256=retained.digest(raw_portable))
                (work / ("source-" + slot + ".zip")).write_bytes(raw)
                retained.write(work / ("producer-" + slot + ".json"), api(pin, slot))
            retained.write(source / retained.PIN_FILE, pin)
            closure = dict(proof_commit=COMMIT, product_commit=pin["product_commit"])
            with patch.object(retained, "ROOT", source), \
                 patch.object(retained, "source_binding", return_value=closure), \
                 patch.object(retained, "inspect_portable", return_value=SimpleNamespace()), \
                 patch.object(retained, "inspect_fixture", return_value={}):
                bound = retained.prepare(work, output, COMMIT)
                self.assertEqual(retained.verify_inputs(output, COMMIT), bound)
                self.assertEqual(set(bound["files"]), set(retained.PREPARED_FILES))
                self.assertFalse(bound["application_recompiled"])
                self.assertFalse(bound["personal_full_accepted"])
                original = (output / "portable-B.zip").read_bytes()
                (output / "portable-B.zip").write_bytes(original + b"changed")
                with self.assertRaisesRegex(ValueError, "prepared input binding"):
                    retained.verify_inputs(output, COMMIT)
                (output / "portable-B.zip").write_bytes(original)
                (output / "unbound-extra").write_bytes(b"extra")
                with self.assertRaisesRegex(ValueError, "prepared input inventory"):
                    retained.verify_inputs(output, COMMIT)

    def test_outer_delivery_requires_original_reader_and_independent_api_origin(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); prepared = root / "prepared"; prepared.mkdir()
            native = root / "native"; proof = native / "proof"; proof.mkdir(parents=True)
            binding = dict(source={"proof_commit": COMMIT})
            retained.write(prepared / "binding.json", binding)
            retained.write(native / "retained-input-binding.json", binding)
            origins = {}
            for slot in "AB":
                retained.write(prepared / ("producer-" + slot + ".json"), api(slot=slot))
                path = proof / ("origin-" + slot + ".json")
                retained.write(path, retained.legacy_origin(api(slot=slot), "full"))
                origins[slot] = dict(file=path.name, **retained.record(path))
            path = proof / retained.PROOF_NAMES["full"]
            retained.write(path, dict(artifacts=origins))
            with patch.object(retained, "verify_inputs", return_value=binding), \
                 patch.object(retained.full, "verify_document", return_value={"offline_reader_result": True}) as original, \
                 patch.object(retained.full, "negative_controls", return_value=["offline control"]):
                result = retained.verify_case(prepared, native, COMMIT, "full")
                self.assertTrue(result["passed"])
                original.assert_called_once()
                origin = proof / "origin-B.json"
                value = json.loads(origin.read_text()); value["artifact"]["id"] += 1
                origin.write_text(json.dumps(value))
                origins["B"] = dict(file=origin.name, **retained.record(origin))
                path.write_text(json.dumps(dict(artifacts=origins)))
                with self.assertRaisesRegex(ValueError, "independently bound artifact origin"):
                    retained.verify_case(prepared, native, COMMIT, "full")
                original.side_effect = ValueError("original native reader refusal")
                with self.assertRaisesRegex(ValueError, "original native reader refusal"):
                    retained.verify_case(prepared, native, COMMIT, "full")

    def test_existing_readers_and_native_sources_are_not_exempt_from_binding(self):
        for name in (".github/scripts/rust_full_receipt.py", ".github/scripts/rust_full_trial.py",
                     ".github/scripts/rust_owner_handoff_receipt.py", ".github/scripts/rust_owner_return_trial.py",
                     "Release3187Upgrade/Current/supervisor.rs", "rust/crates/neon/src/main.rs"):
            self.assertIn(name, retained.LEGACY_FILES)
        self.assertEqual(set(retained.READER_FIX_FILES), {
            ".github/scripts/rust_full_music.py", ".github/scripts/test_rust_full_receipt.py",
            ".github/scripts/rust_owner_return_receipt.py"})
        for name in retained.READER_FIX_FILES:
            self.assertIn(name, retained.CI_FILES)
        self.assertEqual(set(retained.LEGACY_FILES).intersection(retained.CI_FILES), set())


if __name__ == "__main__":
    unittest.main()
