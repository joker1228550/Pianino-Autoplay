#!/usr/bin/env python3
"""Independently read retained T35 records against the original M0 package.

This reader does not import the new producer wrapper, execute an EXE or build
anything. The original frozen Portable contract is used only to parse bytes.
"""
import argparse
import ast
import csv
import hashlib
import importlib.util
import io
import json
import math
from pathlib import Path
import re
import subprocess
import struct
import sys
import zipfile

SOURCE = '934dd23f07d90e4fc9f4ef4d8bef770670bcd4bb'
TREE = '1dd6ca17f6eb93c059d4810620bd1ccaebe52058'
PRODUCER = 51764298577
PACKAGE = 'Pianino_Studio_3.18.7_Rust_Portable.zip'
PIN = 'rust/baseline/portable-lessons-retained.json'
TEXTURES = ('single', 'chords', 'repeats', 'tempo', 'legato')


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--proof-root', type=Path, required=True)
    p.add_argument('--source', type=Path, required=True)
    p.add_argument('--proof-commit', required=True)
    p.add_argument('--run', type=int, required=True)
    p.add_argument('--producer-archive', type=Path, required=True)
    args = p.parse_args()
    root, source = args.proof_root, args.source

    def git(*arguments):
        return subprocess.check_output(['git', '-C', str(source), *arguments])

    def blob(commit, path):
        return git('show', commit + ':' + path)

    assert git('rev-parse', SOURCE + '^{tree}').decode().strip() == TREE
    pin_bytes = blob(args.proof_commit, PIN)
    pin = json.loads(pin_bytes)
    assert pin['source_commit'] == SOURCE and pin['source_tree'] == TREE
    assert pin['producer']['run_id'] == PRODUCER and pin['producer']['run_attempt'] == 1
    jobs = json.loads((root / 'jobs.json').read_bytes())['jobs']
    assert len(jobs) == 1
    job, = jobs
    assert job['name'] == 'retained-lessons' and job['run_id'] == args.run
    assert job['status'] == 'completed' and job['conclusion'] == 'success'
    assert all(s['conclusion'] == 'success' for s in job['steps'])
    job_path = root / ('job-' + str(job['id']) + '.log')
    job_raw = job_path.read_bytes()
    job_text = job_raw.decode('utf-8')
    assert args.proof_commit in job_text
    assert re.search(r'Ran 15 tests in [0-9.]+s', job_text)
    assert '"independent_readback": true' in job_text
    artifacts = json.loads((root / 'artifacts.json').read_bytes())['artifacts']
    assert len(artifacts) == 1
    artifact, = artifacts
    assert artifact['name'] == 'retained-practice-' + str(args.run) + '-1'
    assert artifact['workflow_run']['id'] == args.run and artifact['workflow_run']['head_sha'] == args.proof_commit
    assert artifact['expired'] is False
    archive_path = root / (artifact['name'] + '.zip')
    raw = archive_path.read_bytes()
    assert len(raw) == artifact['size_in_bytes'] and 'sha256:' + sha(raw) == artifact['digest']
    expected = {'source-binding.json', 'producer-api.json', 'inventory-before.json', 'inventory-after.json',
                'lessons.json', 'stdout.log', 'stderr.log', 'exit.json', 'result.json'}
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        assert len(z.infolist()) == len(expected) and set(z.namelist()) == expected and z.testzip() is None
        files = {name: z.read(name) for name in expected}
    values = {name: json.loads(data) for name, data in files.items() if name.endswith('.json')}
    binding, result = values['source-binding.json'], values['result.json']
    assert binding['source_commit'] == SOURCE and binding['source_tree'] == TREE and binding['proof_commit'] == args.proof_commit
    assert binding['proof_tree'] == git('rev-parse', args.proof_commit + '^{tree}').decode().strip()
    assert binding['clean_inputs'] is True
    assert len(binding['frozen_helpers']) == 8 and len(binding['proof_files']) == 4
    changed = set(git('diff', '--name-only', SOURCE, args.proof_commit).decode().splitlines())
    assert changed == {row['path'] for row in binding['proof_files']}
    for commit, rows in [(SOURCE, binding['frozen_helpers']), (args.proof_commit, binding['proof_files'])]:
        for row in rows:
            data = blob(commit, row['path'])
            assert row['bytes'] == len(data) and row['sha256'] == sha(data)
            assert row['git_blob'] == git('rev-parse', commit + ':' + row['path']).decode().strip()
            if commit == SOURCE:
                assert data == blob(args.proof_commit, row['path'])
    native = values['producer-api.json']
    assert native['proof_commit'] == args.proof_commit and native['run']['id'] == PRODUCER
    assert native['run']['run_attempt'] == 1
    assert native['run']['head_sha'] == SOURCE and native['run']['tree_id'] == TREE
    assert native['run']['status'] == 'completed' and native['run']['conclusion'] == 'success'
    assert native['artifact']['id'] == pin['producer']['artifact_id']
    assert native['artifact']['digest'] == 'sha256:' + pin['producer']['artifact_sha256']
    original = args.producer_archive.read_bytes()
    assert len(original) == pin['producer']['artifact_bytes'] and sha(original) == pin['producer']['artifact_sha256']
    with zipfile.ZipFile(io.BytesIO(original)) as z:
        assert sum(i.filename == PACKAGE for i in z.infolist()) == 1
        portable = z.read(PACKAGE)
    assert len(portable) == pin['portable']['bytes'] and sha(portable) == pin['portable']['sha256']
    module_path = source / 'Release3187Package/rust_contract.py'
    assert module_path.read_bytes() == blob(SOURCE, 'Release3187Package/rust_contract.py')
    spec = importlib.util.spec_from_file_location('retained_original_contract', module_path)
    contract = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = contract
    spec.loader.exec_module(contract)
    package = contract.inspect_portable(portable, pin['portable']['sha256'], SOURCE, schema=contract.CURRENT_SCHEMA)
    assert len(package.files) == 15 and package.inventory_sha256 == pin['portable']['inventory_sha256']
    assert sha(package.files['Pianino_Studio.exe']) == pin['portable']['exe_sha256']
    inventory = {name: {'bytes': len(data), 'sha256': sha(data)} for name, data in package.files.items()}
    assert values['inventory-before.json'] == values['inventory-after.json'] == inventory
    matrix = list(csv.DictReader(io.StringIO(blob(SOURCE, 'rust/progress/M1-hud/matrix.csv').decode('utf-8-sig'))))
    ordered = [row for texture in TEXTURES for row in matrix if row['texture'] == texture]
    expected_keys = [(r['texture'], int(r['tempo_percent']), r['ceiling'].lower()) for r in ordered]
    assert len(set(expected_keys)) == len(expected_keys) == 100
    original_driver = ast.parse(blob(SOURCE, '.github/scripts/portable_lessons.py').decode('utf-8'))
    functions = [n for n in original_driver.body if isinstance(n, ast.FunctionDef) and n.name in ('vlq', 'midi')]
    assert len(functions) == 2
    def fixture_check(condition, message):
        assert condition, message
    namespace = {'struct': struct, 'check': fixture_check}
    exec(compile(ast.Module(body=functions, type_ignores=[]), 'original-basic-fixture', 'exec'), namespace)
    fixture_hashes = {texture: sha(namespace['midi'](texture)) for texture in TEXTURES}
    assert result['fixture_sha256'] == fixture_hashes
    lesson = values['lessons.json']
    assert lesson['slot'] == 'A' and lesson['exe'] == pin['portable']['exe_sha256']
    assert lesson['synthetic'] is True and lesson['physical_input'] is False and lesson['full_T35_accepted'] is False
    assert len(lesson['cases']) == 100
    for row, original_row, key in zip(lesson['cases'], ordered, expected_keys, strict=True):
        assert (row['texture'], row['speed'], row['level']) == key
        assert row['notes'] == int(original_row['total_notes']) and 0 < row['human'] < row['notes']
        assert row['source'] == fixture_hashes[row['texture']]
        assert type(row['start_to_probe_ms']) in (float, int) and math.isfinite(row['start_to_probe_ms']) and row['start_to_probe_ms'] > 0
    lines = files['stdout.log'].decode('utf-8').splitlines()
    assert [line for line in lines if line.startswith('T35 ')] == ['T35 A ' + t + ' ' + str(s) + ' ' + l for t, s, l in expected_keys]
    assert [line for line in lines if line.startswith('PORTABLE_LESSONS_PASS')] == ['PORTABLE_LESSONS_PASS A 100 starts and stops ' + lesson['exe']]
    assert values['exit.json'] == {'code': 0} and b'Traceback (most recent call last)' not in files['stderr.log']
    assert result['passed'] is True and result['source_commit'] == SOURCE and result['proof_commit'] == args.proof_commit
    assert result['producer'] == pin['producer'] and result['portable'] == pin['portable']
    assert result['schema'] == 'pianino.retained-lessons.result.v1'
    assert result['portable_files'] == 15 and result['ignored'] == 0 and result['synthetic'] is True
    assert (result['textures'], result['speeds'], result['levels']) == (5, 4, 5)
    for field in ['cases', 'starts', 'stops', 'clean_exits']:
        assert result[field] == 100
    for field in ['rebuilt', 'production_changed', 'physical_input', 'physical_sound', 'saved_review_return_exercised', 'full_T35_accepted']:
        assert result[field] is False
    for name, item in result['evidence'].items():
        assert item == {'bytes': len(files[name]), 'sha256': sha(files[name])}
    for field, name in [('source_binding', 'source-binding.json'), ('producer_api', 'producer-api.json'),
                        ('inventory_before', 'inventory-before.json'), ('inventory_after', 'inventory-after.json')]:
        assert result[field] == {'bytes': len(files[name]), 'sha256': sha(files[name])}
    summary = {'schema': 'pianino.retained-lessons.independent-readback.v1', 'passed': True,
               'source_commit': SOURCE, 'source_tree': TREE, 'proof_commit': args.proof_commit,
               'run_id': args.run, 'job_id': job['id'], 'producer_run': PRODUCER,
               'artifact_id': artifact['id'], 'artifact_bytes': len(raw), 'artifact_sha256': sha(raw),
               'decoded_job_log_bytes': len(job_raw), 'decoded_job_log_sha256': sha(job_raw),
               'pin_sha256': sha(pin_bytes), 'portable': pin['portable'],
               'source_helpers_verified': 8, 'new_proof_files_verified': 4, 'native_driver_cases': 100,
               'starts': 100, 'stops': 100, 'clean_exits': 100, 'reader_controls': 15,
               'files': {name: {'bytes': len(data), 'sha256': sha(data)} for name, data in sorted(files.items())},
               'rebuilt': False, 'binaries_executed_in_readback': False,
               'full_T35_accepted': False, 'physical_input': False, 'saved_review_return_exercised': False}
    (root / 'independent-readback.json').write_text(json.dumps(summary, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'passed': True, 'cases': 100, 'commit': SOURCE, 'proof': args.proof_commit}))


if __name__ == '__main__':
    main()
