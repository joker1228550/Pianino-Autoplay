"""Rebuild and verify private SMF exports in a temporary directory."""
import argparse
import base64
import csv
from decimal import Decimal
import gzip
from hashlib import sha256
from io import BytesIO, StringIO
import json
import math
import os
from pathlib import Path
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
import wave
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
FULL = '3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5'
APP = 'Pianino_Studio_3.18.7_Neon/App/'
EXE = '.exe' if os.name == 'nt' else ''


def number(data):
    total = 0
    for pos in range(4):
        byte = next(data)
        assert pos or byte != 128
        total = total * 128 + (byte & 127)
        if byte < 128:
            return total
    raise ValueError('VLQ longer than four bytes')


def reference(raw, stream):
    header, body = raw.decode('utf-8-sig').split('\n', 1)
    assert header.rstrip() == 'Version: 3.2'
    doc = json.loads(body, parse_float=Decimal)
    if stream == 'MidiEvents':
        events = [(e['TimeMs'], e['Status'], e['Data1'], e['Data2'], e.get('TrackIndex', -1))
                  for e in doc['MidiEvents']]
        return sorted(events, key=lambda e: e[0]), doc['DurationMs']
    assert stream == 'SourceData'
    workspace = doc['MusicWorkspace']
    payload = gzip.decompress(base64.b64decode(workspace['SourceData'], validate=True))
    tag, count = struct.unpack_from('<4sI', payload)
    assert tag == b'MSW1' and len(payload) == 8 + count * 15
    return list(struct.iter_unpack('<dBBBi', payload[8:])), workspace['SourceDurationMs']


def compare(raw, smf, row):
    expected, duration = reference(raw, row['stream'])
    assert struct.unpack('>4sIHHH4sI', smf[:22]) == (b'MThd', 6, 0, 1, 25000, b'MTrk', len(smf)-22)
    data = iter(smf[22:])
    tick = tempo = n = equal = attacks = zero = 0
    worst = Decimal(0)
    ids = None
    previous = None
    while True:
        delta = number(data)
        tick += delta
        status = next(data)
        if status == 255:
            kind = next(data)
            payload = bytes(next(data) for _ in range(number(data)))
            if kind == 81:
                assert tick == tempo == 0 and len(payload) == 3
                tempo = int.from_bytes(payload, 'big')
                assert tempo == 500000
            elif kind == 127:
                assert ids is None and n == 0 and payload[:7] == b'\x7dPNTR01'
                assert len(payload) == 7 + 2 * len(expected) and max(payload) < 128
                ids = [a * 128 + b - 1 for a, b in struct.iter_unpack('BB', payload[7:])]
            elif kind == 47:
                assert not payload and next(data, None) is None
                end_error = abs(Decimal(duration) * 1000 - tick * 20)
                assert end_error <= 10 and tick * 20 == int(row['smf_us'])
                break
            else:
                raise ValueError('Unexpected metadata in this corpus')
            continue
        assert 128 <= status <= 239 and tempo == 500000
        message = (status, next(data), 0 if status >> 4 in (12, 13) else next(data),
                   -1 if ids is None else ids[n])
        time, *source = expected[n]
        assert message == tuple(source)
        err = abs(Decimal(time) * 1000 - tick * 20)
        assert err <= 10
        worst = max(worst, err)
        if status >> 4 == 9:
            if message[2] == 0:
                zero += 1
            else:
                attacks += 1
        equal += previous == time
        previous = time
        n += 1
    assert n == len(expected) == int(row['messages']) and attacks == int(row['notes'])
    return dict(input_sha256=sha256(raw).hexdigest(), smf_sha256=sha256(smf).hexdigest(),
                smf_bytes=len(smf), equal_pairs=equal, silent_note_on=zero,
                max_event_error_us=f'{worst:.6f}', eot_error_us=f'{end_error:.6f}',
                trailing_us=delta*20)


