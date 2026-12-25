#!/usr/bin/env python3
"""Read retained owned-publication logs; do not run the product or CI again."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import zipfile


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--root', type=Path, required=True)
    ap.add_argument('--source', type=Path, required=True)
    ap.add_argument('--commit', required=True)
    ap.add_argument('--run', type=int, required=True)
    args = ap.parse_args()
    root, source = args.root, args.source
    jobs = json.loads((root / 'jobs.json').read_bytes())['jobs']
    metadata = json.loads((root / 'artifacts.json').read_bytes())['artifacts']
    assert len(jobs) == 3 and {j['name'] for j in jobs} == {'format', 'core (windows-2022)', 'core (ubuntu-24.04)'}
    assert all(j['run_id'] == args.run and j['status'] == 'completed' and j['conclusion'] == 'success' for j in jobs)
    assert len(metadata) == 2 and {a['name'] for a in metadata} == {
        'owned-publication-windows-2022', 'owned-publication-ubuntu-24.04'}
    result = {'schema': 'pianino.owned-publication-retained-readback.v1',
              'source_commit': args.commit, 'run_id': args.run, 'jobs': [], 'artifacts': [],
              'physical_acceptance': False, 't34_resource_acceptance': False}
    for job in jobs:
        item = {'id': job['id'], 'name': job['name'], 'conclusion': job['conclusion']}
        if job['name'].startswith('core '):
            raw = (root / ('job-' + str(job['id']) + '.log')).read_bytes()
            text = raw.decode('utf-8')
            assert args.commit in text and 'Checking pianino-neon' in text and 'Finished `dev` profile' in text
            assert all(s['conclusion'] == 'success' for s in job['steps'])
            item.update(decoded_log_bytes=len(raw), decoded_log_sha256=sha(raw))
        result['jobs'].append(item)
    for artifact in metadata:
        assert artifact['workflow_run']['head_sha'] == args.commit
        assert artifact['workflow_run']['id'] == args.run and not artifact['expired']
        platform = artifact['name'].removeprefix('owned-publication-')
        assert platform in ('windows-2022', 'ubuntu-24.04')
        path = root / (artifact['name'] + '.zip')
        raw = path.read_bytes()
        assert len(raw) == artifact['size_in_bytes'] and 'sha256:' + sha(raw) == artifact['digest']
        expected = {'owned-scene.log', 'owned-measure.log'}
        if platform == 'windows-2022':
            expected.add('owned-native.log')
        record = {'id': artifact['id'], 'name': artifact['name'], 'archive_bytes': len(raw),
                  'archive_sha256': sha(raw), 'files': []}
        job = next(j for j in jobs if j['name'] == 'core (' + platform + ')')
        native_log = (root / ('job-' + str(job['id']) + '.log')).read_bytes().decode('utf-8')
        with zipfile.ZipFile(path) as z:
            assert z.testzip() is None
            assert set(z.namelist()) == expected and len(z.infolist()) == len(expected)
            for member in z.infolist():
                assert not PurePosixPath(member.filename).is_absolute() and '..' not in PurePosixPath(member.filename).parts
                data = z.read(member)
                text = data.decode('utf-8-sig')
                summaries = re.findall(r'(?m)^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;', text)
                assert len(summaries) == 1 and summaries[0][0] == 'ok' and summaries[0][2] == '0'
                passed, failed, ignored, measured, filtered = map(int, summaries[0][1:])
                assert measured == 0
                item = {'path': member.filename, 'bytes': len(data), 'sha256': sha(data),
                        'passed': passed, 'failed': failed, 'ignored': ignored, 'filtered': filtered}
                required = []
                if member.filename == 'owned-scene.log':
                    assert passed == (27 if platform == 'windows-2022' else 24) and ignored == 6
                    required = ['test accessibility::tests::owned_stable_publication_keeps_exact_original_authority_and_old_scene ... ok']
                elif member.filename == 'owned-native.log':
                    assert passed == 32 and ignored == 1
                    required = ['test win::accessibility::owned_queue_tests::failed_initial_wake_cannot_leave_a_later_executable_invoke ... ok',
                                'test win::accessibility::provider::tests::retirement_identity_is_scoped_and_never_authorizes_actions ... ok']
                else:
                    assert passed == 1 and ignored == 0
                    matches = re.findall(r'(?m)^PN_OWNED_PUBLICATION nodes=(\d+) pairs=(\d+) reference_ns=(\d+) owned_ns=(\d+) exact=(true|false)\r?$', text)
                    assert len(matches) == 1
                    nodes, pairs, reference, owned, exact = matches[0]
                    assert (nodes, pairs, exact) == ('10002', '10', 'true') and int(reference) > 0 and int(owned) > 0
                    item['component_measurement'] = {'nodes': int(nodes), 'pairs': int(pairs), 'reference_ns': int(reference), 'owned_ns': int(owned), 'exact': True}
                    required = [next(line.strip() for line in text.splitlines() if line.startswith('PN_OWNED_PUBLICATION '))]
                for line in required:
                    assert line in text and line in native_log
                item['required_control_lines'] = required
                record['files'].append(item)
        result['artifacts'].append(record)
    workflow = '.github/workflows/pianino-owned-publication.yml'
    raw = subprocess.check_output(['git', '-C', str(source), 'show', args.commit + ':' + workflow])
    assert (source / workflow).read_bytes() == raw
    result['workflow'] = {'path': workflow, 'bytes': len(raw), 'sha256': sha(raw)}
    result['passed'] = True
    (root / 'readback.json').write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'passed': True, 'commit': args.commit, 'run': args.run, 'artifacts': len(result['artifacts'])}))


if __name__ == '__main__':
    main()
