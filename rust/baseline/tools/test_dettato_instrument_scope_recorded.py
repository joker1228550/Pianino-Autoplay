"""Offline transport, cohort and gate adversaries; never simulated model quality.

Small generated WAV/SMF/text fixtures replace network, model assets and inference.
The production freeze constants are tested separately and cannot be CLI overrides.
"""
from contextlib import ExitStack, redirect_stdout
import copy
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import wave

import dettato_eval as ev
import dettato_instrument_scope as scope
import dettato_instrument_scope_recorded as recorded
from test_dettato_instrument_scope import fixture as scope_fixture, refuse, smf


def write(path, value):
    path.write_text(json.dumps(value, allow_nan=False) + "\n", encoding="utf-8")


def process(code=0):
    return dict(exit_code=code, timeout=False, wall_seconds=1.25, peak_rss_kib=4096)


def reference(case, notes):
    return dict(engine="upstream-2.0.1", source_commit=ev.SOURCE, device="cpu", threads=2,
                dependencies=dict(recorded.DEPENDENCIES), input_sha256=case["source_sha256"],
                seconds=case["seconds"], notes=notes, drums=None)


def case_for(name, notes, seconds=17., rate=48000):
    spec = recorded.COHORT[name]
    return dict(id=name, file=name + ".wav", source_sha256=spec["sha256"], rate=rate, seconds=seconds,
                kind="recorded", provenance="generated unit fixture, not a recording",
                annotation="generated Notes fixture", truth=notes, velocity_truth="not-annotated",
                dataset=spec["dataset"], training_exposure="known-dataset-overlap" if name in recorded.URMP else "unverified")


