"""Verify staged MusicNet excerpts against local WAV/CSV pairs before inference.

Optional post-run summary uses the same verified corpus. No downloads or claims
of dataset authenticity, training holdout, musical acceptance or release.
"""
import argparse
from bisect import bisect_right
from collections import defaultdict
import json
from pathlib import Path
import wave

from dettato_corpus import (MAX_NOTES, MAX_TOTAL_BYTES, digest, musicnet_audio,
                            musicnet_notes, musicnet_source, require, valid_truth)
from dettato_recording_summary import ID, SHA, LIMIT, read, summarize

RATE = 44100


def event_key(n):
    return n['on'], n['off'], n['program'], n['pitch'], n['drum'], n['velocity']


def verify_source(root, wav_dir, corpus):
    require(wav_dir.is_dir() and not wav_dir.is_symlink(), 'Expected staged WAV directory')
    require(isinstance(corpus, list) and 1 <= len(corpus) <= 64, 'Invalid corpus size')
    groups = defaultdict(list)
    hashes, ids = set(), set()
    budget = 0
    for case in corpus:
        name = case['id']
        match = ID.fullmatch(name)
        require(match is not None and name not in ids and case['file'] == name+'.wav', 'Invalid case identity')
        ids.add(name)
        track, first, last = match.group(1), int(match.group(2)), int(match.group(3))
        require(0 <= first < last <= 1800*RATE and 16*RATE < last-first <= 128*RATE,
                'Invalid source interval')
        require(case['dataset'] == 'musicnet' and case['kind'] == 'recorded'
                and case['velocity_truth'] == 'not-annotated' and case['rate'] == RATE
                and case['seconds'] == (last-first)/RATE, 'Invalid staged metadata')
        checksum = case['source_sha256']
        require(SHA.fullmatch(checksum) and checksum not in hashes, 'Invalid or duplicate excerpt hash')
        hashes.add(checksum)
        truth = case['truth']
        valid_truth(truth, case['seconds'])
        require(1 <= len(truth) <= MAX_NOTES and len({n['program'] for n in truth}) >= 2,
                'Expected annotated poly-instrument excerpt')
        wav = wav_dir / case['file']
        require(wav.is_file() and not wav.is_symlink(), 'Missing staged WAV')
        size = wav.stat().st_size
        require(44 <= size <= (last-first)*4+1024*1024, 'Invalid staged WAV size')
        budget += size
        require(budget <= MAX_TOTAL_BYTES, 'Staged WAV budget exceeded')
        groups[track].append((first, last, case, wav))
    require(len(groups) <= 10, 'Too many source recordings')
    source_hashes = set()
    proof = []
    for track, windows in sorted(groups.items()):
        windows.sort(key=lambda w: (w[0], w[1]))
        require(all(a[1] <= b[0] for a, b in zip(windows, windows[1:])), 'Overlapping excerpts')
        audio, labels = musicnet_source(root, track)
        audio_hash, labels_hash = digest(audio), digest(labels)
        require(audio_hash not in source_hashes, 'Duplicate original audio bytes across track IDs')
        source_hashes.add(audio_hash)
        receipts = []
        with musicnet_audio(audio) as (channels, total, conversion, read_pcm):
            require(windows[-1][1] <= total <= 1800*RATE, 'Excerpt outside original clock')
            ends = [w[1] for w in windows]
            expected = [[] for _ in windows]
            for on, off, program, pitch in musicnet_notes(labels, total):
                i = bisect_right(ends, on)
                if i == len(windows) or windows[i][0] >= off:
                    continue
                first, last, _, _ = windows[i]
                require(first <= on < off <= last, 'Excerpt cuts an annotated note')
                require(len(expected[i]) < MAX_NOTES, 'Too many annotated notes')
                expected[i].append(((on-first)/RATE, (off-first)/RATE, program, pitch, False, 64))
            for i, (first, last, case, wav) in enumerate(windows):
                require(sorted(expected[i]) == sorted(map(event_key, case['truth'])), 'Original CSV truth differs')
                checksum = case['source_sha256']
                require(digest(wav) == checksum, 'Staged WAV hash differs')
                with wave.open(str(wav), 'rb') as staged:
                    require(staged.getparams()[:5] == (channels, 2, RATE, last-first, 'NONE'),
                            'Staged WAV geometry differs')
                    for pos in range(first, last, 8192):
                        count = min(8192, last-pos)
                        require(staged.readframes(count) == read_pcm(pos, count), 'Staged PCM differs from original')
                require(digest(wav) == checksum, 'Staged WAV changed while verifying')
                receipts.append(dict(id=case['id'], first_frame=first, last_frame=last,
                                     excerpt_sha256=checksum, notes=len(expected[i])))
        require(digest(audio) == audio_hash and digest(labels) == labels_hash, 'Original pair changed while verifying')
        proof.append(dict(track=track, source_audio_sha256=audio_hash, source_labels_sha256=labels_hash,
                          source_frames=total, conversion=conversion, channels=channels, windows=receipts))
    return dict(schema='pianino-dettato-musicnet-source-proof-v1', local_pairs_verified=True,
                source_recordings=len(groups), excerpts=len(corpus), recordings=proof,
                official_source_authenticity_verified=False, heldout_confirmed=False,
                real_recordings_accepted=False, release_accepted=False)


def bounded_read(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= LIMIT,
            'Invalid evidence JSON')
    checksum = digest(path)
    return read(path), checksum


def evaluate_verified(root, work, post=False):
    corpus_path = work / 'evidence' / 'corpus.json'
    corpus, checksum = bounded_read(corpus_path)
    proof = verify_source(root, work / 'corpus', corpus)
    require(digest(corpus_path) == checksum, 'Corpus JSON changed while verifying')
    proof['corpus_json_sha256'] = checksum
    if not post:
        return proof
    path = work / 'evidence' / 'long-evaluation.json'
    evaluation, evaluation_hash = bounded_read(path)
    result = summarize(corpus, evaluation)
    require(digest(path) == evaluation_hash, 'Evaluation JSON changed while summarizing')
    result['source_identity'] = 'verified-local-wav-csv-pairs-and-excerpt-pcm'
    result['source_proof'] = proof
    result['evaluation_json_sha256'] = evaluation_hash
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('action', choices=('verify', 'summarize'))
    p.add_argument('--piece', type=Path, required=True)
    p.add_argument('--work', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    a = p.parse_args()
    result = evaluate_verified(a.piece, a.work, a.action == 'summarize')
    payload = json.dumps(result, indent=2, allow_nan=False, sort_keys=True) + '\n'
    with a.output.open('x', encoding='utf-8') as stream:
        stream.write(payload)
    if a.action == 'summarize' and not result['complete']:
        raise SystemExit(2)


if __name__ == '__main__':
    main()
