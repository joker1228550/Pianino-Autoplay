"""Apply the verified source delta to a new directory without changing the baseline."""
import argparse
import json
from pathlib import Path
import shutil

from prepare_overlay3178 import inventory, require, safe_name, sha, tree_hash


def run(args):
    baseline = args.baseline.resolve(strict=True)
    output = args.output.resolve()
    overlay = args.overlay.resolve(strict=True)
    require(not output.exists() and not output.is_relative_to(baseline), 'Use a new directory outside the baseline')
    manifest = json.loads((overlay / 'manifest.json').read_text(encoding='utf-8-sig'))
    before = inventory(baseline)
    require(tree_hash(before) == manifest['baseline_tree_sha256'], 'This delta requires the exact published 3.17.6 source')
    for name, item in manifest['files'].items():
        safe_name(name)
        require(before.get(name) == item['before_sha256'] and sha(overlay / 'files' / name) == item['after_sha256'],
                'Delta or baseline file differs: ' + name)
    output.mkdir(parents=True)
    for name in sorted(set(before) | set(manifest['files'])):
        source = overlay / 'files' / name if name in manifest['files'] else baseline / name
        destination = output / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, destination)
    after = inventory(output)
    require(tree_hash(after) == manifest['candidate_tree_sha256'] and len(after) == manifest['candidate_file_count'],
            'The resulting source tree differs from the native candidate')
    require(inventory(baseline) == before, 'Baseline changed during source preparation')
    print(json.dumps({'version': manifest['candidate_version'], 'files': len(after),
                      'source_tree_sha256': tree_hash(after), 'baseline_preserved': True}))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--overlay', type=Path, default=Path(__file__).with_name('Overlay'))
    run(parser.parse_args())
