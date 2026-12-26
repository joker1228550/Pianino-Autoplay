"""Independent R2 delivery refusal controls; all fixtures are synthetic data."""
import copy
from hashlib import sha256
import json
from pathlib import Path
import stat
import subprocess
import tempfile
import unittest
import warnings
import zipfile

import assemble_r2_candidate as delivery
from build_r2_guide import documents, SCENARIOS


class Fixture(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="pianino-r2-unit-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.product = dict(commit="1" * 40, tree="2" * 40)
        self.archives = {}
        artifacts = {}
        for number, role in enumerate(("native", "readback"), 1):
            path = self.root / (role + ".zip")
            with zipfile.ZipFile(path, "w") as zipped:
                zipped.writestr("unit-fixture.txt", role.encode())
            self.archives[role] = path
            raw = path.read_bytes()
            prefix = "pianino-unified-r2" + ("-readback" if role == "readback" else "")
            artifacts[role] = dict(id=number + 300, name=prefix + "-123-2", size_in_bytes=len(raw),
                digest="sha256:" + sha256(raw).hexdigest(), expired=False,
                workflow_run=dict(id=123, head_sha=self.product["commit"]))
        self.api = dict(schema="pianino.unified-r2.delivery-api.v1", repository=delivery.REPOSITORY,
            run=dict(id=123, run_attempt=2, head_sha=self.product["commit"], tree_id=self.product["tree"],
                     path=delivery.WORKFLOW, status="completed", conclusion="success",
                     repository=delivery.REPOSITORY, head_repository=delivery.REPOSITORY),
            jobs=[dict(id=201, name="native", status="completed", conclusion="success"),
                  dict(id=202, name="readback", status="completed", conclusion="success")], artifacts=artifacts)


class ApiGuards(Fixture):
    def test_exact_run_attempt_jobs_and_original_artifact_bytes(self):
        self.assertEqual(delivery.verify_api(self.api, self.archives), self.product)

    def test_failed_cancelled_other_source_and_missing_linux_metadata(self):
        changes = (
            ("run", "conclusion", "failure"), ("run", "status", "in_progress"),
            ("run", "path", ".github/workflows/pianino-rust3187-reference.yml"),
            ("run", "repository", "someone/else"), ("run", "head_repository", "someone/else"),
            ("run", "head_sha", "4" * 40), ("run", "run_attempt", 1),
            ("run", "id", True),
        )
        for key, field, value in changes:
            with self.subTest(field=field, value=value):
                api = copy.deepcopy(self.api)
                api[key][field] = value
                with self.assertRaises(ValueError):
                    delivery.verify_api(api, self.archives)
        for jobs in (self.api["jobs"][:1], [self.api["jobs"][0]] * 2,
                     [self.api["jobs"][0], dict(self.api["jobs"][1], conclusion="skipped")]):
            with self.subTest(jobs=jobs):
                api = dict(self.api, jobs=jobs)
                with self.assertRaises(ValueError):
                    delivery.verify_api(api, self.archives)

    def test_success_labels_do_not_admit_changed_missing_expired_or_rebound_artifacts(self):
        for field, value in (("expired", True), ("id", 301), ("name", "pianino-unified-r2-readback-123-1"),
                             ("digest", "sha256:" + "4" * 64), ("size_in_bytes", 1),
                             ("workflow_run", dict(id=124, head_sha=self.product["commit"]))):
            with self.subTest(field=field):
                api = copy.deepcopy(self.api)
                api["artifacts"]["readback"][field] = value
                with self.assertRaises(ValueError):
                    delivery.verify_api(api, self.archives)
        self.archives["readback"].write_bytes(b"different bytes")
        with self.assertRaisesRegex(ValueError, "differs from GitHub"):
            delivery.verify_api(self.api, self.archives)


class ArtifactExtraction(Fixture):
    def test_nested_original_bytes_and_empty_directory(self):
        archive = self.root / "ordinary.zip"
        with zipfile.ZipFile(archive, "w") as zipped:
            zipped.writestr("App/fonts/fixture.txt", b"original input bytes")
            zipped.writestr("empty/", b"")
        destination = self.root / "expanded"
        self.assertEqual(delivery.extract_artifact(archive, destination), {"App/fonts/fixture.txt"})
        self.assertEqual((destination / "App/fonts/fixture.txt").read_bytes(), b"original input bytes")
        self.assertEqual(list((destination / "empty").iterdir()), [])

    def test_unsafe_duplicate_link_and_file_parent_are_rejected_before_extraction(self):
        cases = (
            [("../outside", b"x")], [("/absolute", b"x")], [("C:/absolute", b"x")],
            [("App\\file", b"x")], [("App/file", b"x"), ("app/FILE", b"y")],
            [("App", b"x"), ("App/file", b"y")], [("same", b"x"), ("same", b"y")],
        )
        for index, rows in enumerate(cases):
            with self.subTest(rows=rows):
                archive = self.root / f"unsafe-{index}.zip"
                destination = self.root / f"unsafe-{index}"
                with zipfile.ZipFile(archive, "w") as zipped, warnings.catch_warnings():
                    warnings.simplefilter("ignore", UserWarning)
                    for name, raw in rows:
                        zipped.writestr(name, raw)
                with self.assertRaises(ValueError):
                    delivery.extract_artifact(archive, destination)
                self.assertFalse(destination.exists())
        archive = self.root / "link.zip"
        with zipfile.ZipFile(archive, "w") as zipped:
            info = zipfile.ZipInfo("linked")
            info.external_attr = (stat.S_IFLNK | 0o777) << 16
            zipped.writestr(info, "outside")
        with self.assertRaises(ValueError):
            delivery.extract_artifact(archive, self.root / "linked-output")


class ReadbackGuards(Fixture):
    def report(self):
        native = dict(schema="pianino.unified-r2.native-readback.v1", passed=True,
            commit=self.product["commit"], navigation_destinations=8, modes_visible=3, learning_tabs=4,
            actual_processes=3, earned_level_live_repeats=2,
            game_assist_difficulties=6, game_assist_gameplay_input=False,
            earned_level_source_sha256=delivery.EARNED_SOURCE_SHA,
            earned_level_before_human_note_ids=[1, 3, 5, 7],
            earned_level_after_human_note_ids=[1, 2, 3, 4, 5, 6, 7, 8],
            **dict.fromkeys(delivery.NATIVE_TRUE, True),
            **dict.fromkeys(("physical_input", "physical_sound", "physical_game", "physical_skill_assessment",
                            "full_tz_accepted", "production_acceptance", "forced_completion"), False))
        assist = dict(schema="pianino.unified-r2.assist-native-readback.v1", passed=True,
                      commit=self.product["commit"], case_names=delivery.ASSIST_CASES,
                      probe_sha256="6"*64, receipt_sha256="7"*64,
                      **dict.fromkeys(delivery.ASSIST_TRUE, True),
                      physical_input=False, physical_game=False, production_acceptance=False)
        return dict(schema="pianino.unified-r2.readback.v1", passed=True, source_commit=self.product["commit"],
                    design_revision="unified-r2", native=native, native_assist=assist,
                    **dict.fromkeys(delivery.READBACK_FLAGS, False))

    def test_three_actual_reports_must_be_exact_same_bytes(self):
        raw = delivery.encoded(self.report())
        self.assertEqual(delivery.verify_readbacks(raw, raw, raw, self.product), self.report())
        same_semantics = json.dumps(self.report()).encode()
        for native, linux, fresh in ((raw, same_semantics, raw), (raw, raw, same_semantics), (same_semantics, raw, raw)):
            with self.assertRaisesRegex(ValueError, "bytes differ"):
                delivery.verify_readbacks(native, linux, fresh, self.product)

    def test_rehashed_failed_promoted_wrong_source_or_old_nonpersistent_receipt_is_refused(self):
        for field, value in (("passed", False), ("source_commit", "4" * 40), ("full_m0_verified", True),
                             ("full_tz_accepted", True), ("physical_sound", True)):
            with self.subTest(field=field):
                report = self.report()
                report[field] = value
                raw = delivery.encoded(report)
                with self.assertRaises(ValueError):
                    delivery.verify_readbacks(raw, raw, raw, self.product)
        for field, value in (("persisted_choices_and_skill", False), ("restart_without_playback", False),
                             ("inline_learning_start_stop_return", False), ("actual_processes", 1),
                             ("actual_processes", 2), ("no_unearned_level_offer", False),
                             ("earned_level_preview_cancel_prepare", False), ("earned_level_live_repeats", 1),
                             ("earned_level_source_sha256", "5" * 64),
                             ("earned_level_before_human_note_ids", [1, 3, 5]),
                             ("earned_level_after_human_note_ids", [1, 3, 5, 7]),
                             ("common_header_controls_checked", False),
                             ("current_assistance_caption_checked", False),
                             ("game_preparation_navigation_checked", False),
                             ("game_assist_preparation_checked", False),
                             ("game_assist_difficulties", 5), ("game_assist_gameplay_input", True),
                             ("forced_completion", True), ("physical_skill_assessment", True)):
            with self.subTest(field=field):
                report = self.report()
                report["native"][field] = value
                raw = delivery.encoded(report)
                with self.assertRaises(ValueError):
                    delivery.verify_readbacks(raw, raw, raw, self.product)

    def test_missing_earned_offer_header_assistance_or_game_navigation_is_not_an_older_compatible_receipt(self):
        for field in ("no_unearned_level_offer", "earned_level_preview_cancel_prepare",
                      "earned_level_live_repeats", "earned_level_source_sha256",
                      "earned_level_before_human_note_ids", "earned_level_after_human_note_ids",
                      "common_header_controls_checked", "current_assistance_caption_checked",
                      "game_preparation_navigation_checked", "game_assist_preparation_checked",
                      "game_assist_difficulties", "game_assist_gameplay_input"):
            with self.subTest(field=field):
                report = self.report()
                del report["native"][field]
                raw = delivery.encoded(report)
                with self.assertRaises(ValueError):
                    delivery.verify_readbacks(raw, raw, raw, self.product)

    def test_owned_native_assist_evidence_cannot_be_missing_failed_or_promoted(self):
        for field, value in (("passed", False), ("commit", "8"*40), ("case_names", delivery.ASSIST_CASES[:-1]),
                             ("probe_sha256", ""), ("receipt_sha256", "0"*64), ("physical_game", True),
                             *((name, False) for name in delivery.ASSIST_TRUE)):
            with self.subTest(field=field):
                report = self.report()
                report["native_assist"][field] = value
                raw = delivery.encoded(report)
                with self.assertRaises(ValueError):
                    delivery.verify_readbacks(raw, raw, raw, self.product)
        report = self.report()
        del report["native_assist"]
        raw = delivery.encoded(report)
        with self.assertRaises(ValueError):
            delivery.verify_readbacks(raw, raw, raw, self.product)

    def test_missing_actual_artifacts_never_create_a_deliverable(self):
        api = self.root / "api.json"
        api.write_bytes(delivery.encoded(self.api))
        output = self.root / "not-created.zip"
        with self.assertRaises((ValueError, subprocess.CalledProcessError)):
            delivery.assemble(self.root, api, self.archives["native"], self.archives["readback"], self.root / "source.zip", output)
        self.assertFalse(output.exists())


class GuideAndKit(Fixture):
    def binding(self):
        return dict(schema="pianino.manual-r2.binding.v1", binding_state="ready_for_manual_test", product=self.product,
            original_portable=dict(filename=delivery.PORTABLE, sha256="3" * 64), github=self.api,
            automation=dict(passed=True, native_linux_fresh_same_bytes=True),
            acceptance={"manual_smoke": "not_run", **dict.fromkeys(delivery.FALSE_FLAGS, False)},
            manual_observations={name: "not_run" for name, _ in SCENARIOS})

    def test_bound_russian_offline_guide_is_initially_unrun_and_retains_p09_limits(self):
        docs = documents(self.binding())
        page = docs["Pianino_Manual_Test_R2_RU.html"].decode()
        markdown = docs["Pianino_Manual_Test_R2_RU.md"].decode()
        self.assertEqual(page.count('<option value="not_run">'), len(SCENARIOS))
        self.assertEqual(page.count('data-case="'), len(SCENARIOS))
        for name, _ in SCENARIOS:
            self.assertEqual(page.count(f'data-case="{name}"'), 1)
        for text in (self.product["commit"], "3" * 64, "P09", "тестовых окнах Windows", "assist-settings.v1", "880×520",
                     "Игровой Assist", "Разрешить сеанс", "Вернуться в студию",
                     "Мой профиль", "История и рекорды", "manual_smoke=not_run", "full_tz_accepted=false"):
            self.assertIn(text, markdown)
        self.assertNotIn("fetch(", page)
        self.assertNotIn("localStorage", page)
        self.assertIn("acceptance: binding.acceptance", page)
        self.assertIn("Pianino_Manual_Test_R2_RU.html", docs["Pianino_Manual_Test_C4_RU.md"].decode())

    def test_guide_refuses_pending_binding_promoted_manual_acceptance_and_preentered_success(self):
        for field, value in (("binding_state", "pending"), ("automation", dict(passed=True)),
                             ("acceptance", dict(manual_smoke="passed")),
                             ("acceptance", dict(manual_smoke="not_run")),
                             ("acceptance", dict(manual_smoke="not_run", full_tz_accepted=True)),
                             ("manual_observations", {name: "passed" for name, _ in SCENARIOS})):
            with self.subTest(field=field, value=value):
                binding = self.binding()
                binding[field] = value
                with self.assertRaises(ValueError):
                    documents(binding)

    def test_kit_has_unchanged_data_and_explicit_empty_profile_imported_evidence(self):
        files = {"App/unit-fixture.txt": b"synthetic bytes", "README.md": b"unit fixture, not a product"}
        output = self.root / "unit-kit.zip"
        delivery.write_kit(output, files, self.product)
        delivery.kit_readback(output, files, self.product["commit"])
        with zipfile.ZipFile(output) as zipped:
            for name in ("Profile", "Imported", "Evidence"):
                self.assertEqual([p for p in zipped.namelist() if p.startswith(delivery.KIT_PREFIX + name + "/")],
                                 [delivery.KIT_PREFIX + name + "/"])
        with self.assertRaises(ValueError):
            delivery.write_kit(output, files, self.product)


if __name__ == "__main__":
    unittest.main()
