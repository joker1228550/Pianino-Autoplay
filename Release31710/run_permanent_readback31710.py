#!/usr/bin/env python3
"""Read the permanent feed with the published 3.17.9 client on native Windows."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import zipfile

from download_public31710 import download
from readback_contract31710 import (CHECKS, RESULT_FLAGS, safe_summary, validate_inputs,
    BASELINE_VERSION, BASELINE, BASELINE_APP_SHA, BASELINE_UPDATER_SHA)
from upgrade_contract31710 import (APP, RUNNER, VERSION,
    PRODUCTION_FILES, inspect_update, inventory, read, require, sha, verify_feed_shape, write_new)


def execute(command, cwd, log, timeout):
    with log.open('xb') as stream:
        process = subprocess.Popen([str(value) for value in command], cwd=cwd, stdout=stream, stderr=subprocess.STDOUT,
                                   creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
        try:
            return process.wait(timeout=timeout) == 0
        except subprocess.TimeoutExpired:
            subprocess.run(['taskkill', '/PID', str(process.pid), '/T', '/F'], stdout=stream, stderr=subprocess.STDOUT, timeout=20)
            process.wait(timeout=10)
            return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inputs', type=Path, required=True)
    parser.add_argument('--private-output', type=Path)
    parser.add_argument('--safe-output', type=Path)
    parser.add_argument('--verify-only', action='store_true')
    args = parser.parse_args()
    helpers = Path(__file__).resolve().parent
    pins = validate_inputs(args.inputs, helpers)
    if args.verify_only:
        print('PERMANENT_READBACK_PUBLIC_INPUTS_VERIFIED')
        return 0
    require(sys.platform == 'win32' and sys.version_info >= (3, 11), 'NATIVE_WINDOWS_REQUIRED')
    require(args.private_output is not None and args.safe_output is not None, 'READBACK_OUTPUTS_REQUIRED')
    private, output = args.private_output.resolve(), args.safe_output.resolve()
    require(not private.exists() and not output.exists() and not private.is_relative_to(helpers)
            and not output.is_relative_to(private) and not private.is_relative_to(output.parent), 'FRESH_SEPARATE_OUTPUTS_REQUIRED')
    private.mkdir(parents=True)
    record = safe_summary(pins, sha(args.inputs))
    try:
        record['failure_stage'] = 'DOWNLOAD_PUBLIC_INPUTS'
        paths = {'baseline': private / 'baseline.zip', 'feed': private / 'permanent-feed.json'}
        for role, pin in (('baseline', BASELINE), ('feed', pins['feed'])):
            download(pin['url'], pin['sha256'], pin['bytes'], paths[role], private / (role + '-download.json'),
                     'json' if role == 'feed' else 'zip', 200000 if role == 'feed' else 64 * 1024 * 1024)
        verify_feed_shape(paths['feed'], pins)
        baseline_hashes = inspect_update(paths['baseline'], BASELINE_VERSION, BASELINE_APP_SHA)
        require(baseline_hashes['Pianino.Updater.exe'] == BASELINE_UPDATER_SHA, 'PUBLISHED_BASELINE_DIFFERS')
        runtime = private / 'Runtime'
        runtime.mkdir()
        with zipfile.ZipFile(paths['baseline']) as archive:
            for name in PRODUCTION_FILES:
                path = runtime / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(archive.read('App/' + name))
        shutil.copyfile(runtime / (APP + '.config'), runtime / (RUNNER + '.config'))
        compiler = Path(os.environ['WINDIR']) / 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
        compiler_sha = sha(compiler)
        driver = runtime / RUNNER
        record['failure_stage'] = 'COMPILE_ORIGINAL_CLIENT_PROBE'
        command = [compiler, '/nologo', '/langversion:5', '/platform:anycpu', '/target:exe', '/r:System.Core.dll',
                   '/r:System.Web.Extensions.dll', '/r:System.Net.Http.dll', '/r:System.IO.Compression.dll',
                   '/r:' + str(runtime / APP), '/out:' + str(driver), helpers / 'VerifyPermanentReadback31710.cs']
        require(execute(command, runtime, private / 'compile.log', 60), 'READBACK_PROBE_COMPILE_FAILED')
        before = inventory(runtime)
        native_report = private / 'native-readback.json'
        downloads = private / 'Downloads'
        record['failure_stage'] = 'NATIVE_ORIGINAL_CLIENT_TRANSPORT'
        command = [driver, paths['feed'], pins['feed']['sha256'], pins['package']['sha256'],
                   pins['application_sha256'], downloads, native_report]
        native_passed = execute(command, runtime, private / 'native-run.log', 420)
        detail = read(native_report, 65536)
        native_checks = detail.get('checks')
        require(type(native_checks) is list and len(native_checks) <= len(CHECKS)
                and [row.get('name') for row in native_checks] == list(CHECKS[:len(native_checks)])
                and all(set(row) == {'name', 'passed'} and type(row['passed']) is bool for row in native_checks),
                'NATIVE_READBACK_CHECKS_REJECTED')
        record['checks'].update({row['name']: row['passed'] for row in native_checks})
        for flag in RESULT_FLAGS[:-1]:
            record[flag] = detail.get(flag) is True
        require(native_passed and detail.get('schema') == 'pianino-native-permanent-readback31710-v1'
                and detail.get('passed') is True and detail.get('driver_sha256') == sha(driver)
                and detail.get('original_client_version') == BASELINE_VERSION
                and detail.get('original_client_sha256') == BASELINE_APP_SHA
                and all(record[flag] for flag in RESULT_FLAGS[:-1])
                and len(native_checks) == len(CHECKS) and all(record['checks'].values())
                and all(detail.get(name) is False for name in ('installation_executed', 'rollback_executed',
                                                             'application_entrypoint_executed', 'updater_entrypoint_executed')),
                'NATIVE_PERMANENT_READBACK_INCOMPLETE')
        record['failure_stage'] = 'EXACT_PACKAGE_AND_IMMUTABLE_INPUTS'
        packages = list(downloads.glob('*.zip'))
        require(len(packages) == 1 and sha(packages[0]) == pins['package']['sha256']
                and packages[0].stat().st_size == pins['package']['bytes'], 'READBACK_DOWNLOAD_DIFFERS')
        inspect_update(packages[0], VERSION, pins['application_sha256'])
        require(inventory(runtime) == before and sha(compiler) == compiler_sha
                and sha(args.inputs) == record['inputs_sha256'] and validate_inputs(args.inputs, helpers) == pins
                and all(sha(paths[role]) == pin['sha256'] and paths[role].stat().st_size == pin['bytes']
                        for role, pin in (('baseline', BASELINE), ('feed', pins['feed']))), 'READBACK_INPUT_CHANGED')
        record.update({'passed': True, 'status': 'PASS_ANONYMOUS_ORIGINAL_CLIENT_READBACK',
                       'inputs_unchanged': True, 'failure_stage': 'NONE'})
    except Exception:
        # Deliberately export no exception text, paths, transport response data,
        # download-cache identifiers, process IDs, timings or private reports.
        pass
    finally:
        write_new(output, record)
    print('PERMANENT_READBACK_PASSED' if record['passed'] else 'PERMANENT_READBACK_FAILED')
    return 0 if record['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())

