"""Local readback of the completed block H CI artifacts; no PE execution."""
import argparse
import ast
import hashlib
import importlib
import json
import pathlib
import re
import stat
import struct
import subprocess
import sys
import tempfile
import zipfile


def sha(data):
    return hashlib.sha256(data).hexdigest()


def record(path, relative=None):
    data = path.read_bytes()
    return dict(file=relative or path.name, bytes=len(data), sha256=sha(data))


def extract(archive, destination, expected=None):
    data = archive.read_bytes()
    if expected:
        assert len(data) == expected['size_in_bytes'], 'artifact size differs from API'
        assert 'sha256:' + sha(data) == expected['digest'], 'artifact digest differs from API'
    destination.mkdir(exist_ok=False, parents=True)
    members = []
    with zipfile.ZipFile(archive) as z:
        assert z.testzip() is None, 'ZIP CRC failure'
        names = z.namelist()
        assert len(names) == len(set(names)), 'duplicate ZIP members'
        for i in z.infolist():
            p = pathlib.PurePosixPath(i.filename)
            assert not p.is_absolute() and all(x not in ('..', '') for x in p.parts), 'unsafe ZIP path'
            assert '\\' not in i.filename and ':' not in i.filename, 'nonportable ZIP path'
            assert not stat.S_ISLNK(i.external_attr >> 16), 'ZIP symlink'
            target = destination.joinpath(*p.parts)
            if i.is_dir():
                target.mkdir(parents=True, exist_ok=True)
            else:
                target.parent.mkdir(parents=True, exist_ok=True)
                content = z.read(i)
                with target.open('xb') as f:
                    f.write(content)
                assert target.read_bytes() == content, 'extracted bytes differ'
                members.append(record(target, i.filename))
    return dict(archive=record(archive), api_matched=bool(expected), members=members)


def trusted_python_sources(repo, commit):
    names = subprocess.check_output(['git', 'ls-tree', '-r', '--name-only', commit, '--',
        'rust/baseline/tools', '.github/scripts/rust_candidate_receipt.py', 'Release3187Package'], cwd=repo).decode().splitlines()
    records = []
    for name in names:
        if not name.endswith('.py'):
            continue
        exact = subprocess.check_output(['git', 'show', commit + ':' + name], cwd=repo)
        path = repo / name
        assert path.is_file() and not path.is_symlink() and path.read_bytes() == exact, 'local reader differs from Git: ' + name
        ast.parse(exact, name)
        records.append(record(path, name))
    # A fresh prefix prevents reading any pre-existing .pyc; -B prevents writes.
    sys.dont_write_bytecode = True
    sys.pycache_prefix = tempfile.mkdtemp(prefix='pianino-h-verified-python-')
    return records


