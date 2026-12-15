"""Generated receipts only, not actual MusicNet inference."""
import copy
import hashlib
import unittest
from dettato_recording_summary import summarize


def row(t, fp, fn, program=None):
    result = dict(reference=t+fn, predicted=t+fp, matched=t, false_positive=fp, missed=fn, velocity_mae=None)
    if program is not None:
        result['program'] = program
    return result


def fixture():
    corpus, receipts = [], []
    for track, first, n, good, drums in [('1000',0,2,2,1), ('1000',882000,2,2,0), ('2000',0,20,0,0)]:
        name = f'musicnet-{track}-{first}-{first+882000}'
        checksum = hashlib.sha256(name.encode()).hexdigest()
        truth = [dict(program=i%2, pitch=60, drum=False, on=i/10, off=i/10+.05) for i in range(n)]
        case = dict(id=name, source_sha256=checksum, seconds=20., rate=44100, kind='recorded',
                    dataset='musicnet', velocity_truth='not-annotated', truth=truth)
        corpus.append(case)
        native = dict(program_metrics=row(good,drums,n-good),
                      pitched_by_program=[row(good//2,0,(n-good)//2,p) for p in (0,1)])
        upstream = dict(program_metrics=row(n,0,0), pitched_by_program=[row(n//2,0,0,p) for p in (0,1)])
        receipts.append(dict(case=name, source_sha256=checksum, source_seconds=20., kind='recorded',
                             measured=True, native_truth=row(good,drums,n-good), reference_truth=row(n,0,0),
                             source_instrument_quality=dict(dataset='musicnet',velocity_truth='not-annotated',
                                 heldout_confirmed=False,native=native,upstream=upstream)))
    return corpus, dict(schema='pianino-dettato-long-evaluation-v1',results=receipts,diagnostic_pass=False)


class RecordingSummaryTests(unittest.TestCase):
    def test_weighting(self):
        c,e=fixture(); s=summarize(c,e)
        self.assertTrue(s['complete']); self.assertEqual(s['source_recording_ids'],2)
        self.assertAlmostEqual(s['aggregate']['native_program']['micro']['onset_f1'],8/29)
        self.assertAlmostEqual(s['aggregate']['native_program']['recording_macro_f1'],4/9)
        self.assertEqual(s['false_drum_predictions']['native'],1)
        self.assertEqual(s['aggregate']['upstream_program']['micro']['onset_f1'],1)
        self.assertFalse(s['release_accepted']); self.assertFalse(s['heldout_confirmed'])

    def test_partial(self):
        c,e=fixture(); e['results'][0]['measured']=False
        s=summarize(c,e); self.assertFalse(s['complete']); self.assertEqual(s['measured_excerpts'],2)
        self.assertEqual(s['aggregate'],{}); self.assertEqual(s['per_recording'],{})
        self.assertEqual(s['per_program'],{}); self.assertEqual(len(s['failed_cases']),1)

    def test_missing_receipt(self):
        c,e=fixture(); e['results'].pop()
        with self.assertRaises(ValueError): summarize(c,e)

    def test_duplicate_hash(self):
        c,e=fixture(); c[1]['source_sha256']=c[0]['source_sha256']; e['results'][1]['source_sha256']=c[0]['source_sha256']
        with self.assertRaises(ValueError): summarize(c,e)

    def test_overlapping(self):
        c,e=fixture(); name='musicnet-1000-441000-1323000'; c[1]['id']=name; e['results'][1]['case']=name
        with self.assertRaises(ValueError): summarize(c,e)

    def test_wrong_receipt(self):
        c,e=fixture(); e['results'][0]['source_sha256']='0'*64
        with self.assertRaises(ValueError): summarize(c,e)

    def test_unbalanced(self):
        c,e=fixture(); e['results'][0]['native_truth']['matched']=1
        with self.assertRaises(ValueError): summarize(c,e)

    def test_missing_program(self):
        c,e=fixture(); e['results'][0]['source_instrument_quality']['native']['pitched_by_program'].pop()
        with self.assertRaises(ValueError): summarize(c,e)

    def test_program_totals(self):
        c,e=fixture(); p=e['results'][0]['source_instrument_quality']['native']['pitched_by_program'][0]
        p.update(matched=0, missed=1, false_positive=1)
        with self.assertRaises(ValueError): summarize(c,e)

    def test_unknown_velocity(self):
        c,e=fixture(); e['results'][0]['source_instrument_quality']['native']['pitched_by_program'][0]['velocity_mae']=0
        with self.assertRaises(ValueError): summarize(c,e)

    def test_deterministic(self):
        c,e=fixture(); a=summarize(c,e); e['results'].reverse(); c.reverse()
        self.assertEqual(a,summarize(c,e))


if __name__=='__main__':
    unittest.main()
