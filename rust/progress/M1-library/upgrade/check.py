"""Create PNMUSIC1-4 with the pre-move writer and reopen using the current code."""
from hashlib import sha256
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]
BASE = '0d6f45b9da07d2bddcfe4339af393f837ffa3094'
EXPECTED = 'e18e9badd5672e4f62dde74a6a1460e8ddcbd021c9b1ea10ac3d518713e8aae3'
BUILD = runpy.run_path(str(HERE.parent / 'folders/verify.py'))['build']


def read_index(folder):
    data = (folder / 'music.pnlib').read_bytes()
    assert sha256(data[:-32]).digest() == data[-32:]
    return data


def inventory(root):
    return {p.relative_to(root): (p.stat().st_mtime_ns, sha256(p.read_bytes()).digest())
            for p in root.rglob('*') if p.is_file()}


def verify(tmp):
    original = subprocess.check_output(
        ['git', 'show', BASE + ':rust/crates/neon/src/library.rs'], cwd=RUST)
    if sha256(original).hexdigest() != EXPECTED:
        raise RuntimeError('Unexpected historical library source')
    (tmp / 'prior.rs').write_bytes(original)
    exe = BUILD(tmp, scenario=HERE / 'upgrade.rs')
    for version in range(1, 5):
        work = tmp / f'Схема {version}'
        work.mkdir()
        external = work / 'Внешняя партия.mid'
        shutil.copyfile(RUST / 'fixtures/t10-chords.mid', external)
        profile = work / 'Музыка'
        name = f'PNMUSIC{version}'.encode()

        def run(command):
            subprocess.run([exe, command, str(version)], cwd=work, check=True)

        run('create')
        raw = read_index(profile)
        assert raw.startswith(name) and str(profile).encode() in raw
        old = inventory(work)
        run('nochange')
        assert inventory(work) == old and read_index(profile) == raw
        run('upgrade')
        current = read_index(profile)
        assert current.startswith(b'PNMUSIC5' + name)
        assert str(profile).encode() not in current and str(external).encode() in current
        revised = inventory(work)
        assert revised.keys() == old.keys()
        assert [p for p in old if old[p] != revised[p]] == [Path('Музыка/music.pnlib')]
        moved = work / 'Перенос 🎹'
        profile.rename(moved)
        before = inventory(work)
        run('verify')
        assert not profile.exists() and inventory(work) == before
        assert read_index(moved) == current
        print(f'PASS {name.decode()} → PNMUSIC5 + {name.decode()} '
              f'{len(raw)} → {len(current)} bytes, old writer refused, 3 sources verified')


if __name__ == '__main__':
    if not __debug__:
        raise RuntimeError('Assertions required')
    with tempfile.TemporaryDirectory(prefix='pn-upgrade-') as work:
        verify(Path(work).resolve())