def profile_audio(probe, bank, midi, stream):
    target = midi.with_suffix('.wav')
    run = subprocess.check_output([probe, bank, midi, target], text=True)
    assert 'clipped=0 ' in run
    with wave.open(str(target)) as w:
        assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (44100, 1, 2)
        samples = [s for s, in struct.iter_unpack('<h', w.readframes(w.getnframes()))]
    rms = math.sqrt(sum(s*s for s in samples) / len(samples)) / 32768
    assert 0 < rms < 1
    return dict(stream=stream, wav_sha256=sha256(target.read_bytes()).hexdigest(),
                frames=len(samples), rate=44100, peak=max(map(abs, samples)),
                rms_dbfs=f'{20 * math.log10(rms):.4f}', clipped=0)


def report(records, name, output):
    text = StringIO()
    writer = csv.DictWriter(text, fieldnames=records[0], lineterminator='\n')
    writer.writeheader()
    writer.writerows(records)
    if output is None:
        if text.getvalue() != (HERE / name).read_text(encoding='utf-8'):
            raise ValueError(f'Unexpected results in {name}')
    else:
        with (output / name).open('x', encoding='utf-8', newline='') as f:
            f.write(text.getvalue())


def verify(opts, temp):
    rust = opts.rust.resolve()
    full = opts.archive.read_bytes()
    if sha256(full).hexdigest() != FULL:
        raise ValueError('Expected original Full ZIP 3.18.7')
    bank = temp / 'bank.bin'
    subprocess.run([sys.executable, '-B', rust/'baseline/tools/extract_bank.py',
                    opts.archive, bank], check=True)
    inputs = []
    with ZipFile(BytesIO(full)) as z:
        dll = 'Melanchall.DryWetMidi.dll'
        (temp / dll).write_bytes(z.read(APP + dll))
        names = sorted(k for k in z.namelist() if k.startswith(APP + 'playlist/'))
        assert len(names) == 128
        for i, name in enumerate(names, 1):
            path = temp / f'{i:03}.autoplay'
            path.write_bytes(z.read(name))
            inputs.append(path)
    inputs.append(rust / 'fixtures/t05-profile.autoplay')
    target = temp / 'target'
    subprocess.run(['cargo', 'build', '--frozen', '--release', '--target-dir', target,
                    '-p', 'pianino-midi', '-p', 'pianino-preview'], cwd=rust, check=True)
    helper = temp / ('export' + EXE)
    lib = target / 'release/libpianino_midi.rlib'
    subprocess.run(['rustc', '--edition=2024', '-O', HERE / 'export.rs', '--extern',
                    f'pianino_midi={lib}', '-o', helper], cwd=rust, check=True)
    result = subprocess.check_output([helper, temp, *inputs])
    (temp/'rust.csv').write_bytes(result)
    dry = subprocess.check_output([opts.pwsh, '-NoLogo', '-NoProfile', '-File',
                                   HERE/'drywet.ps1', '-Folder', temp], text=True)
    rows = list(csv.DictReader(StringIO(result.decode('ascii'))))
    checked = list(csv.DictReader(StringIO(dry)))
    assert len(rows) == len(checked) == 100
    audio = []
    for row, actual in zip(rows, checked):
        assert (row['id'], row['stream']) == (actual['id'], actual['stream'])
        raw = next(path for path in inputs if path.stem == row['id']).read_bytes()
        mid = temp / (row['id'] + '-' + row['stream'] + '.mid')
        row.update(compare(raw, mid.read_bytes(), row))
        row.update(actual)
        if row['id'] == 't05-profile':
            probe = target / 'release' / ('pianino-probe' + EXE)
            audio.append(profile_audio(probe, bank, mid, row['stream']))
    assert len(audio) == 2 and audio[0]['wav_sha256'] == audio[1]['wav_sha256']
    report(rows, 'streams.csv', opts.output)
    report(audio, 'profile-audio.csv', opts.output)
    print('98 playlist streams and two profile streams verified. Both WAV renders match.')


if __name__ == '__main__':
    if not __debug__:
        raise RuntimeError('Do not disable assertions')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rust', type=Path, help='Rust workspace directory')
    parser.add_argument('archive', type=Path, help='3.18.7 unsigned Full ZIP')
    parser.add_argument('--pwsh', default='pwsh', help='PowerShell 7 executable')
    parser.add_argument('--output', type=Path, help='Write new CSVs to an existing directory instead of comparing')
    with TemporaryDirectory() as tmp:
        verify(parser.parse_args(), Path(tmp))
