"""Fail-closed original-weight historical expanded-recording acceptance oracles."""
import copy
import tempfile
from pathlib import Path
import unittest

from dettato_cross_platform import midi_fingerprints
from dettato_eval import LOCK
from dettato_frontend_extension import FIXED, TRUTH
from dettato_frontend_inference_study import HISTORICAL_POLICY, quality, quality_nonregression
from dettato_historical_expanded import (PREVIOUS, NEW, POLICIES, SCHEMA, Progress,
                                         checked_platform, quality_failures, review)
from dettato_cross_os_proof import PRIOR_CORPUS


def predicted_note(on=.1, off=.4):
    return dict(on=on, off=off, pitch=60, program=0, drum=False, velocity=80)


def fake_row(case, policy, platform):
    _, rate, frames, midi = FIXED[case]
    notes = [predicted_note()]
    truth = [predicted_note(.05 + .02*i, .05 + .02*i + .15)
             for i in range(TRUTH[case])]
    q = quality(dict(truth=truth, velocity_truth="not-annotated"), notes)
    f = midi_fingerprints(dict(notes=notes, end_tick=round(frames*9600/rate),
                               ppq=4800, tempo_us=500000, tracks=[dict(program=0)]))
    segments = (frames+16*rate-1)//(16*rate)
    batches = [dict(segment=i, phase=phase, count=1, lineage="a"*64,
                    onsets="b"*64, offsets="c"*64, confidence="d"*64)
               for i in range(1, segments+1)
               for phase in ("transcriber","evidence","grouper_input")]
    return dict(schema="pianino-dettato-frontend-inference-v1", policy=policy,
                frames=frames, rate=rate, segments=segments, notes=1,
                dense_kernel="wide", trace=batches,
                stitched=dict(count=1, lineage="a"*64, onsets="b"*64, offsets="c"*64),
                midi_sha256=midi, midi_fingerprints=f, quality=q,
                checkpoint=False, writes=False, activation=False,
                process=dict(exit_code=0, timeout=False, wall_seconds=12.,
                             peak_rss_kib=250,
                             peak_memory_metric="windows-peak-working-set" if platform == "windows"
                             else "linux-gnu-time-max-rss", peak_memory_final_read=True))


def fake_platform(platform):
    results = []
    for name in NEW:
        a, b = (fake_row(name, policy, platform) for policy in POLICIES)
        results.append(dict(case=name, source_sha256=FIXED[name][0],
                            policies={POLICIES[0]:a, POLICIES[1]:b},
                            native_historical_exact=True, candidate_historical_exact=True,
                            identity_except_offset=True, offset_delta=dict(
                                notes=1, changed_offsets=0, max_abs_ticks=0,
                                sum_abs_ticks=0, ambiguous_identity_groups=0),
                            quality_nonregression=True, quality_failures=[]))
    return dict(schema=SCHEMA, platform=platform, commit="e"*40,
                host_sha256="a"*64, source_proof_sha256="b"*64,
                model_lock_sha256=LOCK, corpus_sha256=PRIOR_CORPUS,
                complete=True, results=results, raw_midi_retained=False,
                heldout_confirmed=False, historical_policy_promoted=False,
                production_dispatch_changed=False, promoted=False, release_accepted=False)


def prior():
    return dict(reference_commit=PREVIOUS,
                original_weight_historical_midi_exact_both=True,
                original_weight_quality_nonregression_both=False,
                original_weight_quality_failures={
                    "linux":[], "windows":[{"scope":"pitch", "metric":"offset_mae_ms",
                                            "native":50., "candidate":51.}]},
                same_commit_as_new=False)


class HistoricalExpandedOracles(unittest.TestCase):
    def test_full_additional_cohort_does_not_waive_known_2628_refusal(self):
        linux, windows = fake_platform("linux"), fake_platform("windows")
        result = review(linux, windows, prior())
        self.assertEqual(len(result["additional_recordings"]), 2)
        self.assertTrue(result["additional_strict_gate"])
        self.assertFalse(result["full_three_recording_quality_accepted"])
        self.assertFalse(result["same_commit_full_three_recording_gate"])
        self.assertFalse(result["automatic_dispatch_changed"])
        self.assertFalse(result["release_accepted"])

    def test_strict_regression_witness_never_rounded_away(self):
        reference = dict(truth=[predicted_note()], velocity_truth="not-annotated")
        a = quality(reference, [predicted_note()])
        b = quality(reference, [predicted_note(.1, .5)])
        self.assertFalse(quality_nonregression(a, b))
        self.assertTrue(quality_failures(a, b))
        self.assertFalse(quality_failures(a, a))
        bad = copy.deepcopy(a)
        bad["program"]["offset_mae_ms"] = (a["program"]["offset_mae_ms"] or 0.) + 1e-9
        errors = quality_failures(a, bad)
        self.assertTrue(any(row["metric"] == "offset_mae_ms" for row in errors))

    def test_source_policy_quality_and_release_forgery_refused(self):
        for path, value in (
            (("results",0,"source_sha256"),"0"*64),
            (("results",0,"policies",HISTORICAL_POLICY,"policy"),"portable"),
            (("results",0,"quality_nonregression"),False),
            (("results",0,"candidate_historical_exact"),False),
            (("results",0,"policies",HISTORICAL_POLICY,"midi_sha256"),"0"*64),
            (("release_accepted",),True),
            (("complete",),False),
        ):
            result = fake_platform("linux")
            item = result
            for key in path[:-1]:
                item = item[key]
            item[path[-1]] = value
            with self.subTest(path=path), self.assertRaises(ValueError):
                checked_platform(result, "linux")

    def test_cross_os_exact_midi_cannot_claim_different_instruments_or_scores(self):
        linux, windows = fake_platform("linux"), fake_platform("windows")
        windows["results"][0]["policies"][HISTORICAL_POLICY]["midi_fingerprints"]["all_events"] = "f"*64
        with self.assertRaises(ValueError):
            review(linux, windows, prior())
        windows = fake_platform("windows")
        windows["results"][0]["policies"][HISTORICAL_POLICY]["quality"]["pitch"]["offset_mae_ms"] += .001
        with self.assertRaises(ValueError):
            review(linux, windows, prior())

    def test_previous_refusal_cannot_be_claimed_as_accepted(self):
        old = prior()
        old["original_weight_quality_nonregression_both"] = True
        with self.assertRaises(ValueError):
            review(fake_platform("linux"), fake_platform("windows"), old)

    def test_partial_progress_unique_and_never_a_resume_signal(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)/"progress"
            progress = Progress(p, "linux", "b"*64, PRIOR_CORPUS)
            row = fake_row(NEW[0], HISTORICAL_POLICY, "linux")
            progress.record(NEW[0], HISTORICAL_POLICY, row)
            self.assertFalse((p/"identity.json").read_text().find('"complete": false') == -1)
            self.assertNotIn("midi_hex", (p/(NEW[0]+".historical-log.json")).read_text())
            with self.assertRaises(FileExistsError):
                progress.record(NEW[0], HISTORICAL_POLICY, row)
            with self.assertRaises(FileExistsError):
                Progress(p, "linux", "b"*64, PRIOR_CORPUS)

    def test_incomplete_previous_research_binding_refused(self):
        linux = fake_platform("linux")
        windows = fake_platform("windows")
        windows["commit"] = "c"*40
        with self.assertRaises(ValueError):
            review(linux, windows, prior())


if __name__ == "__main__":
    unittest.main()
