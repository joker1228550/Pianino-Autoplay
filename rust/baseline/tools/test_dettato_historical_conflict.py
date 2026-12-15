"""Quality-gate contradiction oracles using synthetic receipts, never weights."""
import copy
import unittest

from dettato_cross_platform import REAL_CASE, midi_fingerprints
from dettato_frontend_inference_study import (
    HISTORICAL_POLICY, FIXED, quality, quality_nonregression, offset_delta)
from dettato_historical_conflict import strict_conflict
from test_dettato_frontend_inference_study import historical_fixture


def record_for_host():
    linux, windows = historical_fixture("linux"),historical_fixture("windows")
    _, rate, frames, _ = FIXED[REAL_CASE]
    total=round(frames*9600/rate)
    truth=[]
    historical=[]
    for i in range(407):
        start=(480+500*i)/9600.
        end=(720+500*i)/9600.
        t=dict(on=start,off=end,pitch=60,program=0,drum=False,velocity=80)
        historical.append(t)
        truth.append(dict(t, off=(721+500*i)/9600. if i==0 else end))
    truth.append(dict(on=25.,off=25.05,pitch=64,program=0,drum=False,velocity=80))
    windows_native=copy.deepcopy(historical)
    windows_native[0]["off"]=truth[0]["off"]
    q_source=dict(truth=truth,velocity_truth="not-annotated")

    def fingerprint(notes):
        return midi_fingerprints(dict(
            notes=notes,end_tick=total,ppq=4800,tempo_us=500000,
            tracks=[dict(program=0)]))

    f_hist=fingerprint(historical)
    f_win=fingerprint(windows_native)
    q_hist=quality(q_source,historical)
    q_win=quality(q_source,windows_native)
    assert not quality_nonregression(q_win,q_hist), "Generated regression must be strict"
    for platform, report in (("linux",linux),("windows",windows)):
        local=next(x for x in report["results"] if x["case"]==REAL_CASE)
        for policy in ("native", HISTORICAL_POLICY):
            data=local["policies"][policy]
            native=platform=="windows" and policy=="native"
            data["notes"]=407
            data["stitched"]["count"]=407
            data["midi_fingerprints"]=copy.deepcopy(f_win if native else f_hist)
            data["quality"]=copy.deepcopy(q_win if native else q_hist)
            # Mocked MIDI SHA comes from previously pinned fixtures.
            # Parser/quality projections are real, not inferred from the SHA.
        local["offset_delta"]=offset_delta(
            dict(notes=windows_native if platform=="windows" else historical),
            dict(notes=historical))
        local["quality_nonregression"]=quality_nonregression(
            local["policies"]["native"]["quality"],
            local["policies"][HISTORICAL_POLICY]["quality"])
    return linux,windows


class StrictHistoricalConflictTests(unittest.TestCase):
    def test_conditional_exact_midi_and_quality_conflict_is_reported(self):
        l,w=record_for_host()
        r=strict_conflict(l,w)
        self.assertTrue(r["historical_midi_both_os"])
        self.assertTrue(r["strict_windows_candidate_regression"])
        self.assertEqual(r["offset_tick_difference"]["changed_offsets"],1)
        self.assertTrue(any(x["metric"]=="offset_mae_ms" for x in r["windows_quality_failures"]))
        self.assertFalse(r["matching_historical_midi_and_strict_same_host_nonregression_simultaneously_satisfied"])
        self.assertTrue(r["diagnosis_conditional_on_this_source_truth_and_unmodified_quality_gate"])
        self.assertFalse(r["root_cause_proven"])
        self.assertFalse(r["threshold_relaxed"])
        self.assertFalse(r["release_accepted"])

    def test_no_old_windows_tick_difference_means_no_conflict_claim(self):
        l,w=record_for_host()
        r=next(x for x in w["results"] if x["case"]==REAL_CASE)
        r["offset_delta"]["changed_offsets"]=0
        with self.assertRaises(ValueError):
            strict_conflict(l,w)

    def test_bad_source_historical_midi_and_same_midi_quality_refused(self):
        for field,change in (
            ("source_sha256","0"*64),
            ("candidate_historical_exact",False),
        ):
            l,w=record_for_host()
            record=next(x for x in w["results"] if x["case"]==REAL_CASE)
            record[field]=change
            with self.subTest(field=field),self.assertRaises(ValueError):
                strict_conflict(l,w)
        l,w=record_for_host()
        record=next(x for x in w["results"] if x["case"]==REAL_CASE)
        record["policies"][HISTORICAL_POLICY]["quality"]["pitch"]["offset_mae_ms"]+=.01
        with self.assertRaises(ValueError):
            strict_conflict(l,w)

    def test_without_quality_regression_does_not_invent_failure(self):
        l,w=record_for_host()
        record=next(x for x in w["results"] if x["case"]==REAL_CASE)
        record["quality_nonregression"]=True
        with self.assertRaises(ValueError):
            strict_conflict(l,w)


if __name__ == "__main__":
    unittest.main()
