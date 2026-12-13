"""Run two isolated Rust processes against one temporary profile."""
from hashlib import sha256
import os
import struct
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[1]


def build(work):
    target = work / 'target'
    subprocess.run(['cargo', 'build', '--frozen', '--target-dir', target,
                    '-p', 'pianino-midi', '-p', 'pianino-preview'], cwd=RUST, check=True)
    lib = target / 'debug'
    exe = work / ('session.exe' if os.name == 'nt' else 'session')
    # Read mod declarations from stdin with the real desktop sources as the
    # module root. No copies, platform cfg overrides or production edits.
    command = ['rustc', '--edition=2024', '-C', 'overflow-checks=yes',
               '-L', f'dependency={lib / "deps"}', '-o', exe]
    for name in ('pianino_midi', 'pianino_preview'):
        command += ['--extern', f'{name}={lib / ("lib" + name + ".rlib")}']
    source = (HERE / 'probe.rs').read_bytes()
    source += b'\nmod choice {\n' + (HERE / 'choice.rs').read_bytes() + b'\n}\n'
    subprocess.run([*command, '-'], cwd=RUST / 'crates/neon/src',
                   input=source, check=True)
    return exe


def inspect_session(profile):
    raw = (profile / 'Музыка/studio.pns').read_bytes()
    magic, flags, opened, source, frame, draft, linked, original, checksum = struct.unpack(
        '<8sBQ32sQ32sQ32s32s', raw)
    if (magic, flags, opened, frame, linked) != (b'PNSTUD01', 7, 2, 141561, 1):
        raise ValueError("wrong session version, flags, IDs or position")
    if checksum != sha256(raw[:-32]).digest():
        raise ValueError("wrong session checksum")
    for name, expected in [('p06-dusk.mid', source), ('t10-chords.mid', original)]:
        if sha256((profile / name).read_bytes()).digest() != expected:
            raise ValueError(f"wrong session association for {name}")
    # Check the original switch record before the second process deliberately
    # damages this fixture. Compare the embedded project, not just the header.
    pins = []
    for path in (profile / 'Версии').glob('*.pnversion'):
        data = path.read_bytes()
        if data.startswith(b'PNRCOV01') and data[28] == 2:
            size, = struct.unpack_from('<I', data, 24)
            pins.append(sha256(data[-size:]).digest())
    if pins != [draft]:
        raise ValueError("protected project and session pin differ")
    return raw


def verify():
    with tempfile.TemporaryDirectory(prefix='pianino-session-') as folder:
        work = Path(folder).resolve()
        exe = build(work)
        profile = work / 'Профиль'
        profile.mkdir()
        subprocess.run([exe, 'prepare', RUST / 'fixtures'], cwd=profile,
                       stdin=subprocess.DEVNULL, check=True)
        raw = inspect_session(profile)
        subprocess.run([exe, 'reopen'], cwd=profile, stdin=subprocess.DEVNULL, check=True)
        if (profile / 'Музыка/studio.pns').read_bytes() != raw:
            raise ValueError("unexpected residual session change")
        print(f"PNSTUD01: {len(raw)} bytes, independent SHA-256 check passed, no stdin")


if __name__ == '__main__':
    verify()
