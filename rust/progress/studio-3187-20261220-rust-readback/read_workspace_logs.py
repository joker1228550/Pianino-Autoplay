"""Read existing GitHub job logs only; never execute application or tests."""
from collections import Counter
import hashlib
import json
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parent
COMMIT = '8e0a05c98b56e9a619f29ed9d7d14486ffe1bd33'
FIELDS = ('passed', 'failed', 'ignored', 'measured', 'filtered')
RESULT = re.compile(
    r'test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored; '
    r'(\d+) measured; (\d+) filtered out; finished in (.+)'
)
ENTRY = re.compile(r'test (.+) \.\.\. (ok|FAILED|ignored)(?:, (.*))?')


def clean(line):
    line = re.sub(r'^\d{4}-\d\d-\d\dT\S+Z ', '', line)
    return re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', line)


def summarize(lines, start, end):
    pending = None
    rows = []
    for pos in range(start, end):
        line = lines[pos].strip()
        if line.startswith(('Running unittests ', 'Running tests/', 'Running tests\\', 'Doc-tests ')):
            if pending is not None:
                raise ValueError('Unclosed test harness')
            kind = 'doc' if line.startswith('Doc-tests ') else 'unit' if 'unittests ' in line else 'integration'
            pending = {'header': line, 'kind': kind, 'header_line': pos + 1, 'individual': Counter()}
        match = re.fullmatch(r'running (\d+) tests?', line)
        if match:
            if pending is None or 'declared' in pending:
                raise ValueError('Unexpected harness declaration')
            pending['declared'] = int(match[1])
        entry = ENTRY.fullmatch(line)
        if entry:
            if pending is None:
                raise ValueError('Test output outside harness')
            pending['individual'][entry[2]] += 1
        if line.startswith('test result:'):
            match = RESULT.fullmatch(line)
            if match is None or pending is None or 'declared' not in pending:
                raise ValueError('Unrecognized result')
            counts = dict(zip(FIELDS, map(int, match.groups()[1:6])))
            if match[1] != 'ok' or counts['failed'] != 0:
                raise ValueError('Workspace contains failed tests')
            if pending['declared'] != sum(counts[k] for k in ('passed', 'failed', 'ignored', 'measured')):
                raise ValueError('Declared tests disagree with result')
            observed = pending.pop('individual')
            if (observed['ok'], observed['FAILED'], observed['ignored']) != (
                counts['passed'], counts['failed'], counts['ignored']
            ):
                raise ValueError('Individual result lines disagree with summary')
            rows.append({**pending, 'result_line': pos + 1, 'result': match[1], **counts})
            pending = None
    if pending is not None:
        raise ValueError('Incomplete final harness')
    if not rows:
        raise ValueError('No workspace results found')
    kinds = {}
    for kind in ('unit', 'integration', 'doc'):
        selected = [row for row in rows if row['kind'] == kind]
        kinds[kind] = {'harnesses': len(selected), **{key: sum(row[key] for row in selected) for key in FIELDS}}
    return {
        'log_first_line': start + 1, 'log_last_line': end,
        'harnesses': len(rows), 'declared_tests': sum(row['declared'] for row in rows),
        **{key: sum(row[key] for row in rows) for key in FIELDS},
        'all_individual_result_counts_match': True, 'kinds': kinds, 'results': rows,
    }


def read_platform(name):
    raw = (ROOT / (name + '-job.log')).read_bytes()
    lines = [clean(line) for line in raw.decode('utf-8').splitlines()]
    if COMMIT not in raw.decode('utf-8'):
        raise ValueError('Source commit absent from checkout log')
    groups = [pos for pos, line in enumerate(lines) if line.startswith('##[group]Run ')]
    spans = []
    profiles = {}
    for profile, marker, command in (
        ('debug', '##[group]Run mkdir -p evidence', 'cargo test --workspace --frozen'),
        ('release', '##[group]Run cargo build --workspace --release --frozen', 'cargo test --workspace --release --frozen'),
    ):
        start = next(pos for pos in groups if lines[pos] == marker)
        end = next(pos for pos in groups if pos > start)
        if not any(command in line for line in lines[start:end]):
            raise ValueError('Workspace command absent')
        profiles[profile] = {'command': command, **summarize(lines, start, end)}
        spans.append((start, end))
    excluded = []
    for index, start in enumerate(groups):
        end = groups[index + 1] if index + 1 < len(groups) else len(lines)
        if any(start == included for included, _ in spans):
            continue
        results = [(pos, RESULT.fullmatch(lines[pos].strip())) for pos in range(start, end)]
        results = [(pos, match) for pos, match in results if match is not None]
        if not results:
            continue
        excluded.append({
            'step_group': lines[start], 'log_first_line': start + 1, 'log_last_line': end,
            'result_lines': [pos + 1 for pos, _ in results],
            **{key: sum(int(match[index + 2]) for _, match in results) for index, key in enumerate(FIELDS)},
        })
    return {'log_file': name + '-job.log', 'bytes': len(raw), 'sha256': hashlib.sha256(raw).hexdigest(),
            'profiles': profiles, 'excluded_focused_steps': excluded}


def main():
    api = json.loads((ROOT / 'api-provenance.json').read_text(encoding='utf-8'))
    if (api['run']['id'], api['run']['head_sha'], api['run']['run_attempt'],
        api['run']['status'], api['run']['conclusion']) != (50612689116, COMMIT, 1, 'completed', 'success'):
        raise ValueError('API identity differs')
    for job in api['jobs']:
        if job['status'] != 'completed' or job['conclusion'] != 'success':
            raise ValueError('Job not successful')
    numeric = []
    for number, line in enumerate((ROOT / 'numeric-job.log').read_bytes().decode('utf-8').splitlines(), 1):
        match = re.fullmatch(r'(M1_[A-Z_]+) (\{.*\})', clean(line))
        if match:
            value = json.loads(match[2])
            if value.get('commit') != COMMIT or value.get('release_accepted') is not False:
                raise ValueError('Unexpected numeric report scope')
            numeric.append({'marker': match[1], 'log_line': number, 'report': value})
    if len(numeric) != 4:
        raise ValueError('Missing numeric review result')
    report = {
        'schema': 'pianino.rust-workspace.log-readback.v1', 'run_id': 50612689116,
        'run_attempt': 1, 'commit': COMMIT, 'api_provenance': 'api-provenance.json',
        'method': 'Sum exact test-result summaries only inside each complete workspace step; independently match every harness declaration and individual ok/ignored line.',
        'new_test_execution': False, 'artifact_download': False,
        'unique_logical_test_count_claimed': False,
        'linux': read_platform('linux'), 'windows': read_platform('windows'),
        'numeric': {'job_id': 156175836641, 'conclusion': 'success', 'result_count': 4,
                    'release_accepted': False, 'details': 'numeric-results.json'},
        'format': {'job_id': 156172383040, 'conclusion': 'success', 'scope': 'API metadata only'},
    }
    (ROOT / 'workspace-totals.json').write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    (ROOT / 'numeric-results.json').write_text(json.dumps(numeric, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({name: {profile: {key: value[key] for key in ('harnesses', 'declared_tests', *FIELDS)}
                             for profile, value in report[name]['profiles'].items()}
                      for name in ('linux', 'windows')}, indent=2))


if __name__ == '__main__':
    main()
