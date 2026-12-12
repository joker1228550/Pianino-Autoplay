"""Test-only PCM comparison. No playback, recording or access to other folders."""
from array import array
from hashlib import sha256
import json
import os
from pathlib import Path
import sys
import wave


def inspect(directory):
    streams = []
    digest = {}
    for label in ('neon-etude', 'part', 'guide'):
        path = directory / (label + '.wav')
        if path.stat().st_size != 44 + 843633 * 2:
            raise ValueError(f"invalid length of {label}")
        with wave.open(str(path), 'rb') as w:
            if (w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()) != (1, 2, 44100, 843633):
                raise ValueError(f"wrong format of {label}")
            pcm = array('h', w.readframes(843633))
            if sys.byteorder == 'big':
                pcm.byteswap()
            if len(pcm) != 843633 or not any(pcm):
                raise ValueError(f"empty or incomplete audio in {label}")
        streams.append(pcm)
        digest[label] = sha256(path.read_bytes()).hexdigest()
    full, auto, guide = streams
    if len(set(digest.values())) != 3:
        raise ValueError("duplicate stem")
    # Each stem is rounded to signed 16-bit PCM independently.
    errors = [abs(a - b - c) for a,b,c in zip(full, auto, guide, strict=True)]
    if max(errors) > 1:
        raise ValueError(f"reconstruction error {max(errors)} exceeds one PCM step")
    return dict(schema="pianino.m1.practice.v1", commit=os.environ.get("GITHUB_SHA"),
                level="easy", sample_rate=44100, frames=len(full), sha256=digest,
                max_difference=max(errors), exact_samples=errors.count(0),
                one_step_samples=errors.count(1))


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    receipt = inspect(folder)
    (folder/'stems.json').write_text(json.dumps(receipt, indent=2)+'\n', encoding='utf-8')
    print("M1_PRACTICE_PASS", receipt)
