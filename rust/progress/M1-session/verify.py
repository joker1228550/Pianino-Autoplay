"""Run two isolated Rust processes against one temporary profile."""
import os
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


def verify():
    with tempfile.TemporaryDirectory(prefix='pianino-session-') as folder:
        work = Path(folder).resolve()
        exe = build(work)
        profile = work / 'Профиль'
        profile.mkdir()
        # Only the two hashes, ID and position may cross the process boundary.
        ticket = subprocess.check_output([exe, 'prepare', RUST / 'fixtures'], cwd=profile)
        if len(ticket) != 80:
            raise RuntimeError(f'expected 80 bytes of session identity, got {len(ticket)}')
        subprocess.run([exe, 'reopen'], input=ticket, cwd=profile, check=True)


if __name__ == '__main__':
    verify()
