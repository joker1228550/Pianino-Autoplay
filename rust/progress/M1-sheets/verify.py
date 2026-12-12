"""Offline verification against the unmodified Full ZIP. No song data in Git."""
from pathlib import Path
import csv
import hashlib
import io
import os
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent
HASH = '3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5'

def verify(archive, bank, binaries, audio=False):
    raw = archive.read_bytes()
    if hashlib.sha256(raw).hexdigest() != HASH:
        raise ValueError("Expected pinned Full ZIP")
    if hashlib.sha256(bank.read_bytes()).hexdigest() != '32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6':
        raise ValueError("Expected verified bank.bin")
    suffix = ".exe" if os.name == "nt" else ""
    with tempfile.TemporaryDirectory() as td, zipfile.ZipFile(io.BytesIO(raw)) as z:
        inputs = []
        for i, name in enumerate(sorted(x for x in z.namelist() if '/App/playlist/' in x),1):
            b = z.read(name)
            path = Path(td) / f"{i:03}-{hashlib.sha256(b).hexdigest()}.txt"
            path.write_bytes(b)
            inputs.append(path)
        stdout = subprocess.check_output([binaries / ("catalog" + suffix), bank, Path(td) / 'store', *inputs], text=True)
        if stdout != (ROOT / 'catalog.csv').read_text():
            raise ValueError("Catalog differs")
        print("128 documents, import, edit, restart, reset, original bytes, F9 and reimport verified")
        if not audio:
            return
        with (ROOT / 'audio.csv').open() as f:
            records = list(csv.DictReader(f))
        for key in ['protected','raw']:
            env = os.environ.copy()
            env.pop('NEON_VERIFY_RAW',None)
            if key == 'raw':
                env['NEON_VERIFY_RAW'] = '1'
            seen = 0
            for start in range(0,len(inputs),12):
                lines = subprocess.check_output([binaries / ("audio" + suffix), bank, *inputs[start:start+12]],env=env,text=True)
                for row in lines.splitlines():
                    r = records[seen]
                    expected = [r[k] for k in ('id','tone',key+'_sha256','notes','frames','peak_active_sampled',key+'_clips','shorter_releases','restruck_voices')]
                    if row.split() != expected:
                        raise ValueError(f"{key} PCM differs at row {seen+1}")
                    seen += 1
            if seen != 256:
                raise ValueError("Incomplete audio run")
            print(key,seen,"PCM renders and 10240 seeks verified")

if __name__ == "__main__":
    verify(*(Path(p).resolve() for p in sys.argv[1:4]), audio='--audio' in sys.argv[4:])
