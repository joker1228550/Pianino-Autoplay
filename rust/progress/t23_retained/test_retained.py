"""Offline binding refusals; these controls never launch Studio or a helper."""
import copy
import io
import json
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch
import warnings
import zipfile

import retained

COMMIT = "e" * 40


def pins():
    return json.loads(r'''{
  "schema": "pianino.t23-retained.inputs.v2",
  "scope": "internal-test-only",
  "repository": "joker1228550/Pianino-Autoplay",
  "proof_base": "934dd23f07d90e4fc9f4ef4d8bef770670bcd4bb",
  "packages": {
    "Pianino_Studio_3.18.7_Rust_Full_CANDIDATE.zip": {
      "bytes": 30332333,
      "sha256": "04cbb29434138906cb025cc0f9d407b9000b90425110b185765a99116814754e"
    },
    "Pianino_Studio_3.18.7_Rust_Update_CANDIDATE.zip": {
      "bytes": 30332736,
      "sha256": "89fd9415f6da9fca065efc9e6fc227a76b50c634a1188239153908c24c7fd28c"
    },
    "Previous_Full_CANDIDATE.zip": {
      "bytes": 30332326,
      "sha256": "a21677aa97c294953d12244a90db36a60ef2d3b2966a5cb363d0cea7342dd7f0"
    },
    "rust-candidate-receipt.json": {
      "bytes": 8168,
      "sha256": "21ddc687053a6a299bbd77430667e14d0738ae1c8c39f8026844b23116359c45"
    }
  },
  "slots": {
    "A": {
      "source_commit": "f08afa89a4e0721afde9e2f4a824d9fa8cfd5093",
      "source_tree": "2ea9656ccdd2c111f4ae0d157a7956e81bb4cb38",
      "sequence": 21,
      "producer": {
        "run_id": 51763062980,
        "run_attempt": 1,
        "workflow_path": ".github/workflows/pianino-rust3187-reference.yml",
        "native_job_id": 160022558222,
        "artifact_id": 17840972355,
        "artifact_name": "windows-piano-proof-51763062980-1",
        "artifact_bytes": 85077504,
        "artifact_sha256": "7666ff723b5bd73c5d700a25cacb6b3a3f574b9004ff538cef72882c933a9cfd"
      },
      "portable": {
        "bytes": 30327618,
        "sha256": "2245436d9c10c4f83d1b5391451b28ffb32e88126d1a6443ba169fda056f28f2",
        "exe_sha256": "2d86d0add1b12f66984c63ade34fdee0c0338e91ef448843bfc050ea52e8fa09",
        "inventory_sha256": "5912f85b61f8c37d4ed3befd42c162e2875c8dc5b3f78b560b0e8c65ccab5643"
      }
    },
    "B": {
      "source_commit": "934dd23f07d90e4fc9f4ef4d8bef770670bcd4bb",
      "source_tree": "1dd6ca17f6eb93c059d4810620bd1ccaebe52058",
      "sequence": 22,
      "producer": {
        "run_id": 51764298577,
        "run_attempt": 1,
        "workflow_path": ".github/workflows/pianino-rust3187-reference.yml",
        "native_job_id": 160026491574,
        "artifact_id": 17841756583,
        "artifact_name": "windows-piano-proof-51764298577-1",
        "artifact_bytes": 85060400,
        "artifact_sha256": "e782a0c3b23ad5e2bbeadfaeb54c4a739445d4f3adec9a9c23fbcaab856169e8"
      },
      "portable": {
        "bytes": 30327625,
        "sha256": "1baa7dd8f472fd32f730af6331d4c7cf462b18be2e6f8669edac21dac33a3ff2",
        "exe_sha256": "b1abdcf1ea58e19223b2ec21e6827ac62be6830cd35444c0789cf5e1345a26d4",
        "inventory_sha256": "e983ea95ab6deb8efc9b76fa0137a7e562f07a2ef74343bdf7d108b750de1302"
      }
    }
  },
  "binding_state": "bound"
}''')


