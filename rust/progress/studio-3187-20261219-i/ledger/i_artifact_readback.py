"""Local readback of the completed block I CI artifacts; no PE execution."""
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


REPOSITORY = 'joker1228550/Pianino-Autoplay'
BRANCH = 'implementation/neon-studio-20261207'
WORKFLOWS = {
    'native': ('.github/workflows/pianino-rust3187-reference.yml', ('verify',)),
    'setup': ('.github/workflows/pianino-rust-setup.yml', ('windows', 'readback')),
}
ARTIFACT_NAMES = {
    'native': 'windows-piano-proof',
    'setup': 'pianino-rust-setup-proof',
    'setup-kit': 'Pianino_Studio_Setup_UNCONFIGURED',
}
VERIFIED_H_PIN = dict(commit='bcb7f61cd9cde776f33062e0f567e02b490e537b',
    portable_sha256='b9fb63e604dbdbc7fd56921856e5fe3c1669583fe460c3a77fc17050f64b36c7',
    run_id=50512419467, run_attempt=1, sequence=10)
VISUAL_SCHEMA = 'pianino.studio3187.block-i-visual-review.v1'


def sha(data):
    return hashlib.sha256(data).hexdigest()


def record(path, relative=None):
    data = path.read_bytes()
    return dict(file=relative or path.name, bytes=len(data), sha256=sha(data))


def checked_file(root, item):
    """Read the exact descriptor's bytes from a canonical, contained plain file."""
    name = item['file']
    assert isinstance(name, str) and name and '\\' not in name and ':' not in name, 'invalid evidence path'
    relative = pathlib.PurePosixPath(name)
    assert not relative.is_absolute() and relative.as_posix() == name and '..' not in relative.parts, 'unsafe evidence path'
    path = root.joinpath(*relative.parts)
    assert path.is_file() and not any((root.joinpath(*relative.parts[:i])).is_symlink()
        for i in range(1, len(relative.parts) + 1)), 'evidence must be a plain file'
    path.resolve().relative_to(root.resolve())
    assert type(item['bytes']) is int and item['bytes'] >= 0, 'invalid evidence byte count'
    assert isinstance(item['sha256'], str) and re.fullmatch('[0-9a-f]{64}', item['sha256']), 'invalid evidence digest'
    raw = path.read_bytes()
    assert len(raw) == item['bytes'] and sha(raw) == item['sha256'], 'evidence bytes differ: ' + name
    return raw


def completed_workflow(run, jobs, commit, kind):
    """Bind full API job records to the one expected source/workflow/attempt."""
    workflow, names = WORKFLOWS[kind]
    assert isinstance(commit, str) and re.fullmatch('[0-9a-f]{40}', commit), 'invalid source commit'
    assert run['path'] == workflow, 'unexpected workflow path'
    assert run['head_sha'] == commit and run['head_branch'] == BRANCH, 'workflow source differs'
    assert run['repository']['full_name'] == REPOSITORY, 'workflow repository differs'
    assert type(run['id']) is int and run['id'] > 0, 'invalid workflow run id'
    assert type(run['run_attempt']) is int and run['run_attempt'] == 1, 'unexpected workflow attempt'
    assert run['status'] == 'completed' and run['conclusion'] == 'success', 'workflow is not successful'
    if isinstance(jobs, dict):
        assert jobs['total_count'] == len(jobs['jobs']), 'incomplete workflow jobs API page'
        jobs = jobs['jobs']
    assert isinstance(jobs, list) and len(jobs) == len(names), 'workflow job count differs'
    assert sorted(j['name'] for j in jobs) == sorted(names), 'unexpected workflow jobs'
    assert len({j['id'] for j in jobs}) == len(jobs), 'duplicate workflow job'
    for job in jobs:
        assert job['run_id'] == run['id'] and job['head_sha'] == commit, 'job belongs to a different source/run'
        assert type(job['run_attempt']) is int and job['run_attempt'] == run['run_attempt'], 'job belongs to a different attempt'
        assert job['status'] == 'completed' and job['conclusion'] == 'success', 'workflow job is not successful'
    return dict(run_id=run['id'], source_commit=commit, attempt=run['run_attempt'],
        workflow_path=workflow, repository_id=run['repository']['id'], head_branch=run['head_branch'],
        url=run['html_url'], conclusion='success',
        jobs=[{key:job[key] for key in ('id','name','status','conclusion','run_id','head_sha','run_attempt')} for job in jobs])


def workflow_metadata(run_path, commit, kind):
    assert run_path.name.endswith('-run.json'), 'run metadata must identify its jobs sibling'
    prefix = run_path.name[:-len('-run.json')]
    run = json.loads(run_path.read_bytes())
    jobs = json.loads(run_path.with_name(prefix + '-jobs.json').read_bytes())
    return completed_workflow(run, jobs, commit, kind)


