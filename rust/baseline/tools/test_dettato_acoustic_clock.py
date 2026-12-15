"""Fixed-cohort and synthetic signal oracles, no real-data accuracy claim."""
import importlib.util
import unittest

from dettato_acoustic_clock import event_rows, onset_bank, contrast, describe, RATE, FFT_SIZES


class AcousticClockTests(unittest.TestCase):
    def test_fixed_cohort_and_duplicate_accounting(self):
        rows=[(60,.1),(60,2.),(60,2.),(64,17.),(64,19.9)]
        cohort,meta=event_rows(rows,20)
        self.assertEqual(cohort,[(60,2.),(64,17.)])
        self.assertEqual(meta,dict(input_events=5,exact_duplicate_events=1,boundary_excluded=2,cohort_events=2))

    def test_invalid_events(self):
        for rows in ([(128,2.)],[(60,float("nan"))],[(60,20.)],[(60,-1.)]):
            with self.assertRaises(ValueError):
                event_rows(rows,20)

    @unittest.skipUnless(importlib.util.find_spec("numpy"),"NumPy signal oracle runs in pinned diagnostic environment")
    def test_centered_harmonic_activity_and_constant_offset(self):
        import numpy as np
        duration=20
        samples=np.zeros((duration*RATE,2))
        events=[(60+12*(i%2),2.+i*2) for i in range(8)]
        for pitch,on in events:
            k=int(on*RATE)
            t=np.arange(RATE//3)/RATE
            envelope=np.minimum(t/.005,1)*np.minimum((t[-1]-t)/.025,1)
            signal=.5*np.sin(2*np.pi*440*2**((pitch-69)/12)*t)*envelope
            # Anti-phase stereo must not be lost by downmix cancellation.
            samples[k:k+len(t),0]+=signal
            samples[k:k+len(t),1]-=signal
        delayed=[(p,t+.12) for p,t in events]
        ids={60:0,72:1}
        for fft in FFT_SIZES:
            bank,meta=onset_bank(samples,[60,72],fft)
            self.assertEqual(meta["active_pitches"],2)
            self.assertGreater(contrast(bank,ids,events),contrast(bank,ids,delayed))
            self.assertGreater(contrast(bank,ids,delayed,-120),contrast(bank,ids,delayed))
            summary=describe(bank,ids,delayed,duration)
            self.assertGreater(summary["constant_fit"]["contrast"],summary["unshifted"])
            self.assertTrue(-180<=summary["constant_fit"]["shift_ms"]<=-60)
            self.assertTrue(all(r["test_transformed"]>r["test_unshifted"] for r in summary["cross_half_diagnostics"]))

    @unittest.skipUnless(importlib.util.find_spec("numpy"),"NumPy signal oracle runs in pinned diagnostic environment")
    def test_silence_has_no_spurious_preferred_shift(self):
        import numpy as np
        samples=np.zeros((20*RATE,1))
        bank,meta=onset_bank(samples,[60],2048)
        self.assertEqual(meta["active_pitches"],0)
        s=describe(bank,{60:0},[(60,2.),(60,12.)],20)
        self.assertEqual(s["affine_fit"],dict(shift_ms=0,drift_ppm=0,contrast=0.))
        self.assertEqual(s["unshifted"],0.)


if __name__=="__main__":
    unittest.main()
