"""Offline comparison of the 128 pinned 3.18.7 Full documents, not a general loader.

This is a source-level reconstruction from the statically inspected IL bodies
below. No executable is launched. The archive is read in memory. No filenames,
notes or media are included in the CSV. The CSV is ordered like M1-version-corpus.
"""
import argparse
from collections import Counter, defaultdict
import csv
from hashlib import sha256
import json
from pathlib import Path
from struct import pack
from zipfile import ZipFile

FULL = "3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5"
APP = "f86e37566deddcb6c5605f01c64834c26fdee4dd4bb579a89373cc9b2113ca29"
# MethodDef row, byte offset to first CIL instruction (header excluded),
# CodeSize and SHA-256 in this particular pinned PE only.
METHODS = (
    (5959, 757256, 492, "a79a93dbcb642c32eaa41c39c08872b24a830628c56d910b93bc64752016c15e"),
    (5960, 757860, 479, "d962025638e99068480a3e03113beaa272fbcd214d291c2b4c7b4bc64a0f56ac"),
    (11418, 1302701, 10, "de3e1897e452e9b11ebf6b6d90967d88a967ef00c258e130b31c7ffb19f217c2"),
    (6433, 799344, 155, "86e6d37df1cc11f21fa29b1f7b3193d7e33d7181bd10c18d45d9e99e082e97bd"),
    (6447, 799788, 2333, "dcf8242083e7e88b4d5b8906f80fde0dd79e05a9e8699f5d8f707559c717f580"),
    (6452, 803000, 348, "946e39a10e78261a9660fd38a91db7a169d5c85caa9957ecd005236e30a76623"),
    (6453, 803376, 1096, "9086cceff87e2fa65b2bb5db7542eefb3fb151d507c77f5b943acaf6d6cbe7c8"),
    (6605, 817972, 140, "9a720eb055bed9cbe532869ca5b4131a0337b466251366dca80c27ca0547f0e5"),
    (6607, 818164, 646, "cef9a155cde1aa0e0c79f3900142d694a6e73aa7d8419c94248ec8763ba2b752"),
)
ALIAS = str.maketrans({'@': '"', '$': '¤', '^': '&', '*': '('})
DEFAULTS = (25, 8, 5, 15)

REGISTRY = Path(__file__).resolve().parents[2] / 'M1-version-corpus/results.csv'
COLUMNS = ('id', 'version', 'source_bytes', 'attacks', 'source_sha256', 'keyboard_sha256')


def digest(data):
    return sha256(data).hexdigest()


def check(test, explanation):
    if not test:
        raise ValueError(explanation)


def notation(body):
    """Load, Parse and ToTimedNotes for the subset actually found in Full."""
    lines = iter(body.splitlines())
    check(next(lines) == 'DELAYS', 'missing DELAYS')
    count = int(next(lines))
    delays = [(next(lines), int(next(lines))) for _ in range(count)]
    check(len(dict(delays)) == len(delays), 'duplicate delay')
    delays = dict(delays)
    check(next(lines) == 'CUSTOM NOTES' and int(next(lines)) == 0,
          'this reference set has no custom mappings')
    check(next(lines) == 'SPEEDS', 'missing SPEEDS')
    normal, fast = int(next(lines)), int(next(lines))
    check(next(lines) == 'NOTES' and int(next(lines)) >= 0, 'missing NOTES')
    clock, quick, chord, notes = 0, False, None, []
    for char in '\n'.join(lines):
        if char == '[':
            check(chord is None, 'nested chord')
            chord = set()
        elif char == ']':
            check(chord, 'empty or absent chord')
            chord = None
            clock += fast if quick else normal
        elif char in '{}':
            check(chord is None and quick == (char == '}'), 'bad speed switch')
            quick = not quick
        elif char in delays:
            check(chord is None, 'delay inside chord')
            clock += delays[char]
        elif not char.isspace():
            key = char.translate(ALIAS)
            if chord is not None:
                if key in chord:
                    continue
                chord.add(key)
            notes.append((key, clock, DEFAULTS[0], 100))
            if chord is None:
                clock += fast if quick else normal
    check(notes and chord is None and not quick, 'unfinished or empty song')
    return max(clock, notes[-1][1] + DEFAULTS[0]), notes, DEFAULTS