def artifact_binding(meta, run, kind):
    expected_workflow = WORKFLOWS['native' if kind == 'native' else 'setup'][0]
    assert run['workflow_path'] == expected_workflow, 'artifact kind differs from workflow'
    bound = meta['workflow_run']
    assert bound['id'] == run['run_id'] and bound['head_sha'] == run['source_commit'], 'artifact belongs to a different source/run'
    assert bound['repository_id'] == bound['head_repository_id'] == run['repository_id'], 'artifact repository differs'
    assert bound['head_branch'] == run['head_branch'], 'artifact branch differs'
    assert meta['name'] == f"{ARTIFACT_NAMES[kind]}-{run['run_id']}-{run['attempt']}", 'artifact name/attempt differs'
    assert type(meta['id']) is int and meta['id'] > 0, 'invalid artifact id'
    assert type(meta['size_in_bytes']) is int and meta['size_in_bytes'] > 0, 'invalid artifact size'
    assert re.fullmatch('sha256:[0-9a-f]{64}', meta['digest']), 'invalid artifact digest'
    return {key:meta[key] for key in ('id','name','size_in_bytes','digest','workflow_run','expires_at')}


def native_evidence(run_path, commit):
    run = workflow_metadata(run_path, commit, 'native')
    prefix = run_path.name[:-len('-run.json')]
    meta = json.loads(run_path.with_name(prefix + '-artifact.json').read_bytes())
    artifact_binding(meta, run, 'native')
    return run


def checked_setup_pins(slots, app, native):
    expected = dict(commit=app['source_commit'], portable_sha256=app['portable']['sha256'],
        run_id=native['run_id'], run_attempt=native['attempt'], sequence=11)
    assert native['source_commit'] == app['source_commit'], 'setup input source differs from native run'
    assert slots == {'A': VERIFIED_H_PIN, 'B': expected}, 'setup pins differ from verified H/I Portable runs'


def visual_reviews(report, artifact_root, reviews, scope):
    """Validate both human reviews against readback descriptors and actual PNGs."""
    commit_key, count, prefix = {
        'application': ('source_commit', 6, 'window/catalog-transfer/'),
        'setup': ('setup_commit', 8, 'proof/'),
    }[scope]
    assert report['schema'] == f'pianino.studio3187.block-i-{scope}-readback.v1', 'unexpected visual readback schema'
    assert report['passed'] is True and report['visual_review_complete'] is True, 'visual readback not completed'
    commit = report[commit_key]
    assert re.fullmatch('[0-9a-f]{40}', commit), 'invalid visual source identity'
    captures = report['captures']
    assert isinstance(captures, list) and len(captures) == count, 'visual capture count differs'
    by_name = {row['file']: row for row in captures}
    assert len(by_name) == count, 'duplicate visual capture'
    for row in captures:
        assert row['file'].startswith(prefix) and row['file'].endswith('.png'), 'visual scope/path differs'
        assert row['root_reviewed'] is True and row['independently_reviewed'] is True, 'capture review incomplete'
        raw = checked_file(artifact_root, row)
        assert len(raw) >= 24 and raw[:8] == b'\x89PNG\r\n\x1a\n' and raw[12:16] == b'IHDR', 'capture is not a PNG'
        width, height = struct.unpack_from('>II', raw, 16)
        assert width > 0 and height > 0 and (width, height) == (row['width'], row['height']), 'PNG dimensions differ'
    assert set(reviews) == {'root', 'independent'}, 'both distinct review roles required'
    verified = []
    for reviewer, path in reviews.items():
        assert path.is_file() and not path.is_symlink(), 'missing plain review document'
        raw = path.read_bytes()
        review = json.loads(raw)
        assert review['schema'] == VISUAL_SCHEMA, 'unexpected visual review schema'
        assert review['source_commit'] == commit and review['scope'] == scope, 'visual review belongs to another source/scope'
        assert review['reviewer'] == reviewer, 'visual reviewer differs'
        assert review['passed'] is True, 'visual review failed'
        assert isinstance(review['blocking_findings'], list) and not review['blocking_findings'], 'visual blocking findings remain'
        items = review['captures']
        assert isinstance(items, list) and len(items) == count, 'visual review capture coverage differs'
        assert len({item['file'] for item in items}) == count and {item['file'] for item in items} == set(by_name), 'visual review image set differs'
        for item in items:
            expected = by_name[item['file']]
            assert all(item[key] == expected[key] for key in ('file','bytes','sha256')), 'reviewed PNG bytes differ'
            assert item['reviewed'] is True, 'PNG was not reviewed'
            assert isinstance(item['notes'], str) and item['notes'].strip(), 'capture review notes required'
        verified.append(dict(file=path.name, bytes=len(raw), sha256=sha(raw), reviewer=reviewer,
            reviewed_captures=len(items), blocking_findings=len(review['blocking_findings'])))
    return dict(scope=scope, source_commit=commit, captures=count, reviews=verified,
        root_reviewed=next(row['reviewed_captures'] for row in verified if row['reviewer'] == 'root'),
        independently_reviewed=next(row['reviewed_captures'] for row in verified if row['reviewer'] == 'independent'),
        blocking_findings=sum(row['blocking_findings'] for row in verified))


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
    sys.pycache_prefix = tempfile.mkdtemp(prefix='pianino-i-verified-python-')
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
    for key, relative in [('catalog_transfer', 'window/catalog-transfer/check.json')]:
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
    report = dict(schema='pianino.studio3187.block-i-application-readback.v1',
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