class PreparedFixture:
    def __init__(self, root, stack):
        self.root, self.work = root, root / "combined"
        self.originals, self.labels, self.cases, self.specs = {}, {}, [], copy.deepcopy(recorded.COHORT)
        for folder in ("jupiter", "spring", "musicnet", "musicnet-source", "models"):
            (root / folder).mkdir()
        for folder in ("jupiter", "spring", "musicnet"):
            (root / folder / "corpus").mkdir()
            (root / folder / "evidence").mkdir()
        for index, name in enumerate(recorded.COHORT):
            spec = recorded.COHORT[name]
            folder = root / ("jupiter" if name == recorded.ORDINARY_CONTROL else "spring" if name in recorded.URMP else "musicnet")
            rate, frames = spec["rate"], 17 * spec["rate"]
            wav = folder / "corpus" / (name + ".wav")
            with wave.open(str(wav), "wb") as stream:
                stream.setparams((1, 2, rate, 0, "NONE", "not compressed"))
                stream.writeframes(bytes((index + 1, 0)) * frames)
            programs = [program for _, program in recorded.annotation_names(name)] if name in recorded.URMP else [40, 42]
            truth = [ev.note(.5, 1.5, 69, programs[0], False, 64), ev.note(2., 2.5, 57, programs[1], False, 64)]
            case = case_for(name, truth, 17., rate)
            case["source_sha256"] = ev.digest(wav)
            self.specs[name].update(sha256=case["source_sha256"], notes=2, frames=frames)
            self.cases.append(case)
            self.originals[name] = folder
            if name not in recorded.URMP:
                continue
            write(folder / "evidence" / "corpus.json", [case])
            piece = recorded.URMP[name]["piece"]
            mix_name = "AuMix_" + piece + ".wav"
            mix_sha = recorded.urmp.MIRROR_FILES[0][2] if name == recorded.ORDINARY_CONTROL else "b" * 64
            members = [dict(file=mix_name, url=recorded.urmp.MIRROR_BASE + "/" + piece + "/" + mix_name,
                            bytes=frames * 3 + 44, sha256=mix_sha, published_sha256=mix_sha, pinned_sha256_verified=True)]
            annotations = []
            for i, (filename, program) in enumerate(recorded.annotation_names(name)):
                data = b"0.5 440 1.0\n" if i == 0 else b"2.0 220 0.5\n"
                self.labels[piece, filename] = data
                checksum = ev.sha256(data).hexdigest()
                member = dict(file=filename, url=recorded.urmp.MIRROR_BASE + "/" + piece + "/" + filename,
                              bytes=len(data), sha256=checksum, published_sha256=None, pinned_sha256_verified=False)
                if name != recorded.ORDINARY_CONTROL:
                    member.update(catalogue_git_oid=ev.sha1(b"blob " + str(len(data)).encode() + b"\0" + data).hexdigest(),
                                  pinned_git_object_verified=True)
                members.append(member)
                annotations.append(dict(file=filename, sha256=checksum, program=program, notes=1))
            proof = dict(schema="pianino-dettato-urmp-sample-proof-v1", source_kind="third-party-pinned-mirror",
                         piece=piece, source=recorded.urmp.MIRROR_BASE, mirror_revision=recorded.urmp.MIRROR_REVISION,
                         members=members, archive_sha256=None, archive_bytes=None,
                         original_dataset_archive_equivalence_verified=False, official_archive_hash_available=False,
                         training_exposure="known-dataset-overlap", heldout_confirmed=False,
                         real_recordings_accepted=False, release_accepted=False,
                         corpus_sha256=ev.digest(folder / "evidence" / "corpus.json"))
            if name != recorded.ORDINARY_CONTROL:
                proof.update(selection="metadata-only-nonstring-short-distinct-GM", compared_recognition_scores=False)
            write(folder / "evidence" / "urmp-sample-proof.json", proof)
            write(folder / "evidence" / "urmp-receipt.json", dict(schema=recorded.corpus_tools.URMP_SCHEMA,
                source=recorded.corpus_tools.URMP_SOURCE, source_sha256=case["source_sha256"], frames=frames, rate=rate,
                conversion="pcm24-upper-16-bits", resampled=False, normalised=False, velocity_truth="not-annotated",
                velocity_placeholder=64, training_exposure="known-dataset-overlap", heldout_confirmed=False,
                real_recordings_accepted=False, mixture=dict(file=mix_name, sha256=mix_sha), annotations=annotations))
        write(root / "musicnet" / "evidence" / "corpus.json", self.cases[2:])
        musicnet_sha = ev.digest(root / "musicnet" / "evidence" / "corpus.json")
        write(root / "musicnet" / "evidence" / "musicnet-mirror-proof.json", dict(
            schema="pianino-dettato-musicnet-mirror-v1", mirror_revision=recorded.musicnet.MIRROR_REVISION,
            source_base=recorded.musicnet.BASE, source_proof=dict(corpus_json_sha256=musicnet_sha),
            official_archive_equivalence_verified=False, heldout_confirmed=False,
            real_recordings_accepted=False, release_accepted=False))
        stack.enter_context(patch.object(recorded, "COHORT", self.specs))
        stack.enter_context(patch.object(recorded.tuning, "CORPUS", musicnet_sha))
        stack.enter_context(patch.object(recorded.tuning, "source_corpus", return_value=self.cases[2:]))
        stack.enter_context(patch.object(recorded.musicnet, "checked_proof", return_value={}))
        stack.enter_context(patch.object(ev, "verify_models", return_value=[]))
        stack.enter_context(patch.object(ev, "pinned_files", return_value=[]))
        stack.enter_context(patch.object(recorded.urmp, "download_mirror_member", side_effect=self.download))

    def download(self, target, limit, expected, piece):
        data = self.labels[piece, target.name]
        self.assert_bytes(data, limit, expected)
        target.write_bytes(data)
        return dict(bytes=len(data))

    @staticmethod
    def assert_bytes(data, limit, expected):
        if len(data) > limit or ev.sha256(data).hexdigest() != expected:
            raise ValueError("fixture transfer does not match requested source")

    def prepare(self):
        with redirect_stdout(io.StringIO()):
            recorded.prepare(self.work, self.root / "jupiter", self.root / "spring", self.root / "musicnet",
                             self.root / "musicnet-source", self.root / "models")

    def refreeze_transport_hashes(self):
        """Adversary can rewrite JSON checksums; it still cannot contradict original Notes."""
        evidence = self.work / "evidence"
        frozen = scope.read_json(evidence / recorded.COHORT_NAME)
        cases = scope.read_json(evidence / "corpus.json")
        frozen["corpus_sha256"] = ev.digest(evidence / "corpus.json")
        frozen["cases"] = [recorded.checked_case(c, self.work / "corpus" / c["file"]) for c in cases]
        frozen["source_evidence"] = [recorded.file_receipt(evidence / n) for n in recorded.source_evidence_names()]
        write(evidence / recorded.COHORT_NAME, frozen)


class RecordedCohortTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        self.fixture = PreparedFixture(Path(temp.name), self.stack)
        self.fixture.prepare()
        self.work = self.fixture.work

    def test_preparation_binds_all_five_before_inference_and_keeps_raw_notes_private(self):
        cases, bindings, frozen = recorded.checked_corpus(self.work)
        self.assertEqual([c["id"] for c in cases], list(recorded.COHORT))
        self.assertEqual(len(bindings), 5)
        self.assertTrue(frozen["frozen_before_inference"])
        self.assertTrue(frozen["annotation_sources_reverified"])
        self.assertTrue(all(frozen[k] is False for k in recorded.FLAGS))
        self.assertEqual(len(list((self.work / "source-labels").glob("*.txt"))), 4)
        self.assertFalse(list((self.work / "evidence").glob("*.txt")))
        self.assertFalse((self.work / "evidence" / recorded.PLAN_NAME).exists())
        self.assertTrue(all(len(b["pcm_sha256"]) == 64 and b["source_frames"] == 17 * b["source_rate"] for b in bindings))

    def test_missing_duplicate_reordered_or_foreign_case_cannot_shrink_cohort(self):
        path = self.work / "evidence" / "corpus.json"
        original = scope.read_json(path)
        for rows in (original[:-1], original + original[:1], list(reversed(original)),
                     [dict(original[0], id="not-in-the-fixed-cohort"), *original[1:]]):
            with self.subTest(ids=[c["id"] for c in rows]), self.assertRaisesRegex(ValueError, "cohort"):
                write(path, rows)
                recorded.checked_corpus(self.work)
        write(path, original)

    def test_wav_mutation_cannot_be_hidden_by_unchanged_duration(self):
        path = self.work / "corpus" / self.fixture.cases[0]["file"]
        with path.open("r+b") as stream:
            stream.seek(100)
            stream.write(b"\xff")
        with self.assertRaisesRegex(ValueError, "source-WAV"):
            recorded.checked_corpus(self.work)

    def test_annotation_forgery_with_rebound_json_hashes_still_contradicts_original_notes(self):
        evidence = self.work / "evidence"
        cases = scope.read_json(evidence / "corpus.json")
        cases[0]["truth"][0]["pitch"] += 1
        write(evidence / "corpus.json", cases)
        original = evidence / (recorded.ORDINARY_CONTROL + ".corpus.json")
        write(original, [cases[0]])
        proof_path = evidence / (recorded.ORDINARY_CONTROL + ".urmp-sample-proof.json")
        proof = scope.read_json(proof_path)
        proof["corpus_sha256"] = ev.digest(original)
        write(proof_path, proof)
        self.fixture.refreeze_transport_hashes()
        with self.assertRaisesRegex(ValueError, "Original URMP Notes"):
            recorded.checked_corpus(self.work)

    def test_raw_original_annotation_mutation_and_source_geometry_are_detected(self):
        label = self.work / "source-labels" / recorded.source_label_names()[0]
        original = label.read_bytes()
        label.write_bytes(original.replace(b"440", b"441"))
        with self.assertRaisesRegex(ValueError, "annotation bytes"):
            recorded.checked_corpus(self.work)
        label.write_bytes(original)
        receipt_path = self.work / "evidence" / (recorded.ORDINARY_CONTROL + ".urmp-receipt.json")
        receipt = scope.read_json(receipt_path)
        receipt["frames"] -= 1
        write(receipt_path, receipt)
        self.fixture.refreeze_transport_hashes()
        with self.assertRaisesRegex(ValueError, "import receipt"):
            recorded.checked_corpus(self.work)

    def test_frozen_promotion_or_holdout_flag_cannot_be_asserted(self):
        path = self.work / "evidence" / recorded.COHORT_NAME
        frozen = scope.read_json(path)
        for key in recorded.FLAGS:
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "acceptance or holdout"):
                write(path, dict(frozen, **{key: True}))
                recorded.checked_corpus(self.work)
        write(path, frozen)

    def test_changed_mirror_revision_is_not_just_a_new_receipt(self):
        evidence = self.work / "evidence"
        path = evidence / (recorded.ORDINARY_CONTROL + ".urmp-sample-proof.json")
        proof = scope.read_json(path)
        proof["mirror_revision"] = "0" * 40
        write(path, proof)
        self.fixture.refreeze_transport_hashes()
        with self.assertRaisesRegex(ValueError, "pinned-mirror"):
            recorded.checked_corpus(self.work)

    def test_refusing_linked_source_files_and_boolean_sample_clock(self):
        case = self.fixture.cases[0]
        path = self.work / "corpus" / case["file"]
        alias = path.with_suffix(".alias")
        alias.symlink_to(path)
        with self.assertRaisesRegex(ValueError, "source-WAV"):
            recorded.checked_case(case, alias)
        with self.assertRaisesRegex(ValueError, "source rate"):
            recorded.checked_case(dict(case, rate=True), path)