def timed(song):
    """Prepare sorts stably by StartMs then MidiNoteNumber, not by Character."""
    check(song['TimedNotes'] and not song['Mappings'] and not song.get('ExecutionProfile'),
          'only timed scores with no mappings or profiles were present in this corpus')
    check(song.get('MajesticSustain') is None, 'unexpected plan')
    factor = song['NormalDelayMs'] / song['TimingReferenceNormalMs']
    notes = [(n['Character'].translate(ALIAS), n['StartMs'] * factor,
              n['DurationMs'] * factor, n['Velocity'])
             for n in sorted(song['TimedNotes'], key=lambda n: (n['StartMs'], n['MidiNoteNumber']))]
    settings = tuple(song[k] for k in ('SingleKeyHoldMs', 'ChordInternalDelayMs',
                                       'MaxNotesPerBurst', 'BurstGapMs'))
    return song['DurationMs'] * factor, notes, settings


def round6(value):
    # .NET Framework Math.Round(double, 6) scales first and rounds ties to even.
    return round(value * 1_000_000.) / 1_000_000.


def fingerprint(duration, notes, settings):
    # BinaryWriter.Write(string.Empty) has a zero byte length. No profile
    # also means MeasuredTimerP99Ms = 0. Write(char) has NO length prefix.
    data = bytearray(pack('<id5iBd', 1, round6(duration), len(notes), *settings, 0, 0.))
    for key, start, length, velocity in notes:
        data.extend(key.encode('utf8'))
        data.extend(pack('<ddi', round6(start), round6(length), velocity))
    return digest(data)


def controls(original, before):
    """Change one field at a time in a JSON score, outside the numbered corpus."""
    header, body = original.decode('utf-8-sig').split('\n', 1)
    for label, equivalent in [('MidiSourceName', True), ('BurstGapMs', False), ('Velocity', False)]:
        doc = json.loads(body)
        if label == 'MidiSourceName':
            doc[label] = 'anonymous-test-only.mid'
        elif label == 'BurstGapMs':
            doc[label] += 1
        else:
            n = doc['TimedNotes'][0]
            n[label] += 1 if n[label] < 127 else -1
        changed = (header + '\n' + json.dumps(doc, ensure_ascii=False)).encode('utf8')
        key = fingerprint(*timed(doc))
        check(digest(changed) != digest(original) and (key == before) == equivalent,
              f'unexpected control result for {label}')
        yield label, changed, key


def calculate(full):
    check(digest(full.read_bytes()) == FULL, 'expected pinned 3.18.7 Full ZIP')
    with REGISTRY.open(encoding='utf-8') as f:
        rows = [r for r in csv.DictReader(f) if r['kind'] == 'score']
    results, samples, groups = [], [], defaultdict(list)
    with ZipFile(full) as archive:
        app = archive.read('Pianino_Studio_3.18.7_Neon/App/Tower Unite Instrument Autoplayer.exe')
        check(digest(app) == APP, 'wrong application reference')
        for method, offset, length, expected in METHODS:
            check(digest(app[offset:offset+length]) == expected, f'MethodDef {method}')
        names = sorted(n for n in archive.namelist() if '/App/playlist/' in n)
        check(len(names) == len(rows) == 128, 'baseline catalog size')
        for index, (name, row) in enumerate(zip(names, rows, strict=True), 1):
            raw = archive.read(name)
            label = f'{index:03}'
            source = digest(raw)
            check(row['id'] == label and source == row['source_sha256'], f'source {label}')
            header, body = raw.decode('utf-8-sig').split('\n', 1)
            version = row['version']
            check(header.strip() == 'Version: ' + version and version in ('2.2c', '3.0', '3.2'),
                  f'header {label}')
            parts = timed(json.loads(body)) if version == '3.2' else notation(body)
            check(len(parts[1]) == int(row['attacks']), f'notes {label}')
            key = fingerprint(*parts)
            groups[key].append(label)
            results.append((label, version, len(raw), len(parts[1]), source, key))
            samples.append((label, raw, key))
    repeated = [g for g in groups.values() if len(g) > 1]
    print('Full ZIP SHA-256', FULL)
    print('App SHA-256', APP, 'checked IL bodies', len(METHODS))
    print('versions', dict(Counter(r[1] for r in results)))
    print('scores', len(results), 'bytes', sum(r[2] for r in results),
          'notes', sum(r[3] for r in results), 'unique_sources', len({r[4] for r in results}),
          'unique_fingerprints', len(groups), 'duplicate_groups', len(repeated), repeated)
    print('SHA256 of concatenated binary fingerprints in registry order:',
          digest(b''.join(bytes.fromhex(r[-1]) for r in results)))
    samples.extend(controls(*samples[0][1:]))
    return results, samples


def write_table(rows, stream):
    writer = csv.writer(stream, lineterminator='\n')
    writer.writerow(COLUMNS)
    writer.writerows(rows)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('full', type=Path)
    parser.add_argument('--csv', type=Path)
    args = parser.parse_args()
    table, _ = calculate(args.full)
    if args.csv:
        with args.csv.open('x', encoding='utf-8', newline='') as f:
            write_table(table, f)