def application(repo, folder, commit, output):
    sources = trusted_python_sources(repo, commit)
    candidates = []
    for path in folder.rglob('*.zip'):
        with zipfile.ZipFile(path) as z:
            if 'Pianino_Studio.exe' in z.namelist() and 'build.json' in z.namelist():
                candidates.append(path)
    assert len(candidates) == 1, 'expected one exact Portable'
    portable = candidates[0]
    unpack = folder.parent / (folder.name + '-portable-members')
    inventory = extract(portable, unpack)
    expected_names = ['Pianino_Studio.exe', 'bank.bin', 'WebView2Loader.dll', 'README_RU.txt',
        'build.json', 'pianino-profile.exe', 'THIRD_PARTY_NOTICES.txt', 'SHA256SUMS.txt']
    assert [r['file'] for r in inventory['members']] == expected_names, 'Portable inventory changed'
    checks = (unpack / 'SHA256SUMS.txt').read_text(encoding='ascii').splitlines()
    assert len(checks) == 7
    names = []
    for line in checks:
        digest, name = line.split('  ', 1)
        assert re.fullmatch('[0-9a-f]{64}', digest) and name in expected_names[:-1]
        assert sha((unpack / name).read_bytes()) == digest
        names.append(name)
    assert names == expected_names[:-1]
    build = json.loads((unpack / 'build.json').read_bytes())
    assert build['commit'] == commit
    assert build['release_accepted'] is False
    sys.path.insert(0, str(repo / 'rust/baseline/tools'))
    packer = importlib.import_module('package_portable')
    repack = folder.parent / (folder.name + '-repacked.zip')
    packer.package(unpack / 'Pianino_Studio.exe', unpack / 'bank.bin',
        folder / 'window/window-check.json', commit, repack,
        unpack / 'pianino-profile.exe', folder / 'native-recognition.json')
    with zipfile.ZipFile(portable) as old, zipfile.ZipFile(repack) as new:
        assert old.namelist() == new.namelist() == expected_names
        assert all(old.read(name) == new.read(name) for name in expected_names), 'repacked member differs'
    sections = {}
    captures = []
    for key, relative in [('legacy_timing', 'window/legacy-timing/check.json')]:
        path = folder / relative
        receipt = json.loads(path.read_bytes())
        sections[key] = dict(summary=build[key], receipt=record(path, relative),
            source_files=len(receipt['source_files']), observations=len(receipt['observations']),
            clean_exits=receipt['clean_exits'], forced_exits=receipt.get('forced_exits', 0),
            processes=len(receipt.get('processes', receipt.get('process_exits', []))),
            commands=len(receipt.get('commands', [])))
        for capture in sorted(path.parent.rglob('*.png')):
            raw = capture.read_bytes()
            assert raw[:8] == b'\x89PNG\r\n\x1a\n'
            width, height = struct.unpack_from('>II', raw, 16)
            captures.append(dict(section=key, **record(capture, capture.relative_to(folder).as_posix()),
                width=width, height=height, root_reviewed=False, independently_reviewed=False))
    oracle_path = folder / 'legacy-timing-oracle.json'
    oracle = json.loads(oracle_path.read_bytes())
    assert build['legacy_timing_oracle']['cases'] == 216 and oracle['commit'] == commit
    sections['legacy_timing_oracle'] = dict(summary=build['legacy_timing_oracle'],
        receipt=record(oracle_path), source_files=len(oracle['source_manifest']),
        native_export=record(folder / 'legacy-timing-native.tsv'),
        clr_export=record(folder / 'legacy-timing-clr.tsv'),
        generated_source=record(folder / 'legacy-timing-generated.cs'),
        native_probe=record(folder / 'legacy-timing-native.exe'),
        clr_probe=record(folder / 'legacy-timing-clr.exe'))
    report = dict(schema='pianino.studio3187.block-h-application-readback.v1',
        source_commit=commit,
        source_tree=subprocess.check_output(['git', 'rev-parse', commit + '^{tree}'], cwd=repo).decode().strip(),
        portable=dict(**record(portable), files=inventory['members'], checked_internal_sha256=7,
            rebuilt_identical_members=8),
        python_sources_before_execution=sources, sections=sections, captures=captures, build=build,
        artifact_programs_executed=False, extra_local_inference=False, full_corpus_replayed=False,
        passed=True, visual_review_complete=False)
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps(dict(portable=record(portable), sections=sections,
        python_sources=len(sources), captures=len(captures), mechanical_readback_passed=True), ensure_ascii=False))


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('mode', choices=['extract', 'application'])
    p.add_argument('source', type=pathlib.Path)
    p.add_argument('destination', type=pathlib.Path)
    p.add_argument('--metadata', type=pathlib.Path)
    p.add_argument('--repo', type=pathlib.Path)
    p.add_argument('--commit')
    a = p.parse_args()
    if a.mode == 'extract':
        metadata = json.loads(a.metadata.read_bytes()) if a.metadata else None
        result = extract(a.source, a.destination, metadata)
        inventory_path = a.destination.with_name(a.destination.name + '-inventory.json')
        inventory_path.write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n')
        print(json.dumps(dict(archive=result['archive'], api_matched=result['api_matched'], members=len(result['members']))))
    else:
        application(a.repo, a.source, a.commit, a.destination)