class RecordedMetricTests(unittest.TestCase):
    def setUp(self):
        self.notes = [ev.note(.5, 1., 60, 40, False, 75), ev.note(2., 2.5, 64, 42, False, 88)]
        self.case = case_for(recorded.ORDINARY_CONTROL, [dict(n, velocity=64) for n in self.notes])

    def test_partial_annotation_coverage_remains_visible_without_absolute_perfect_truth_gate(self):
        self.case["truth"].append(ev.note(4., 4.5, 72, 40, False, 64))
        result = recorded.candidate_metrics(self.case, self.notes, self.notes, self.notes)
        self.assertFalse(result["annotation_partition"]["complete"])
        self.assertEqual(result["annotation_partition"]["unique_matches"], 2)
        self.assertEqual(result["annotation"]["pitch"]["missed"], 1)
        self.assertTrue(recorded.candidate_gates(result)["quality"])
        self.assertTrue(all(result[k] is False for k in recorded.FLAGS))

    def test_zero_unique_annotation_matches_cannot_vacuously_pass_partition_gate(self):
        self.case["truth"] = [dict(n, pitch=n["pitch"] + 20) for n in self.case["truth"]]
        result = recorded.candidate_metrics(self.case, self.notes, self.notes, self.notes)
        self.assertEqual(result["annotation_partition"]["unique_matches"], 0)
        self.assertTrue(result["annotation_nonregression"])
        self.assertFalse(recorded.candidate_gates(result)["observed_partition"])
        self.assertFalse(recorded.candidate_gates(result)["quality"])

    def test_annotation_velocity_is_null_in_every_reported_metric(self):
        result = recorded.candidate_metrics(self.case, self.notes, self.notes, self.notes)
        self.assertIsNone(result["annotation"]["pitch"]["velocity_mae"])
        self.assertIsNone(result["annotation"]["program"]["velocity_mae"])
        for field in ("before_program_parity", "after_program_parity"):
            self.assertIsNone(result["annotation_program_change"][field]["velocity_mae"])
        for engine in ("native", "upstream"):
            self.assertTrue(all(n["velocity_mae"] is None for n in result["source_instrument_quality"][engine]["pitched_by_program"]))

    def test_annotation_loss_cannot_be_hidden_by_better_upstream_program_parity(self):
        changed = [dict(n, program=73) for n in self.notes]
        result = recorded.candidate_metrics(self.case, self.notes, changed, changed)
        self.assertTrue(result["strict"]["passed"])
        self.assertTrue(result["upstream_nonregression"])
        self.assertFalse(result["annotation_nonregression"])
        self.assertFalse(recorded.candidate_gates(result)["quality"])

    def test_observed_merge_and_split_regressions_fail_independently_of_gm_labels(self):
        notes = [ev.note(i, i + .4, 60 + i, 40 if i < 2 else 42) for i in range(4)]
        case = case_for(recorded.ORDINARY_CONTROL, [dict(n, velocity=64) for n in notes])
        variants = ([dict(n, program=40) for n in notes],
                    [dict(n, program=41 if i == 1 else n["program"]) for i, n in enumerate(notes)])
        for candidate, field in zip(variants, ("merged_pairs", "split_pairs")):
            with self.subTest(field=field):
                result = recorded.candidate_metrics(case, notes, candidate, notes)
                partition = result["annotation_partition"]
                self.assertGreater(partition["after"][field], partition["before"][field])
                self.assertFalse(recorded.candidate_gates(result)["observed_partition"])

    def test_tick_pitch_velocity_or_multiplicity_change_is_not_instrument_only(self):
        variants = ([dict(self.notes[0], on=.5 + 1 / 9600), self.notes[1]],
                    [dict(self.notes[0], off=1 + 1 / 9600), self.notes[1]],
                    [dict(self.notes[0], pitch=61), self.notes[1]],
                    [dict(self.notes[0], velocity=76), self.notes[1]], self.notes[:1])
        for notes in variants:
            with self.subTest(notes=notes), self.assertRaisesRegex(ValueError, "changed"):
                recorded.candidate_metrics(self.case, self.notes, notes, self.notes)

    def test_precomputed_candidate_boolean_cannot_overrule_metric_counts(self):
        result = recorded.candidate_metrics(self.case, self.notes, self.notes, self.notes)
        result["annotation_program_change"]["worsened"] = 1
        with self.assertRaisesRegex(ValueError, "Contradictory recorded program"):
            recorded.candidate_gates(result)


