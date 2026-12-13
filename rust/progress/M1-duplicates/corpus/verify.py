"""Compare the independent Full reference and three in-memory controls to pianino-midi."""
import argparse
from io import StringIO
import os
from pathlib import Path
from struct import pack
import subprocess
from tempfile import TemporaryDirectory

from reference import calculate, check, digest, write_table

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]


def build(tmp):
    target = tmp / 'target'
    subprocess.run(['cargo', 'build', '--frozen', '--release', '--target-dir', target,
                    '-p', 'pianino-midi'], cwd=RUST, check=True)
    binary = tmp / ('probe.exe' if os.name == 'nt' else 'probe')
    lib = target / 'release'
    subprocess.run(['rustc', '--edition=2024', '-O', '-C', 'overflow-checks=yes',
                    HERE / 'probe.rs', '-L', f"dependency={lib / 'deps'}", '--extern',
                    f"pianino_midi={lib / 'libpianino_midi.rlib'}", '-o', binary],
                   cwd=tmp, check=True)
    return binary


def verify(full):
    rows, samples = calculate(full)
    table = StringIO()
    write_table(rows, table)
    saved = (HERE / 'reference.csv').read_text(encoding='utf8')
    check(saved == table.getvalue(), 'reference.csv differs from the independent calculation')
    print('reference.csv SHA-256 (LF)', digest(saved.encode('utf8')))
    payload = bytearray(pack('<I', len(samples)))
    for _, raw, _ in samples:
        payload.extend(pack('<I', len(raw)))
        payload.extend(raw)
    with TemporaryDirectory() as work:
        binary = build(Path(work).resolve())
        report = subprocess.check_output([binary], input=payload).decode('ascii').splitlines()
    for (label, raw, key), line in zip(samples, report, strict=True):
        actual_source, actual_key = line.split()
        check(actual_source == digest(raw), f'wrong Rust input for {label}')
        check(actual_key == key, f'Rust mismatch for {label}: {actual_key} expected {key}')
    print(f'pianino-midi: {len(rows)}/{len(rows)} source hashes and keyboard fingerprints match')
    for label, _, key in samples[len(rows):]:
        print(f'control {label}: source changed, keyboard',
              'unchanged' if key == samples[0][2] else 'changed', 'Rust matches')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('full', type=Path)
    verify(parser.parse_args().full)
