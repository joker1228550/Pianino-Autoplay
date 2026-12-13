"""Exercise the .NET ZIP and JSON libraries on the existing 128-song Rust fixture."""
from hashlib import sha256
from pathlib import Path
import argparse
import json
import shutil
import subprocess
import sys
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'corpus'))
import verify as corpus


def run(archive, folder):
    rows = corpus.sources(archive, folder)
    sample = json.loads((corpus.RUST / 'progress/M1-sets/transfer.json').read_bytes())['all']
    exe = corpus.build(folder)
    subprocess.run([exe, 'export'], cwd=folder, check=True)
    source = folder / 'all.pianino.zip'
    print(corpus.inspect(source, rows, sample), flush=True)
    baseline = sha256(source.read_bytes()).digest()
    corpus.stream_copy(folder)  # Preserve the pre-existing damaged-member rejection case.
    shutil.rmtree(folder / 'raw')
    net = folder / 'net.zip'
    subprocess.run(['pwsh', '-NoLogo', '-NonInteractive', '-NoProfile', '-File',
                    HERE / 'repack.ps1', source, net], cwd=folder, check=True)
    with zipfile.ZipFile(source) as src, zipfile.ZipFile(net) as dst:
        assert len(dst.infolist()) == 129 and set(dst.namelist()) == set(src.namelist())
        assert dst.namelist()[-1] == 'library.json'
        before, after = src.read('library.json'), dst.read('library.json')
        assert before != after and json.loads(before) == json.loads(after)
        for i in dst.infolist():
            assert i.compress_type == zipfile.ZIP_DEFLATED and not (i.flag_bits & 8)
            if i.filename != 'library.json':
                assert dst.read(i) == src.read(i.filename)
        print(f'NET deflate=129 manifest_before={len(before)} manifest_after={len(after)}')
    # Both imports must now consume .NET output. Delete the original full archive.
    source.unlink()
    net.replace(source)
    shutil.copyfile(source, folder / 'stream.zip')
    subprocess.run([exe, 'repair'], cwd=folder, check=True)
    repaired = folder / 'repaired.zip'
    print(corpus.inspect(repaired, rows, sample))
    assert sha256(repaired.read_bytes()).digest() == baseline
    subprocess.run([exe, 'restore'], cwd=folder, check=True)
    again = folder / 'again.zip'
    print(corpus.inspect(again, rows, sample))
    assert sha256(again.read_bytes()).digest() == baseline
    print(f'PASS restored_bytes={again.stat().st_size} sha256={baseline.hex()}')


if __name__ == '__main__':
    if not __debug__:
        raise RuntimeError('Assertions required')
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('archive', type=Path)
    with tempfile.TemporaryDirectory() as path:
        run(cli.parse_args().archive, Path(path).resolve())
