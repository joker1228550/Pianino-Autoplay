import hashlib
import json
import pathlib
import re
import subprocess
import sys
import urllib.request
import zipfile


config_path = pathlib.Path(sys.argv[1])
config = json.loads(config_path.read_bytes())
base = config_path.parent
repo = base / 'Pianino-Autoplay'
run_id = config['run_id']
commit = config['commit']
root = base / f'n-rust-ci-{run_id}-artifacts'
root.mkdir(exist_ok=True)
expected = {}
for row in subprocess.check_output(
    ['git', 'ls-tree', '-r', '-z', commit, '--', 'rust/crates'], cwd=repo
).split(b'\0'):
    if not row:
        continue
    meta, path = row.split(b'\t', 1)
    path = path.decode()
    if path.endswith('.rs'):
        expected[path] = meta.split()[2].decode()
assert expected
report = {'run_id': run_id, 'commit': commit, 'source_snapshots': [], 'workspace': {}}
report['counting_note'] = 'Workspace totals include the N subset; focused tests are reported separately and must not be added again.'
artifacts = []
for item in config['downloads']:
    path = root / item['file_name']
    data = path.read_bytes() if path.exists() else urllib.request.urlopen(item['url'], timeout=45).read()
    digest = hashlib.sha256(data).hexdigest()
    assert len(data) == item['size'] and 'sha256:' + digest == item['digest']
    path.write_bytes(data)
    artifacts.append({'id': item['id'], 'file': path.name, 'bytes': len(data), 'sha256': digest})
    actual = {}
    with zipfile.ZipFile(path) as archive:
        for entry in archive.infolist():
            name = entry.filename
            if not name.endswith('.rs'):
                continue
            if '/rust/crates/' in name:
                relative = 'rust/crates/' + name.split('/rust/crates/', 1)[1]
            else:
                assert name.startswith('crates/'), name
                relative = 'rust/' + name
            assert relative not in actual
            source = archive.read(entry)
            actual[relative] = hashlib.sha1(b'blob ' + str(len(source)).encode() + b'\0' + source).hexdigest()
        if actual:
            assert actual == expected, (path.name, set(expected) - set(actual), [p for p in actual if actual[p] != expected.get(p)])
            report['source_snapshots'].append({'artifact': path.name, 'files': len(actual), 'exact_git_blob_matches': len(actual)})
        for name in archive.namelist():
            if name.endswith('rustfmt.patch'):
                assert archive.read(name) == b''
            if name == 'evidence/commit.txt':
                assert archive.read(name).decode().strip() == commit
logs = []
for item in config['logs']:
    os_name = item['os']
    data = item['content'].encode('utf-8')
    path = base / f'n-rust-ci-{run_id}-{os_name}.log'
    path.write_bytes(data)
    logs.append({'file': path.name, 'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest(), 'crlf': data.count(b'\r\n')})
    if os_name not in ('linux', 'windows'):
        continue
    wanted = 'rust (ubuntu-24.04)' if os_name == 'linux' else 'rust (windows-2022)'
    job = next(j for j in config['jobs'] if j['name'] == wanted)
    counts = {}
    subset = {}
    section = None
    for line in item['content'].splitlines():
        if '##[group]Run ' in line:
            section = 'debug' if 'Run mkdir -p evidence' in line else 'release' if 'Run cargo build --workspace --release' in line else None
        match = re.search(r'test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out', line)
        if match and section:
            values = counts.setdefault(section, {'passed': 0, 'failed': 0, 'ignored': 0, 'measured': 0, 'filtered': 0, 'suites': 0})
            for key, number in zip(['passed', 'failed', 'ignored', 'measured', 'filtered'], match.groups()):
                values[key] += int(number)
            values['suites'] += 1
        focus = re.search(r'test (plan::)?draft_profile::tests::\S+ \.\.\. (ok|ignored)', line)
        if focus and section:
            values = subset.setdefault(section, {'pure_passed': 0, 'backend_passed': 0, 'ignored_workers': 0})
            key = 'ignored_workers' if focus.group(2) == 'ignored' else 'backend_passed' if focus.group(1) else 'pure_passed'
            values[key] += 1
    results = {}
    for mode, step_number in [('debug', 6), ('release', 9)]:
        step = next(s for s in job['steps'] if s['number'] == step_number)
        results[mode] = {'step_status': step['conclusion'], 'complete': step['conclusion'] == 'success', 'observed': counts.get(mode)}
    report['workspace'][os_name] = {'job_id': job['id'], 'job_status': job['conclusion'], 'sections': results, 'draft_profile_subset': subset}
(root / 'artifacts.json').write_text(json.dumps(artifacts, indent=2) + '\n')
(root / 'logs.json').write_text(json.dumps(logs, indent=2) + '\n')
(root / 'job-status.json').write_text(json.dumps({'run_id': run_id, 'source': commit, 'jobs': config['jobs']}, indent=2) + '\n')
(root / 'readback.json').write_text(json.dumps(report, indent=2) + '\n')
config_path.unlink()
print(json.dumps(report, indent=2))
