#!/usr/bin/env python3
"""One controlled production UI rebind observation, not release acceptance."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import sys

HERE = Path(__file__).resolve().parent
CONFIG = json.loads((HERE / 'numeric-rebind-inputs3180.json').read_text(encoding='utf-8'))
APP = 'Tower Unite Instrument Autoplayer.exe'
PROBE = 'NativeNumericRebindProbe3180.exe'


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    path = Path(path)
    require(path.is_file() and not path.is_symlink(), 'Missing or linked probe input')
    return hashlib.sha256(path.read_bytes()).hexdigest()


def write_new(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open('x', encoding='utf-8', newline='\n') as stream:
        json.dump(value, stream, ensure_ascii=False, indent=2, sort_keys=True)
        stream.write('\n')


def helper(args):
    workflow = args.workflow_checkout.resolve(strict=True)
    folder = workflow / 'Release3180History'
    actual = {p.relative_to(folder).as_posix(): sha(p) for p in folder.rglob('*') if p.is_file()}
    require(actual == CONFIG['history_helper_files_sha256'], 'Reviewed History02 helper closure changed')
    require(HERE == workflow / 'Release3180Rebind', 'Use the reviewed helper from the workflow checkout')
    require(sha(workflow / '.github/workflows/pianino-numeric-rebind3180.yml')
            == sha(HERE / 'pianino-numeric-rebind3180.yml'), 'Rebind workflow and reviewed mirror differ')
    spec = importlib.util.spec_from_file_location('known_history02_helper3180', folder / 'run_history_repeat3180.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def probe(args):
    old = helper(args)
    binding = old.existing_binding(args)
    runtime = old.runtime_binding(args.root)
    validation = old.validation_module(args)
    _, native = validation.modules(args.root)
    host = native.environment_host(args.root / 'Evidence/Windows/environment.json')
    source = HERE / 'NativeNumericRebindProbe3180.cs'
    require(sha(source) == CONFIG['probe_source_sha256'], 'Rebind probe source changed')
    evidence = args.root / 'Evidence/NumericRebind'
    evidence.mkdir()
    folder, work, temporary = (args.root / name for name in ('RebindRuntime', 'RebindWork', 'RebindTemp'))
    folder.mkdir(); work.mkdir(); temporary.mkdir()
    for relative, expected in runtime['files'].items():
        target = folder / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(args.root / 'Runtime' / relative, target)
        require(sha(target) == expected, 'Copied runtime differs from frozen native08')
    executable = folder / PROBE
    config = folder / (PROBE + '.config')
    shutil.copyfile(args.root / 'Runtime' / (APP + '.config'), config)
    compiler = Path(os.environ['SystemRoot']) / 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    record = {
        'schema': 'pianino-numeric-rebind-execution3180-v1', 'status': 'ERROR',
        'workflow_commit': binding['workflow_commit'], 'workflow_run_id': binding['workflow_run_id'],
        'pinned_candidate_commit': binding['pinned_candidate_commit'], 'host': host,
        'probe_source_sha256': sha(source), 'compiler_sha256': sha(compiler),
        'probe_helper_files_sha256': old.inventory(HERE),
        'history_helper_files_sha256': CONFIG['history_helper_files_sha256'],
        'application_sha256': runtime['files'][APP],
        'tests_sha256': runtime['files']['Pianino.RegressionTests.exe'],
        'original_gate_repeated': False, 'critical_updates_per_case': 1, 'cases': ['A', 'B'],
        'scope': 'Controlled rebind invariant with fresh owned profiles. Historical native08 causality remains unproven.'
    }
    try:
        command = [compiler, '/nologo', '/target:exe', '/platform:x64',
                   '/reference:System.Windows.Forms.dll', '/reference:System.Drawing.dll',
                   '/reference:System.Core.dll', '/reference:System.Web.Extensions.dll',
                   '/reference:System.Configuration.dll', '/reference:' + str(folder / APP),
                   '/reference:' + str(folder / 'DarkUI.dll'), '/out:' + str(executable), source]
        compiled = validation.command_log(command, evidence / 'compile.log', timeout=30)
        record['compile'] = compiled
        require(compiled['exit_code'] == 0 and not compiled['timed_out'], 'Rebind probe did not compile')
        record['probe_executable_sha256'] = sha(executable)
        record['probe_config_sha256'] = sha(config)
        environment = os.environ.copy()
        environment['TEMP'] = environment['TMP'] = str(temporary)
        variables = ['PIANINO_PROFILE_ROOT', 'PIANINO_SETTINGS_PROFILE', 'PIANINO_PLAYLIST_PROFILE',
                     'PIANINO_BROWSER_PROFILE', 'PIANINO_LOGS_PROFILE']
        for index, name in enumerate(variables):
            environment[name] = str(work / 'A' if index == 0 else work / 'A' / ('profile-' + str(index)))
        environment['PIANINO_OFFLINE_METADATA'] = '1'
        execution = validation.command_log([executable, work], evidence / 'run.log', cwd=folder,
                                            env=environment, timeout=90)
        record['process'] = execution
        output = work / 'report.json'
        require(not execution['timed_out'] and output.is_file() and output.stat().st_size <= 8 * 1024 * 1024,
                'Rebind report missing, oversized or timed out')
        observed = json.loads(output.read_text(encoding='utf-8-sig'))
        require(observed.get('schema') == 'pianino-numeric-rebind-probe3180-v1', 'Unknown rebind report schema')
        require(observed.get('applicationSha256') == runtime['files'][APP]
                and observed.get('testsSha256') == runtime['files']['Pianino.RegressionTests.exe'],
                'Loaded assemblies differ from frozen native08')
        shutil.copyfile(output, evidence / 'report.json')
        record['report_sha256'] = sha(evidence / 'report.json')
        record['status'] = observed['status']
        require(execution['exit_code'] == 0 and observed['status'] in
                ('OBSERVED_DOCUMENT_MUTATION', 'OBSERVED_NO_DOCUMENT_MUTATION'), 'Controlled observation was incomplete')
        for name in ('A', 'B'):
            case = observed[name]
            require(case.get('completed') is True and case.get('fakeKeyboardCalls') == 0,
                    'Rebind case did not complete without keyboard calls')
            for prefix in ('before', 'after'):
                require(hashlib.sha256(case[prefix + 'DocumentJson'].encode()).hexdigest()
                        == case[prefix + 'DocumentSha256'], 'Document evidence hash differs')
    except Exception as error:
        record['status'] = 'ERROR'
        record['error_type'] = type(error).__name__
        record['error'] = str(error)[:2048]
    finally:
        validation.verify_source(args.root / 'CandidateA', old.source_binding(args.root, binding))
        old.runtime_binding(args.root)
        copied = old.inventory(folder)
        require(all(copied.get(name) == digest for name, digest in runtime['files'].items()),
                'Probe runtime copy changed a frozen dependency')
        require(set(copied) - set(runtime['files']) <= {PROBE, PROBE + '.config'}, 'Unexpected file in probe runtime')
        record['source_unchanged'] = record['original_runtime_unchanged'] = record['copied_dependencies_unchanged'] = True
        write_new(evidence / 'identity.json', record)
    require(record['status'] in ('OBSERVED_DOCUMENT_MUTATION', 'OBSERVED_NO_DOCUMENT_MUTATION'),
            'Rebind observation failed; preserve its evidence without calling the historical issue fixed')


def export(args):
    root = args.root.resolve()
    require(root == Path(os.environ['RUNNER_TEMP']).resolve() / 'pianino3180-history', 'Unexpected owned root')
    target = root / 'RebindSafeExport'
    require(not target.exists(), 'Do not replace earlier exported evidence')
    target.mkdir(parents=True)
    evidence = root / 'Evidence'
    selected = []
    for pattern in ('source-identity.json', 'history-*-binding.json', 'download-*.log',
                    'Build/*.json', 'Build/*.log', 'Windows/*.json', 'Windows/windows-desktop.png',
                    'NumericRebind/*.json', 'NumericRebind/*.log'):
        selected.extend(evidence.glob(pattern))
    exported, total = {}, 0
    for path in sorted(set(selected)):
        require(path.is_file() and not path.is_symlink() and path.resolve().is_relative_to(evidence.resolve()),
                'Unexpected export path')
        data = path.read_bytes()
        require(len(data) <= 8 * 1024 * 1024, 'Evidence file too large')
        total += len(data)
        require(total <= 64 * 1024 * 1024, 'Evidence exceeds total bound')
        name = 'Evidence/' + path.relative_to(evidence).as_posix()
        destination = target / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        with destination.open('xb') as stream:
            stream.write(data)
        exported[name] = hashlib.sha256(data).hexdigest()
    require(exported, 'No rebind evidence to export')
    write_new(target / 'export-identity.json', {
        'schema': 'pianino-numeric-rebind-export3180-v1', 'files_sha256': exported,
        'files': len(exported), 'bytes': total, 'private_profiles_exported': False,
        'source_or_runtime_exported': False, 'historical_native08_cause_fixed_claimed': False
    })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('stage', choices=('probe', 'export'))
    parser.add_argument('--root', type=Path, required=True)
    parser.add_argument('--pinned-checkout', type=Path, required=True)
    parser.add_argument('--workflow-checkout', type=Path, required=True)
    args = parser.parse_args()
    args.root = args.root.resolve()
    {'probe': probe, 'export': export}[args.stage](args)


if __name__ == '__main__':
    main()
