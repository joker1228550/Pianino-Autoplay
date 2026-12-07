#!/usr/bin/env python3
"""Freeze a reviewable source delta against the exact Windows-tested 3.17.10 tree."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil

OMIT = {'bin', 'obj', '__pycache__', '.git', 'Release3173', 'Release3174', 'Release3175', 'Release3177', 'Release3178', 'Release3179', 'Release31710', 'Release3180'}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def safe_name(name):
    require(isinstance(name, str) and name and '\\' not in name and ':' not in name,
            'Unsafe relative path')
    require(not name.startswith('/') and all(p not in ('', '.', '..') for p in name.split('/')),
            'Unsafe relative path: ' + name)
    return name


def inventory(root):
    root = Path(root).resolve(strict=True)
    result, seen = {}, set()
    for directory, names, files in os.walk(root, followlinks=False):
        names[:] = sorted(n for n in names if n not in OMIT)
        for name in names:
            require(not (Path(directory) / name).is_symlink(), 'Linked source directory')
        for name in sorted(files):
            if name.endswith(('.pyc', '.pyo')):
                continue
            path = Path(directory) / name
            require(path.is_file() and not path.is_symlink(), 'Linked/non-file source input')
            relative = safe_name(path.relative_to(root).as_posix())
            require(relative.casefold() not in seen, 'Case-colliding source path: ' + relative)
            seen.add(relative.casefold())
            result[relative] = sha(path)
    return result


def tree_hash(files):
    return hashlib.sha256(json.dumps(files, sort_keys=True, separators=(',', ':'),
                                     ensure_ascii=False).encode('utf-8')).hexdigest()


def write_new(path, data):
    path = Path(path)
    require(not path.exists(), 'Output exists; preserve the previous attempt: ' + str(path))
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open('x', encoding='utf-8') as stream:
        json.dump(data, stream, ensure_ascii=False, indent=2, sort_keys=True)
        stream.write('\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    config = json.loads(Path(__file__).with_name('inputs3180.json').read_text())
    before, after = inventory(args.baseline), inventory(args.source)
    require(tree_hash(before) == config['source']['tree_sha256']
            and len(before) == config['source']['file_count'], 'Baseline is not the exact Windows-tested 3.17.10 source')
    require(not (set(before) - set(after)), 'Deletion is not supported by this scoped overlay; review explicitly')
    require(not any(name.split('/')[0].casefold() in {
                'upload', 'userdata', 'cache', 'privateprofiles', 'logs', 'reports', 'piano-playback-investigation'}
                for name in after), 'Private runtime data is not a candidate source input')
    require(not any(Path(name).name.casefold() in {'capture.wav', 'heard.mid', 'take.json'}
                for name in set(after) - set(before)), 'User audio/diagnostic attachments cannot enter the overlay')
    require(not args.output.exists(), 'Choose a fresh overlay output directory')
    changes = {name: {'before_sha256': before.get(name), 'after_sha256': digest}
               for name, digest in after.items() if before.get(name) != digest}
    require(bool(changes), 'No candidate changes to freeze')
    worker_before = {n: h for n, h in before.items() if n.startswith('SongRecognitionWorker/')}
    worker_after = {n: h for n, h in after.items() if n.startswith('SongRecognitionWorker/')}
    require(worker_before == worker_after, 'Recognition worker/model inputs changed; review the inference test scope first')
    args.output.mkdir(parents=True)
    for name, identity in changes.items():
        destination = args.output / 'files' / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(args.source / name, destination)
        require(sha(destination) == identity['after_sha256'], 'Source changed during overlay capture: ' + name)
    require(inventory(args.source) == after, 'Candidate source changed while freezing the overlay; retry after edits stop')
    manifest = {'schema': 'pianino-source-overlay3180-v1', 'candidate_version': config['candidate_version'],
                'baseline_archive_sha256': config['source']['sha256'],
                'baseline_tree_sha256': tree_hash(before), 'candidate_tree_sha256': tree_hash(after),
                'candidate_file_count': len(after), 'recognition_worker_unchanged': True,
                'files': changes, 'scope': 'Frozen production source and embedded font assets; release readiness is established separately by native evidence. No profiles, recordings, credentials or update feed mutation.'}
    write_new(args.output / 'manifest.json', manifest)
    print(json.dumps({'manifest': str(args.output / 'manifest.json'), 'changed_files': len(changes),
                      'candidate_tree_sha256': manifest['candidate_tree_sha256']}))


if __name__ == '__main__':
    main()

