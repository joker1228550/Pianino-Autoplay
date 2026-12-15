"""Generated WAV/CSV and evaluator receipts, never evidence of real inference."""
import copy
import hashlib
import json
from pathlib import Path
import shutil
import tempfile
import unittest
import wave

from dettato_corpus import digest, import_musicnet, read_manifest, stage_corpus, write_json
from dettato_musicnet_verified import evaluate_verified, verify_source
from test_dettato_recording_summary import row

RATE = 44100
HEADER = 'start_time,end_time,instrument,note,start_beat,end_beat,note_value\n'


class MusicNetProofTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.piece = self.root / 'musicnet'
        (self.piece / 'test_data').mkdir(parents=True)
        (self.piece / 'test_labels').mkdir()
        self.work = self.root / 'work'
        self.work.mkdir()
        (self.work / 'evidence').mkdir()
        self.audio = self.piece / 'test_data' / '1000.wav'
        self.labels = self.piece / 'test_labels' / '1000.csv'
        with wave.open(str(self.audio), 'wb') as w:
            w.setparams((1, 2, RATE, 0, 'NONE', 'not compressed'))
            w.writeframes(b'\x01\x02' * (20*RATE) + b'\x03\x04' * (20*RATE))
        self.labels.write_text(HEADER + ''.join(f'{n},{n+1000},{p},{k},0,1,Quarter\n'
                               for n,p,k in ((0,1,60),(RATE,41,64),(RATE,41,64),
                                             (20*RATE,1,62),(21*RATE,41,66))), encoding='ascii')
        prepared = []
        for i in range(2):
            dest = self.root / f'import-{i}'
            import_musicnet(self.piece, dest, '1000', i*20*RATE, (i+1)*20*RATE)
            prepared += read_manifest(dest/'corpus.json', True)
        stage_corpus(self.work, prepared, True)
        self.corpus = [item[2] for item in prepared]
        self.wav_dir = self.work / 'corpus'

    def test_importer_roundtrip(self):
        p = evaluate_verified(self.piece, self.work)
        self.assertTrue(p['local_pairs_verified'])
        self.assertEqual(p['source_recordings'], 1)
        self.assertEqual(p['excerpts'], 2)
        self.assertEqual(p['recordings'][0]['source_audio_sha256'], digest(self.audio))
        self.assertEqual(p['recordings'][0]['source_labels_sha256'], digest(self.labels))
        self.assertEqual([w['notes'] for w in p['recordings'][0]['windows']], [3,2])
        self.assertFalse(p['official_source_authenticity_verified'])
        self.assertFalse(p['release_accepted'])
        self.assertEqual(verify_source(self.piece,self.wav_dir,self.corpus),
                         verify_source(self.piece,self.wav_dir,list(reversed(self.corpus))))

    def test_staged_corpus_byte_identity_is_platform_independent(self):
        path = self.work / 'evidence' / 'corpus.json'
        data = path.read_bytes()
        expected = (json.dumps(self.corpus, indent=2, ensure_ascii=False, allow_nan=False) + '\n').encode('utf-8')
        self.assertEqual(data, expected)
        self.assertNotIn(b'\r\n', data)
        proof = evaluate_verified(self.piece, self.work)
        self.assertEqual(proof['corpus_json_sha256'], hashlib.sha256(expected).hexdigest())
        # The same JSON semantics are insufficient for a byte-bound proof.
        crlf = expected.replace(b'\n', b'\r\n')
        self.assertEqual(json.loads(crlf), self.corpus)
        self.assertNotEqual(hashlib.sha256(crlf).hexdigest(), proof['corpus_json_sha256'])

    def test_verified_summary(self):
        results = []
        for c in self.corpus:
            n = len(c['truth'])
            pitched = [row(sum(x['program']==p for x in c['truth']),0,0,p) for p in (0,40)]
            result = dict(program_metrics=row(n,0,0), pitched_by_program=pitched)
            results.append(dict(case=c['id'], source_sha256=c['source_sha256'],
                                source_seconds=c['seconds'], kind='recorded', measured=True,
                                native_truth=row(n,0,0), reference_truth=row(n,0,0),
                                source_instrument_quality=dict(dataset='musicnet',velocity_truth='not-annotated',
                                    heldout_confirmed=False, native=result, upstream=result)))
        path = self.work/'evidence'/'long-evaluation.json'
        evaluation = dict(schema='pianino-dettato-long-evaluation-v1', results=results, diagnostic_pass=True)
        write_json(path, evaluation)
        r = evaluate_verified(self.piece,self.work,True)
        self.assertTrue(r['complete'])
        self.assertEqual(r['source_identity'],'verified-local-wav-csv-pairs-and-excerpt-pcm')
        self.assertEqual(r['aggregate']['native_program']['micro']['onset_f1'],1)
        self.assertEqual(r['evaluation_json_sha256'],digest(path))
        results[0]['measured'] = False
        path.unlink()
        write_json(path,evaluation)
        partial = evaluate_verified(self.piece,self.work,True)
        self.assertFalse(partial['complete']); self.assertEqual(partial['aggregate'],{})

    def test_missing_duplicate_annotation(self):
        c = copy.deepcopy(self.corpus)
        c[0]['truth'].pop()
        with self.assertRaisesRegex(ValueError,'Original CSV truth differs'):
            verify_source(self.piece,self.wav_dir,c)

    def test_cut_note(self):
        with self.labels.open('a',encoding='ascii') as f:
            f.write(f'{20*RATE-1},{20*RATE+1},1,60,0,1,Quarter\n')
        with self.assertRaisesRegex(ValueError,'cuts an annotated note'):
            verify_source(self.piece,self.wav_dir,self.corpus)

    def test_rehashed_tampered_pcm(self):
        c = copy.deepcopy(self.corpus)
        path = self.wav_dir/c[0]['file']
        with path.open('r+b') as f:
            f.seek(44); f.write(b'\x99\x99')
        c[0]['source_sha256'] = digest(path)
        with self.assertRaisesRegex(ValueError,'PCM differs'):
            verify_source(self.piece,self.wav_dir,c)

    def test_tampered_original_audio(self):
        with self.audio.open('r+b') as f:
            f.seek(44); f.write(b'\x99\x99')
        with self.assertRaisesRegex(ValueError,'PCM differs'):
            verify_source(self.piece,self.wav_dir,self.corpus)

    def test_duplicate_original_under_new_id(self):
        shutil.copyfile(self.audio,self.piece/'test_data'/'2000.wav')
        shutil.copyfile(self.labels,self.piece/'test_labels'/'2000.csv')
        c = copy.deepcopy(self.corpus)
        old = c[1]['file']
        c[1]['id'] = c[1]['id'].replace('1000','2000',1)
        c[1]['file'] = c[1]['id']+'.wav'
        shutil.copyfile(self.wav_dir/old,self.wav_dir/c[1]['file'])
        with self.assertRaisesRegex(ValueError,'Duplicate original audio'):
            verify_source(self.piece,self.wav_dir,c)

    def test_overlap(self):
        c = copy.deepcopy(self.corpus)
        old = c[1]['file']
        c[1]['id'] = f'musicnet-1000-{10*RATE}-{30*RATE}'
        c[1]['file'] = c[1]['id']+'.wav'
        shutil.copyfile(self.wav_dir/old,self.wav_dir/c[1]['file'])
        with self.assertRaisesRegex(ValueError,'Overlapping excerpts'):
            verify_source(self.piece,self.wav_dir,c)

    def test_wrong_source_hash(self):
        c = copy.deepcopy(self.corpus)
        c[0]['source_sha256'] = '0'*64
        with self.assertRaisesRegex(ValueError,'WAV hash differs'):
            verify_source(self.piece,self.wav_dir,c)


if __name__ == '__main__':
    unittest.main()
