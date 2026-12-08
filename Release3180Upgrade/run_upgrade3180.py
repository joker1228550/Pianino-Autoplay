#!/usr/bin/env python3
"""Run original-client transport, real handoff and rollback in private Windows CI."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import urllib.error

from download_public3180 import download
from upgrade_contract3180 import (APP, RUNNER, VERSION, BASELINE_VERSION, BASELINE, HOTKEY_SCENARIOS,
    baseline_files, inspect_update, inventory, read, require, sha, validate_inputs, verify_feed_shape, write_new)


def execute(command, cwd, log, timeout):
    with log.open('xb') as stream:
        process = subprocess.Popen([str(x) for x in command], cwd=cwd, stdout=stream, stderr=subprocess.STDOUT,
                                   creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
        record = {'command': [str(x) for x in command], 'process_id': process.pid,
                  'timeout_seconds': timeout, 'timed_out': False}
        try:
            record['exit_code'] = process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            record['timed_out'] = True
            cleanup = subprocess.run(['taskkill', '/PID', str(process.pid), '/T', '/F'], capture_output=True, timeout=20)
            record['owned_tree_cleanup_exit_code'] = cleanup.returncode
            try:
                record['exit_code'] = process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                record['exit_code'] = None
    record['log_sha256'] = sha(log)
    return record


def failure_reason(error, record):
    """Fixed categories only; complete exception text stays in private evidence."""
    if record.get('failure_operation') == 'PLATFORM_RUNTIME':
        if sys.platform != 'win32':
            return 'UNSUPPORTED_PLATFORM'
        if sys.version_info < (3, 11):
            return 'UNSUPPORTED_PYTHON'
    for name in ('compile', 'run'):
        execution = record.get(name)
        if type(execution) is dict and execution.get('timed_out') is True:
            return 'PROCESS_TIMEOUT'
    if record.get('failure_operation') in ('COMPILE_PROBE', 'EXECUTE_NATIVE'):
        execution = record.get('compile' if record['failure_operation'] == 'COMPILE_PROBE' else 'run')
        if type(execution) is dict and execution.get('exit_code') != 0:
            return 'PROCESS_EXIT_NONZERO'
    if isinstance(error, (TimeoutError, subprocess.TimeoutExpired)):
        return 'TIMEOUT'
    if isinstance(error, urllib.error.URLError):
        return 'NETWORK_ERROR'
    if isinstance(error, FileNotFoundError):
        return 'FILE_NOT_FOUND'
    if isinstance(error, PermissionError):
        return 'ACCESS_DENIED'
    if isinstance(error, OSError):
        return 'IO_ERROR'
    if isinstance(error, ValueError):
        return 'CONTRACT_REJECTED'
    return 'OTHER_EXCEPTION'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inputs', type=Path, required=True)
    parser.add_argument('--environment', type=Path)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--verify-only', action='store_true')
    args = parser.parse_args()
    helpers = Path(__file__).resolve().parent
    if args.verify_only:
        validate_inputs(args.inputs, helpers)
        print('UPGRADE_PUBLIC_INPUTS_VERIFIED')
        return 0
    require(args.environment is not None and args.output is not None, 'Missing execution locations')
    output = args.output.resolve()
    require(not output.exists() and not output.is_relative_to(helpers), 'Fresh private output required')
    output.mkdir(parents=True)
    private = output / 'private-owned'
    private.mkdir()
    record = {'schema': 'pianino-private-upgrade-run3180-v1', 'passed': False, 'version': VERSION,
              'baseline_version': BASELINE_VERSION, 'failure_stage': 'PRE_RUN',
              'failure_operation': 'INPUTS_VALIDATION', 'failure_reason_code': 'NOT_COMPLETED',
              'private_key_present': False, 'published': False, 'native_windows': sys.platform == 'win32'}
    try:
        pins = validate_inputs(args.inputs, helpers)
        record['inputs_sha256'] = sha(args.inputs)
        record['failure_operation'] = 'PLATFORM_RUNTIME'
        require(sys.platform == 'win32' and sys.version_info >= (3, 11), 'Native Windows Python 3.11+ required')
        record['failure_stage'], record['failure_operation'] = 'INPUTS', 'HOST_VALIDATION'
        environment = read(args.environment)
        require(environment.get('schema') == 'pianino-windows-environment3170-v1'
                and environment.get('status') == 'PASS_ENVIRONMENT_ONLY' and environment.get('native_windows') is True
                and environment.get('interactive') is True and environment.get('mono') is False
                and environment.get('is_mono') is False and environment.get('framework_release', 0) >= 528040
                and all(sha(path) == value for path, value in environment['host_files'].items()), 'Native host invalid')
        record['environment_sha256'] = sha(args.environment)
        shutil.copyfile(args.environment, output / 'native-environment.json')
        record['failure_operation'] = 'COMPILER_BINDING'
        compiler = Path(os.environ['WINDIR']) / 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
        record['compiler_sha256'] = sha(compiler)
        record['compiler_path'] = str(compiler)
        record['failure_stage'] = 'DOWNLOADS'
        deliveries = output / 'Public'
        deliveries.mkdir()
        roles = {'baseline': BASELINE, 'feed': pins['feed'], 'package': pins['package']}
        paths = {}
        for role, pin in roles.items():
            record['failure_operation'], record['download_role'] = 'DOWNLOAD_' + role.upper(), role
            path = private / (role + ('.json' if role == 'feed' else '.zip'))
            download(pin['url'], pin['sha256'], pin['bytes'], path, deliveries / (role + '.json'),
                     'json' if role == 'feed' else 'zip', 200000 if role == 'feed' else 64 * 1024 * 1024)
            paths[role] = path
        record['failure_operation'] = 'FEED_SHAPE'
        verify_feed_shape(paths['feed'], pins)
        record['failure_operation'] = 'PACKAGE_MANIFEST'
        record['candidate_runtime_files_sha256'] = inspect_update(paths['package'], VERSION, pins['application_sha256'])
        record['failure_operation'] = 'BASELINE_FILES'
        baseline = baseline_files(paths['baseline'])
        record['failure_operation'] = 'PREPARE_PROBE'
        runtime = private / 'baseline-runtime'
        runtime.mkdir()
        for name, data in baseline.items():
            path = runtime / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        shutil.copyfile(runtime / (APP + '.config'), runtime / (RUNNER + '.config'))
        driver = runtime / RUNNER
        source = helpers / 'VerifyNativeUpgrade3180.cs'
        record['failure_stage'], record['failure_operation'] = 'COMPILE', 'COMPILE_PROBE'
        command = [compiler, '/nologo', '/langversion:5', '/platform:anycpu', '/target:exe', '/r:System.Core.dll',
                   '/r:System.Web.Extensions.dll', '/r:System.Net.Http.dll', '/r:System.Drawing.dll',
                   '/r:System.Configuration.dll', '/r:' + str(runtime / APP), '/out:' + str(driver), source]
        record['compile'] = execute(command, helpers, output / 'compile.log', 60)
        require(record['compile']['exit_code'] == 0 and not record['compile']['timed_out'], 'Original-client probe compile failed')
        record['failure_operation'] = 'BIND_PROBE'
        before = inventory(runtime)
        record['probe_runtime_files_sha256'] = before
        record['driver_sha256'] = sha(driver)
        record['driver_source_sha256'] = sha(source)
        record['failure_stage'], record['failure_operation'] = 'NATIVE_RUN', 'EXECUTE_NATIVE'
        record['scenarios'] = []
        for scenario in HOTKEY_SCENARIOS:
            record['active_scenario'] = scenario
            record['failure_operation'] = 'EXECUTE_NATIVE'
            destination = output / 'NativeHandoff' / scenario
            command = [driver, runtime, paths['feed'], paths['package'], destination,
                       pins['application_sha256'], pins['feed']['url'], scenario]
            execution = execute(command, runtime, output / ('run-' + scenario + '.log'), 720)
            record['run'] = execution  # The currently active process supplies safe failure diagnostics.
            scenario_record = {'name': scenario, 'run': execution}
            record['scenarios'].append(scenario_record)
            require(execution['exit_code'] == 0 and not execution['timed_out'], 'Native handoff/rollback scenario failed')
            record['failure_operation'] = 'READ_NATIVE_REPORT'
            detail = read(destination / 'native-upgrade3180.json')
            scenario_record['native_report_sha256'] = sha(destination / 'native-upgrade3180.json')
            require(detail.get('passed') is True and detail.get('owned_processes_retired') is True
                    and detail.get('hotkey_scenario') == scenario
                    and detail.get('expected_hotkeys') == list(HOTKEY_SCENARIOS[scenario]), 'Native scenario did not finish')
            require(inventory(runtime) == before, 'The next scenario must start from the same exact original runtime')
        record['failure_stage'], record['failure_operation'] = 'CLOSURE', 'FINAL_INPUT_CLOSURE'
        require(inventory(runtime) == before and sha(compiler) == record['compiler_sha256']
                and sha(args.inputs) == record['inputs_sha256'] and validate_inputs(args.inputs, helpers) == pins
                and sha(args.environment) == record['environment_sha256']
                and all(sha(path) == value for path, value in environment['host_files'].items())
                and all(sha(paths[role]) == pin['sha256'] and paths[role].stat().st_size == pin['bytes']
                        for role, pin in roles.items()), 'An input changed during the fixture')
        record.update({'passed': True, 'runtime_unchanged': True, 'inputs_unchanged': True, 'failure_stage': 'NONE',
                       'failure_operation': 'NONE', 'failure_reason_code': 'NONE'})
    except Exception as error:
        # This complete record and console output remain inside CI. The independent
        # exporter copies neither error text nor any private paths, hashes or IDs.
        record['error_type'], record['error'] = type(error).__name__, str(error)
        record['failure_reason_code'] = failure_reason(error, record)
    finally:
        write_new(output / 'upgrade-run3180.json', record)
    print('PRIVATE_UPGRADE_PASSED' if record['passed'] else 'PRIVATE_UPGRADE_FAILED')
    return 0 if record['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())


