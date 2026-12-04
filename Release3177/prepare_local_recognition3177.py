"""Download hash-pinned public model assets for a separate local Linux check."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import urllib.request


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def run(args):
    manifest = json.loads(args.manifest.read_text(encoding='utf-8-sig'))
    prefix = manifest['modelRelativePath'].strip('/') + '/'
    assets = [p for p in manifest['packages'] if p.get('fileTarget', '').startswith(prefix) or p['id'] == 'dettato-2.0.1']
    assert len(assets) == 9
    args.output.mkdir(parents=True, exist_ok=True)

    def fetch(item):
        relative = item.get('fileTarget') or item['filename']
        assert not Path(relative).is_absolute() and '..' not in Path(relative).parts
        path = args.output / relative
        if path.exists():
            assert path.stat().st_size == item['bytes'] and sha(path) == item['sha256']
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            temporary = path.with_suffix(path.suffix + '.partial')
            with urllib.request.urlopen(item['url'], timeout=60) as response, temporary.open('xb') as output:
                total = 0
                while True:
                    block = response.read(1024 * 1024)
                    if not block:
                        break
                    total += len(block)
                    assert total <= item['bytes']
                    output.write(block)
            assert temporary.stat().st_size == item['bytes'] and sha(temporary) == item['sha256']
            temporary.rename(path)
        return {'path': relative, 'bytes': item['bytes'], 'sha256': sha(path)}

    with ThreadPoolExecutor(max_workers=4) as executor:
        files = list(executor.map(fetch, assets))
    report = {'manifest_sha256': sha(args.manifest), 'files': files,
              'scope': 'Only public pinned model assets downloaded. No user recordings are uploaded.'}
    (args.output / 'assets.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({'verified_public_assets': len(files), 'bytes': sum(f['bytes'] for f in files)}))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    run(parser.parse_args())