class RecordedReferenceTests(unittest.TestCase):
    def test_reference_requires_bound_source_exact_dependency_versions_and_real_process_measurements(self):
        case = case_for(recorded.ORDINARY_CONTROL, [ev.note(.5, 1., 60)])
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "reference.json"
            valid = reference(case, case["truth"])
            write(path, valid)
            self.assertEqual(recorded.reference_result(path, case, process()), valid)
            mutations = [dict(input_sha256="0" * 64), dict(threads=True), dict(seconds=18.),
                         dict(engine="cached-native"), dict(dependencies=dict(recorded.DEPENDENCIES, torch="2.5.1")),
                         dict(dependencies=dict(recorded.DEPENDENCIES, numpy="2.0.0"))]
            for mutation in mutations:
                with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                    write(path, dict(valid, **mutation))
                    recorded.reference_result(path, case, process())
            write(path, valid)
            for mutation in (dict(exit_code=3), dict(timeout=True), dict(peak_rss_kib=None), dict(wall_seconds=0.)):
                with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                    recorded.reference_result(path, case, dict(process(), **mutation))


class RecordedExecutionTests(unittest.TestCase):
    """Exercise process scheduling/readback using generated native wire receipts."""
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.work = self.root / "work"
        self.evidence = self.work / "evidence"
        self.evidence.mkdir(parents=True)
        self.host, self.source = self.root / "host", self.root / "upstream"
        self.host.write_bytes(b"fixture-not-an-executable")
        self.source.mkdir()
        self.data = scope_fixture()
        self.notes = ev.inspect_native_smf(self.data[1], 17.)["notes"]
        self.cases = [case_for(name, [dict(n, velocity=64) for n in self.notes]) for name in recorded.COHORT]
        self.bindings = [dict(case=c["id"], source_sha256=c["source_sha256"], source_seconds=17.,
                              source_frames=self.data[2], source_rate=self.data[3]) for c in self.cases]
        self.frozen = dict(fixture_only=True)
        write(self.evidence / "corpus.json", self.cases)
        write(self.evidence / recorded.COHORT_NAME, self.frozen)
        write(self.evidence / "graph-verification.json", dict(passed=True))
        self.calls, self.fail_reference, self.no_result, self.corrupt_receipt, self.ordinary_mutation = [], set(), set(), set(), None
        self.produce_candidates = False
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        self.stack.enter_context(patch.object(recorded, "checked_corpus", return_value=(self.cases, self.bindings, self.frozen)))
        self.stack.enter_context(patch.object(recorded, "checked_case", side_effect=lambda case, path: self.bindings[list(recorded.COHORT).index(case["id"])]))
        self.stack.enter_context(patch.object(ev, "verify_models", return_value=[]))
        self.stack.enter_context(patch.object(recorded.subprocess, "check_output", side_effect=lambda argv, **kw: ev.SOURCE if "rev-parse" in argv else ""))
        # mido is a measured-reference environment dependency, not a unit-test
        # requirement. The independent canonical byte/lineage reader stays real.
        self.stack.enter_context(patch.object(ev, "midi_events", side_effect=lambda path, seconds: ev.inspect_native_smf(path.read_bytes(), seconds)["notes"]))
        self.stack.enter_context(patch.object(ev, "measured", side_effect=self.measured))

    def diagnostic_lines(self, forced=False):
        diagnostic = self.data[4]
        config = {field: False for field, _ in ev.EXACT_SWITCHES.values()}
        config.update(worker_cap=2, gru_batch=1, lane_panel=64, dense_kernel="wide")
        config.update(stage="models_ready", elapsed_ms=0, kernel_mode="forced" if forced else "calibrated",
                      wide_median_ns=None if forced else 100, split_median_ns=None if forced else 110)
        return [config, *diagnostic["segment_receipts"], diagnostic["stitch_receipt"],
                *[dict(row, elapsed_ms=i + 1) for i, row in enumerate(diagnostic["stages"])]]

    def measured(self, argv, evidence, label, timeout, env):
        self.calls.append((list(map(str, argv)), label, dict(env)))
        code, stdout = 0, "fixture\n"
        logs = []
        name = label.split(".", 1)[0]
        case = next(c for c in self.cases if c["id"] == name)
        if label.endswith(".reference"):
            if name in self.fail_reference:
                code = 1
            else:
                write(evidence / (name + ".reference.json"), reference(case, self.notes))
        elif label.endswith(".ordinary"):
            self.assertEqual(env["PIANINO_DETTATO_DENSE_KERNEL"], "wide")
            midi = self.data[1]
            if self.ordinary_mutation == "bytes":
                midi = midi.replace(b"fixture", b"changed")
            Path(argv[-1]).write_bytes(midi)
            logs = self.diagnostic_lines(True)
            if self.ordinary_mutation == "geometry":
                logs[1] = dict(logs[1], context=[1, self.data[2]])
            if self.ordinary_mutation == "configuration":
                logs[0]["worker_cap"] = 4
            stdout = json.dumps(dict(status="completed", engine="dettato-native", source_rate=self.data[3], segments=2, notes=len(self.notes)))
        else:
            logs = self.diagnostic_lines()
            receipt = copy.deepcopy(refuse(scope_fixture())[0])
            if self.produce_candidates:
                receipt = copy.deepcopy(scope_fixture()[0])
                receipt.update(changed_notes=0, midi_hex=self.data[1].hex())
                for link in receipt["lineage"]:
                    link["candidate_program"] = link["baseline_program"]
            if name in self.no_result:
                receipt.update(reason="no-result", drum_notes=0)
                receipt["stitch"].update(raw_rows=0, created=0, duplicates=0, continuations=0, dropped=0)
                code, stdout = 3, json.dumps(dict(status="no_notes", engine="dettato-native", notes=0))
            else:
                Path(argv[-1]).write_bytes(self.data[1])
                stdout = json.dumps(dict(status="completed", engine="dettato-native", source_rate=self.data[3], segments=2, notes=len(self.notes)))
            if name in self.corrupt_receipt:
                receipt["reason"] = "invented-unrecognized-refusal"
            logs.append(receipt)
        (evidence / (label + ".stdout.txt")).write_text(stdout, encoding="utf-8")
        (evidence / (label + ".stderr.txt")).write_text("\n".join(json.dumps(row) for row in logs) + "\n", encoding="utf-8")
        (evidence / (label + ".time.txt")).write_text("4096\n", encoding="ascii")
        receipt = process(code)
        write(evidence / (label + ".measurement.json"), receipt)
        return receipt, stdout

    def run_evaluation(self):
        with redirect_stdout(io.StringIO()):
            return recorded.evaluate(self.work, self.host, self.source, 60)

    def test_all_five_dynamic_refusals_are_measured_but_fail_every_candidate_gate(self):
        report = self.run_evaluation()
        self.assertTrue(report["measurement_complete"])
        self.assertEqual(report["measured_cases"], 5)
        self.assertEqual(len(report["candidate_refusals"]), 5)
        self.assertEqual(report["candidate_cases"], 0)
        self.assertFalse(report["candidate_quality_gate_pass"])
        self.assertTrue(report["ordinary_baseline_bytes_verified"])
        self.assertEqual(len(self.calls), 11)
        self.assertEqual(report["actual_processes"]["scope_native"]["measurement_receipts"], 5)
        self.assertTrue(all(r["scope"]["reason"] == "mixed-tuning-ratios" and r["baseline_midi_sha256"] for r in report["results"]))
        self.assertFalse(report["whole_source_feature_parity"])
        self.assertFalse(report["whole_source_f64_parity"])
        self.assertTrue(all(report[k] is False for k in recorded.FLAGS))

    def test_all_five_valid_candidates_keep_actual_midis_and_still_do_not_claim_acceptance(self):
        self.produce_candidates = True
        report = self.run_evaluation()
        self.assertTrue(report["measurement_complete"])
        self.assertTrue(report["candidate_quality_gate_pass"])
        self.assertEqual(report["candidate_cases"], 5)
        self.assertEqual(report["candidate_refusals"], [])
        for row in report["results"]:
            candidate = self.evidence / row["candidate_midi"]["file"]
            baseline = self.evidence / row["baseline_midi"]["file"]
            self.assertEqual(candidate.read_bytes(), baseline.read_bytes())
            self.assertEqual(ev.digest(candidate), row["candidate"]["midi_sha256"])
            self.assertTrue(row["scope"]["source_lineage_and_projected_coverage_verified"])
            self.assertIsNone(row["candidate"]["annotation"]["program"]["velocity_mae"])
            self.assertTrue(all(row["candidate"][k] is False for k in recorded.FLAGS))
        self.assertTrue(all(report[k] is False for k in recorded.FLAGS))

    def test_upstream_failure_does_not_skip_native_or_later_cases_and_keeps_timing(self):
        self.fail_reference.add(recorded.ORDINARY_CONTROL)
        report = self.run_evaluation()
        self.assertFalse(report["measurement_complete"])
        self.assertEqual(len(self.calls), 11)
        self.assertEqual(len(report["results"]), 5)
        self.assertEqual(report["results"][0]["reference"]["exit_code"], 1)
        self.assertEqual(report["results"][0]["native"]["peak_rss_kib"], 4096)
        self.assertTrue(all(r["measured"] for r in report["results"][1:]))

    def test_no_result_retains_refusal_and_is_never_nonempty_measurement(self):
        self.no_result.add(self.cases[2]["id"])
        report = self.run_evaluation()
        row = report["results"][2]
        self.assertFalse(report["measurement_complete"])
        self.assertFalse(row["measured"])
        self.assertEqual(row["native"]["exit_code"], 3)
        self.assertEqual(row["scope"]["reason"], "no-result")
        self.assertEqual(len(report["results"]), 5)
        self.assertEqual(len(self.calls), 11)
        self.assertFalse(row["candidate_quality_gate_pass"])

    def test_unrecognized_or_malformed_receipt_preserves_baseline_and_finishes_cohort(self):
        self.corrupt_receipt.add(self.cases[1]["id"])
        report = self.run_evaluation()
        self.assertFalse(report["results"][1]["measured"])
        self.assertIn("baseline_midi_sha256", report["results"][1])
        self.assertEqual(len(self.calls), 11)
        self.assertEqual(len(report["results"]), 5)
        self.assertTrue((self.evidence / recorded.REPORT_NAME).is_file())

    def test_ordinary_byte_mismatch_despite_identical_events_is_a_hard_failure(self):
        self.ordinary_mutation = "bytes"
        report = self.run_evaluation()
        self.assertFalse(report["measurement_complete"])
        self.assertFalse(report["ordinary_baseline_bytes_verified"])
        self.assertFalse(report["results"][0]["measured"])
        self.assertEqual(report["results"][0]["ordinary_control"]["process"]["peak_rss_kib"], 4096)
        self.assertTrue(any("baseline MIDI bytes" in failure for failure in report["results"][0]["failures"]))

    def test_ordinary_configuration_mismatch_is_not_byte_equality_proof(self):
        self.ordinary_mutation = "configuration"
        report = self.run_evaluation()
        self.assertFalse(report["ordinary_baseline_bytes_verified"])
        self.assertTrue(any("configuration differs" in failure for failure in report["results"][0]["failures"]))

    def test_oversized_process_evidence_failure_does_not_abort_later_cases(self):
        original = recorded.process_outputs
        calls = 0
        def inspect(*args):
            nonlocal calls
            calls += 1
            if calls == 1:
                raise ValueError("Oversized process evidence")
            return original(*args)
        with patch.object(recorded, "process_outputs", side_effect=inspect):
            report = self.run_evaluation()
        self.assertEqual(len(self.calls), 11)
        self.assertEqual(len(report["results"]), 5)
        self.assertFalse(report["measurement_complete"])
        self.assertTrue(all(r["measured"] for r in report["results"][1:]))

    def test_cannot_resume_or_run_second_inference_on_same_preparation(self):
        self.run_evaluation()
        count = len(self.calls)
        with self.assertRaisesRegex(ValueError, "never resumed or repeated"):
            self.run_evaluation()
        self.assertEqual(len(self.calls), count)

    def test_summary_rejects_weakened_results_and_refusal_quality_flag(self):
        report = self.run_evaluation()
        rows = report["results"]
        for changed in (rows[:-1], list(reversed(rows)), rows + rows[:1]):
            with self.subTest(count=len(changed)), self.assertRaisesRegex(ValueError, "recorded results"):
                recorded.summarize(changed)
        bad = copy.deepcopy(rows)
        bad[1]["candidate_quality_gate_pass"] = True
        with self.assertRaisesRegex(ValueError, "contradictory candidate gate"):
            recorded.summarize(bad)
        bad = copy.deepcopy(rows)
        bad[0]["ordinary_control"]["midi_sha256"] = "f" * 64
        with self.assertRaisesRegex(ValueError, "baseline bytes differ"):
            recorded.summarize(bad)