def api(slot="B"):
    pin = pins()["slots"][slot]
    p = pin["producer"]
    return dict(schema="pianino.t23-retained.producer.v1", repository=retained.REPOSITORY,
                proof_commit=COMMIT, slot=slot,
                run=dict(id=p["run_id"], run_attempt=p["run_attempt"], head_sha=pin["source_commit"],
                         tree_id=pin["source_tree"], path=p["workflow_path"], status="completed", conclusion="success",
                         repository=retained.REPOSITORY, head_repository=retained.REPOSITORY),
                jobs=[dict(id=p["native_job_id"], name="verify", status="completed", conclusion="success")],
                artifact=dict(id=p["artifact_id"], name=p["artifact_name"], size_in_bytes=p["artifact_bytes"],
                              digest="sha256:" + p["artifact_sha256"], expired=False,
                              workflow_run=dict(id=p["run_id"], head_sha=pin["source_commit"])))


def archive_fixture(names=None, *, corrupt=False, symlink=False):
    content = b"opaque synthetic package bytes; not an executable"
    output = io.BytesIO()
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", UserWarning)
        with zipfile.ZipFile(output, "w") as archive:
            for name in names or (retained.retained_input.PACKAGE,):
                info = zipfile.ZipInfo(name)
                info.create_system = 3
                info.external_attr = (stat.S_IFLNK if symlink else stat.S_IFREG) << 16
                archive.writestr(info, content)
    raw = output.getvalue()
    if corrupt:
        index = raw.index(content)
        raw = raw[:index] + bytes([raw[index] ^ 1]) + raw[index + 1:]
    pin = pins()["slots"]["B"]
    pin["producer"].update(artifact_bytes=len(raw), artifact_sha256=retained.digest(raw))
    pin["portable"].update(bytes=len(content), sha256=retained.digest(content))
    return raw, content, pin