class FixedContractTests(unittest.TestCase):
    def test_production_fixed_case_names_and_existing_thresholds_are_not_fixture_overrides(self):
        self.assertEqual(list(recorded.COHORT), ["urmp-01-jupiter", "urmp-08-spring",
            "musicnet-2382-10206-1244126", "musicnet-2416-10206-1242078", "musicnet-2628-10718-1249246"])
        self.assertEqual(recorded.COHORT["urmp-01-jupiter"]["sha256"], "9601d025768ef1e41c0eecc7492c82b93d276febe9f40f6270061ba1fad8c962")
        self.assertEqual(recorded.COHORT["urmp-08-spring"]["sha256"], "c84afbc6b2c4c989229697844045a0eb202fabeff07b3ad9c92cf451917fec61")
        self.assertEqual([recorded.COHORT[name]["frames"] for name in recorded.tuning.FIXED], [1233920, 1231872, 1238528])
        self.assertEqual([recorded.COHORT[name]["notes"] for name in recorded.COHORT], [146, 204, 455, 295, 408])
        self.assertEqual(recorded.THRESHOLDS["pitch_onset_f1"], .95)
        self.assertEqual(recorded.THRESHOLDS["pitch_offset_f1"], .90)
        self.assertEqual(recorded.THRESHOLDS["program_onset_f1"], .90)
        self.assertEqual(recorded.THRESHOLDS["program_nonregression_tolerance"], 1e-9)

    def test_recorded_explicit_frame_reuse_does_not_modify_fixed_synthetic_default(self):
        expected = {"three-segments-22k": 738675, "disjoint-timbres-22k": 463050, "dual-timbres-22k": 463050}
        self.assertEqual({name: spec[1] for name, spec in scope.COHORT.items()}, expected)
        # Before the optional recorded argument, unknown IDs used the fixed
        # synthetic lookup and failed. That existing default still fails.
        case = case_for(recorded.ORDINARY_CONTROL, [])
        status = json.dumps(dict(status="completed", engine="dettato-native", source_rate=48000, segments=2, notes=0))
        with self.assertRaises(KeyError):
            scope.native_result(Path("unused"), "unused", status, Path("unused"), case, process())
        self.assertEqual(scope.ORDINARY_CONTROL, "dual-timbres-22k")


if __name__ == "__main__":
    unittest.main()