class InputControls(unittest.TestCase):
    def test_unbound_inputs_fail_before_artifact_access(self):
        for value in (None, {}, {"binding_state": "unbound"}):
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "UNBOUND"):
                retained.pins(value)

    def test_nonfirst_attempt_uses_exact_pinned_attempt_and_name(self):
        value = pins()
        p = value["slots"]["B"]["producer"]
        p.update(run_attempt=2, artifact_name=f'windows-piano-proof-{p["run_id"]}-2')
        retained.pins(value)
        document = api()
        document["run"]["run_attempt"] = 2
        document["artifact"]["name"] = p["artifact_name"]
        self.assertEqual(retained.producer(document, value["slots"]["B"], COMMIT, "B"), document)


    def test_both_published_inputs_use_the_original_explicit_pin_contract(self):
        value = retained.pins(pins())
        explicit = retained.application_pins(value, COMMIT)
        self.assertEqual(retained.proof.validate_application_pins(json.dumps(explicit).encode(), COMMIT), explicit["slots"])
        for slot in ("A", "B"):
            self.assertEqual(retained.producer(api(slot), value["slots"][slot], COMMIT, slot), api(slot))

    def test_old_or_extra_pin_fields_refused(self):
        for action in (lambda d: d.update(schema="old"), lambda d: d.update(extra=1),
                       lambda d: d["slots"].pop("A"), lambda d: d.update(scope="publisher")):
            value = pins(); action(value)
            with self.subTest(value=value["schema"]), self.assertRaises(ValueError):
                retained.pins(value)

    def test_wrong_commit_tree_base_or_sequence_refused(self):
        for where, key, value in ((None, "proof_base", "0" * 40), ("A", "source_commit", "0" * 40),
                                  ("B", "source_tree", "0" * 40), ("A", "sequence", 1),
                                  ("B", "sequence", 22.0)):
            document = pins()
            target = document if where is None else document["slots"][where]
            target[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                retained.pins(document)

    def test_missing_or_malformed_numeric_and_digest_pins_refused(self):
        for section, key, value in (("producer", "artifact_id", None), ("producer", "artifact_bytes", True),
                                    ("producer", "native_job_id", 1.0), ("producer", "run_attempt", True),
                                    ("portable", "bytes", 0), ("portable", "sha256", "0" * 63)):
            document = pins(); document["slots"]["B"][section][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                retained.pins(document)

    def test_identical_portable_inputs_refused(self):
        document = pins()
        document["slots"]["B"]["portable"]["sha256"] = document["slots"]["A"]["portable"]["sha256"]
        with self.assertRaisesRegex(ValueError, "Repeated Portable"):
            retained.pins(document)

    def test_package_pins_cannot_be_missing_or_boolean_sized(self):
        for action in (lambda d: d["packages"].pop("Previous_Full_CANDIDATE.zip"),
                       lambda d: d["packages"]["Previous_Full_CANDIDATE.zip"].update(bytes=True),
                       lambda d: d["packages"]["Previous_Full_CANDIDATE.zip"].update(sha256=None)):
            document = pins(); action(document)
            with self.assertRaises(ValueError): retained.pins(document)

    def test_wrong_run_source_attempt_status_and_repository_refused(self):
        for key, value in (("head_sha", "0" * 40), ("tree_id", "0" * 40), ("id", 1), ("run_attempt", 2),
                           ("run_attempt", True), ("status", "in_progress"), ("conclusion", "failure"),
                           ("repository", "foreign/repo"), ("head_repository", "foreign/repo")):
            document = api(); document["run"][key] = value
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "producer run"):
                retained.producer(document, pins()["slots"]["B"], COMMIT, "B")

    def test_wrong_slot_or_proof_commit_refused(self):
        for key, value in (("slot", "A"), ("proof_commit", "0" * 40), ("repository", "foreign/repo")):
            document = api(); document[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                retained.producer(document, pins()["slots"]["B"], COMMIT, "B")

    def test_missing_duplicate_wrong_or_failed_native_job_refused(self):
        for mode in ("missing", "duplicate-name", "duplicate-id", "wrong-id", "failed", "skipped", "bool-id"):
            document = api(); job = document["jobs"][0]
            if mode == "missing":
                job["name"] = "other"
            elif mode.startswith("duplicate"):
                duplicate = copy.deepcopy(job)
                if mode == "duplicate-name": duplicate["id"] += 1
                document["jobs"].append(duplicate)
            elif mode == "wrong-id": job["id"] += 1
            elif mode == "bool-id": job["id"] = True
            else: job["conclusion"] = "failure" if mode == "failed" else "skipped"
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                retained.producer(document, pins()["slots"]["B"], COMMIT, "B")

    def test_skipped_old_update_job_does_not_invent_native_trials(self):
        document = api()
        document["jobs"].append(dict(id=123, name="current-native-update", status="completed", conclusion="skipped"))
        self.assertEqual(retained.producer(document, pins()["slots"]["B"], COMMIT, "B"), document)
        self.assertNotIn("native_trials", document)

    def test_wrong_artifact_or_cross_run_binding_refused(self):
        changes = (("id", 1), ("size_in_bytes", 1), ("digest", "sha256:" + "0" * 64),
                   ("expired", True), ("expired", 0), ("workflow_run", dict(id=1, head_sha="0" * 40)))
        for key, value in changes:
            document = api(); document["artifact"][key] = value
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "producer artifact"):
                retained.producer(document, pins()["slots"]["B"], COMMIT, "B")

    def test_duplicate_json_and_nonfinite_values_refused(self):
        for raw in (b'{"x":1,"x":2}', b'{"x":NaN}', b'{"x":Infinity}'):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                retained.proof.parse_json(raw)

    def test_original_outer_sha_and_exact_nested_portable_both_required(self):
        raw, content, pin = archive_fixture()
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "artifact.zip"; path.write_bytes(raw)
            self.assertEqual(retained.retained_input.portable_bytes(path, pin), content)
            changed = copy.deepcopy(pin); changed["producer"]["artifact_sha256"] = "0" * 64
            with self.assertRaisesRegex(ValueError, "Original artifact bytes"):
                retained.retained_input.portable_bytes(path, changed)
            changed = copy.deepcopy(pin); changed["portable"]["sha256"] = "0" * 64
            with self.assertRaisesRegex(ValueError, "Portable bytes"):
                retained.retained_input.portable_bytes(path, changed)

    def test_crc_duplicate_traversal_and_link_refused_even_with_matching_outer_hash(self):
        name = retained.retained_input.PACKAGE
        cases = [dict(corrupt=True), dict(names=(name, name)), dict(names=(name, "../escape")),
                 dict(names=(name, "\\escape")), dict(symlink=True), dict(names=("other.zip",))]
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "artifact.zip"
            for case in cases:
                raw, _, pin = archive_fixture(**case); path.write_bytes(raw)
                with self.subTest(case=case), self.assertRaises((ValueError, zipfile.BadZipFile)):
                    retained.retained_input.portable_bytes(path, pin)

    def test_actual_input_sources_have_distinct_package_and_executable_pins(self):
        value = retained.pins(pins())["slots"]
        self.assertNotEqual(value["A"]["portable"]["sha256"], value["B"]["portable"]["sha256"])
        self.assertNotEqual(value["A"]["portable"]["exe_sha256"], value["B"]["portable"]["exe_sha256"])
        self.assertEqual(value["B"]["sequence"], value["A"]["sequence"] + 1)


class SourceAndDeliveryControls(unittest.TestCase):
    @staticmethod
    def git_output(*args):
        if args == ("rev-parse", "HEAD"): return (COMMIT + "\n").encode()
        if args == ("rev-parse", "HEAD^{tree}"): return b"a" * 40 + b"\n"
        for pin in pins()["slots"].values():
            if args == ("rev-parse", pin["source_commit"] + "^{tree}"): return (pin["source_tree"] + "\n").encode()
        if args == ("diff", "--name-only", pins()["proof_base"], COMMIT): return "\n".join(retained.CI_FILES).encode()
        if args[:2] == ("merge-base", "--is-ancestor") or args[0] in ("diff", "ls-files"): return b""
        raise AssertionError(args)

    def test_source_admission_refuses_wrong_head_tracked_index_and_unknown_imports(self):
        cases = [(("rev-parse", "HEAD"), b"0" * 40), (("diff", "HEAD", "--name-only"), b"modified.py"),
                 (("ls-files", "--others", "--exclude-standard"), b"shadow.py"),
                 (("ls-files", "--others", "--ignored", "--exclude-standard", "--", *retained.IMPORT_DIRS), b"shadow.pyc")]
        for command, output in cases:
            def run(_root, *args):
                return output if args == command else self.git_output(*args)
            with self.subTest(command=command), patch.object(retained.retained_input, "git", side_effect=run):
                with self.assertRaises(ValueError): retained.source_binding(Path("unused"), COMMIT, pins())

    def test_extra_missing_or_changed_production_paths_refused(self):
        for names in (retained.CI_FILES[:-1], (*retained.CI_FILES, "rust/crates/neon/src/main.rs")):
            def run(_root, *args):
                if args == ("diff", "--name-only", pins()["proof_base"], COMMIT): return "\n".join(names).encode()
                return self.git_output(*args)
            with self.subTest(names=names), patch.object(retained.retained_input, "git", side_effect=run):
                with self.assertRaisesRegex(ValueError, "nine CI files"):
                    retained.source_binding(Path("unused"), COMMIT, pins())

    def test_both_consumers_bind_the_identical_current_source_and_artifact(self):
        pin = pins()
        lesson = dict(schema="pianino.retained-lessons.inputs.v2", binding_state="bound",
                      repository=retained.REPOSITORY,
                      **{k: copy.deepcopy(pin["slots"]["B"][k])
                         for k in ("source_commit", "source_tree", "producer", "portable")})
        def rows(_root, _commit, names):
            return [dict(path=name, git_blob="a" * 40, bytes=1, sha256="b" * 64) for name in names]
        with patch.object(retained.retained_input, "git", side_effect=lambda _root, *args: self.git_output(*args)), \
             patch.object(retained.retained_input, "source_files", side_effect=rows), \
             patch.object(retained, "read_json", return_value=lesson):
            bound = retained.source_binding(Path("unused"), COMMIT, pin)
            self.assertEqual(bound["product_source_commit"], pin["slots"]["B"]["source_commit"])
            self.assertEqual(len(bound["ci_sources"]), 9)
            lesson["producer"]["native_job_id"] += 1
            with self.assertRaisesRegex(ValueError, "same current Portable"):
                retained.source_binding(Path("unused"), COMMIT, pin)

    def test_actual_source_byte_mutation_refused_against_git_blob(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); path = root / "helper.py"; path.write_bytes(b"changed")
            with patch.object(retained.retained_input, "git", return_value=b"original"):
                with self.assertRaisesRegex(ValueError, "Source differs"):
                    retained.retained_input.source_files(root, COMMIT, ["helper.py"])

    def test_complete_helper_rows_keep_one_named_child_ignored_and_parent_passed(self):
        raw = ("running 60 tests\n" + "\n".join(
            f"test {name} ... {status}" for name, status in sorted(retained.HELPER_TESTS.items())) +
            "\ntest result: ok. 59 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s\n").encode()
        expected = dict(passed=59, failed=0, ignored=1, ignored_tests=[retained.CHILD],
                        required_parent_passed=True, child_ignored_counted_as_pass=False,
                        separate_child_stdout_retained=False)
        self.assertEqual(retained.native_test_summary(raw), expected)
        parent = f"test {retained.PARENT} ... ok\n".encode()
        child = f"test {retained.CHILD} ... ignored\n".encode()
        for bad in (raw.replace(b"59 passed", b"0 passed"), raw.replace(b"1 ignored", b"0 ignored"),
                    raw.replace(b"0 filtered", b"1 filtered"), raw.replace(parent, b""),
                    raw.replace(parent, parent + parent), raw + raw, b"compiler failed\n",
                    raw.replace(child, child.replace(b"ignored", b"ok")),
                    raw.replace(parent, parent.replace(b"ok", b"ignored")),
                    raw.replace(parent, parent.replace(b"ok", b"FAILED")),
                    raw + b"test unknown ... ignored\n", raw + b"test unknown ... strange\n"):
            with self.subTest(bad=bad[-80:]), self.assertRaises(ValueError):
                retained.native_test_summary(bad)

    def test_package_manifest_rejects_missing_or_extra_members(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            names = {*retained.proof.PACKAGE_NAMES.values(), "rust-candidate-receipt.json"}
            for name in names: (root / name).write_bytes(b"bounded fixture")
            self.assertEqual(set(retained.package_manifest(root)), names)
            extra = root / "extra"; extra.write_bytes(b"extra")
            with self.assertRaisesRegex(ValueError, "extra package"): retained.package_manifest(root)
            extra.unlink(); (root / next(iter(names))).unlink()
            with self.assertRaisesRegex(ValueError, "Incomplete"): retained.package_manifest(root)

    def test_source_lists_do_not_omit_original_helper_or_control_imports(self):
        self.assertEqual(set(retained.proof.SOURCE_FILES) - set(retained.LEGACY_FILES), set())
        for name in ("rust/baseline/tools/package_portable.py",
                     ".github/scripts/rust_setup_receipt.py", "rust/baseline/tools/portable_stock.py"):
            self.assertIn(name, retained.CONTROL_FILES)
        self.assertIn(".github/scripts/portable_lessons_retained.py", retained.CI_FILES)
        self.assertEqual(len(retained.CI_FILES), 9)
        rows = (*retained.LEGACY_FILES, *retained.CONTROL_FILES, *retained.CI_FILES)
        self.assertEqual(len(rows), len(set(rows)))


if __name__ == "__main__":
    unittest.main()
