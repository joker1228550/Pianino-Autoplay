#!/usr/bin/env python3
"""Independently validate private native evidence; export fixed public fields only."""
import argparse
import json
from pathlib import Path
import re

from upgrade_contract3173 import (APP, RUNNER, VERSION, BASELINE_VERSION, BASELINE, PLAYLIST, CHECKS,
    KEY_SHA, BASELINE_APP_SHA, PRESERVATION, baseline_files, digest, file_under, inspect_update,
    inventory, read, regular, require, sha, validate_inputs, verify_feed_shape, write_new)

STAGES = {'INPUTS', 'PRIVATE_RUN', 'HOST', 'PUBLIC_BYTES', 'PROBE_CLOSURE', 'NATIVE_CHECKS',
          'HEALTH', 'PRESERVATION', 'FINAL_CLOSURE', 'EXPORT', 'NONE'}
RUN_STAGES = {'PRE_RUN', 'INPUTS', 'DOWNLOADS', 'COMPILE', 'NATIVE_RUN', 'CLOSURE', 'NONE'}
RUN_OPERATIONS = set(('INPUTS_VALIDATION PLATFORM_RUNTIME HOST_VALIDATION COMPILER_BINDING '
    'DOWNLOAD_BASELINE DOWNLOAD_PLAYLIST DOWNLOAD_FEED DOWNLOAD_PACKAGE FEED_SHAPE PACKAGE_MANIFEST '
    'BASELINE_FILES PREPARE_PROBE COMPILE_PROBE BIND_PROBE EXECUTE_NATIVE READ_NATIVE_REPORT FINAL_INPUT_CLOSURE NONE').split())
REASONS = set(('NONE NOT_COMPLETED UNSUPPORTED_PLATFORM UNSUPPORTED_PYTHON PROCESS_TIMEOUT PROCESS_EXIT_NONZERO '
    'TIMEOUT NETWORK_ERROR FILE_NOT_FOUND ACCESS_DENIED IO_ERROR CONTRACT_REJECTED OTHER_EXCEPTION '
    'CHECK_FAILED CANCELLED TLS_ERROR CRYPTOGRAPHIC_ERROR INVALID_DATA WIN32_ERROR INVALID_ARGUMENT '
    'INVALID_OPERATION OWNED_PROCESSES_NOT_RETIRED').split())
ERROR_KINDS = set(('ValueError TypeError KeyError AttributeError AssertionError FileNotFoundError PermissionError '
    'OSError TimeoutError TimeoutExpired URLError HTTPError JSONDecodeError BadZipFile').split())
NATIVE_STAGES = set(('INITIALIZE HOST_AND_BASELINE VERIFY_STAGED_SIGNATURE READ_STAGED_FEED PREPARE_OWNED_INSTALLATION '
    'CREATE_OWNED_FIXTURES DOWNLOAD_PACKAGE PREPARE_PENDING_STATE START_OLD_APPLICATION WAIT_OLD_HELPER BIND_OLD_HELPER '
    'WAIT_OLD_EXIT WAIT_NEW_HEALTH VERIFY_INSTALLATION VERIFY_PRESERVATION VERIFY_HEALTH_EVIDENCE VERIFY_NEW_WINDOW '
    'CLOSE_NEW_APPLICATION VERIFY_SHUTDOWN_PRESERVATION ROLLBACK_START ROLLBACK_WAIT_RECEIPT ROLLBACK_BIND_HELPER '
    'ROLLBACK_WAIT_HELPER ROLLBACK_VERIFY_BYTES ROLLBACK_WAIT_WINDOW ROLLBACK_CLOSE_WINDOW ROLLBACK_VERIFY_PRESERVATION CLEANUP NONE').split())
DOWNLOAD_CLASSES = set(('login-required quota-denied permission-denied malware-denied normal-download-confirmation '
    'unrecognized-html archive data').split())
HTTP_CODES = {200, 301, 302, 303, 307, 308, 400, 401, 403, 404, 408, 429, 500, 502, 503, 504}
COMPILER_CODES = set(('CS0006 CS0012 CS0101 CS0103 CS0111 CS0117 CS0120 CS0122 CS0128 CS0136 CS0143 CS0165 '
    'CS0170 CS0234 CS0246 CS0266 CS0433 CS0507 CS0535 CS1002 CS1003 CS1026 CS1056 CS1061 CS1501 CS1502 CS1503 '
    'CS1617 CS1644 CS1674 CS1929 CS8026 CS_OTHER').split())
ROLLBACK_BOOL_FIELDS = ('rollback_main_enabled', 'rollback_main_input_idle', 'rollback_main_responsive',
    'rollback_main_ready', 'rollback_close_request_accepted', 'rollback_close_exited', 'rollback_close_exit_code_zero',
    'rollback_newer_profile_guard_observed', 'rollback_newer_profile_guard_acknowledged', 'rollback_newer_profile_protected')
PROFILE_GUARD_FIELDS = ('rollback_newer_profile_guard_observed', 'rollback_newer_profile_guard_acknowledged',
                       'rollback_newer_profile_protected')
DIALOG_KINDS = {'AUTHOR_USAGE_WARNING', 'APPLICATION_ERROR', 'SAVE_SESSION_WARNING',
                'RECOGNITION_CLOSE_CONFIRMATION', 'OTHER_DIALOG', 'OWNED_FORM'}


def allowed(value, choices, fallback='UNKNOWN'):
    return value if type(value) is str and value in choices else fallback


def sanitize_diagnostic(value):
    value = value if type(value) is dict else {}
    result = {
        'run_record': allowed(value.get('run_record'), {'MISSING', 'INVALID', 'PRESENT'}, 'MISSING'),
        'run_stage': allowed(value.get('run_stage'), RUN_STAGES),
        'run_operation': allowed(value.get('run_operation'), RUN_OPERATIONS),
        'run_reason_code': allowed(value.get('run_reason_code'), REASONS),
        'run_error_kind': allowed(value.get('run_error_kind'), ERROR_KINDS),
        'download_classification': allowed(value.get('download_classification'), DOWNLOAD_CLASSES),
        'download_http_status': value.get('download_http_status') if type(value.get('download_http_status')) is int
            and value['download_http_status'] in HTTP_CODES else 0,
        'native_record': allowed(value.get('native_record'), {'MISSING', 'INVALID', 'PRESENT'}, 'MISSING'),
        'native_stage': allowed(value.get('native_stage'), NATIVE_STAGES),
        'native_reason_code': allowed(value.get('native_reason_code'), REASONS),
        'last_passed_native_check': allowed(value.get('last_passed_native_check'), set(CHECKS), 'NONE'),
        'failed_native_check': allowed(value.get('failed_native_check'), set(CHECKS), 'NONE'),
        'native_checks_completed': value.get('native_checks_completed') if type(value.get('native_checks_completed')) is int
            and 0 <= value['native_checks_completed'] <= len(CHECKS) else 0,
        'compiler_error_codes': sorted({x for x in value.get('compiler_error_codes', []) if type(x) is str and x in COMPILER_CODES})
            if type(value.get('compiler_error_codes')) is list else [],
    }
    result.update({name: value.get(name) if type(value.get(name)) is bool else None for name in ROLLBACK_BOOL_FIELDS})
    result['rollback_dialog_kinds'] = sorted({x for x in value.get('rollback_dialog_kinds', [])
        if type(x) is str and x in DIALOG_KINDS}) if type(value.get('rollback_dialog_kinds')) is list else []
    return result


def failure_diagnostic(private_root, pins):
    """Read private evidence locally, projecting only fixed allowlisted categories."""
    root = Path(private_root) / 'Acceptance'
    result = {}
    try:
        run = read(file_under(root, 'upgrade-run3173.json'), 1024 * 1024)
    except FileNotFoundError:
        return sanitize_diagnostic(result)
    except Exception:
        result['run_record'] = 'INVALID'
        return sanitize_diagnostic(result)
    if type(run) is not dict or run.get('schema') != 'pianino-private-upgrade-run3173-v1' or run.get('version') != VERSION:
        result['run_record'] = 'INVALID'
        return sanitize_diagnostic(result)
    result.update({'run_record': 'PRESENT', 'run_stage': run.get('failure_stage'),
                   'run_operation': run.get('failure_operation'), 'run_reason_code': run.get('failure_reason_code'),
                   'run_error_kind': run.get('error_type')})
    role = allowed(run.get('download_role'), {'baseline', 'playlist', 'feed', 'package'}, None)
    if role is not None and pins is not None:
        try:
            pin = {'baseline': BASELINE, 'playlist': PLAYLIST, 'feed': pins['feed'], 'package': pins['package']}[role]
            receipt = read(file_under(root, 'Public/' + role + '.json'), 65536)
            responses = receipt.get('responses')
            if receipt.get('url') == pin['url'] and receipt.get('expected_sha256') == pin['sha256'] \
                    and type(responses) is list and 0 < len(responses) <= 2 and type(responses[-1]) is dict:
                result['download_classification'] = responses[-1].get('classification')
                result['download_http_status'] = responses[-1].get('http_status')
        except Exception:
            pass
    if run.get('failure_stage') == 'COMPILE':
        try:
            text = file_under(root, 'compile.log').read_text(encoding='utf-8-sig', errors='replace')
            codes = set(re.findall(r'\berror\s+(CS[0-9]{4})\s*:', text))
            result['compiler_error_codes'] = [code if code in COMPILER_CODES else 'CS_OTHER' for code in codes]
        except Exception:
            pass
    try:
        native = read(file_under(root, 'NativeHandoff/native-upgrade3173.json'), 1024 * 1024)
        result['native_record'] = 'INVALID'
        if type(native) is dict and native.get('schema') == 'pianino-native-update-handoff3173-v1' \
                and native.get('target_version') == VERSION and native.get('baseline_version') == BASELINE_VERSION:
            result.update({'native_record': 'PRESENT', 'native_stage': native.get('failure_stage'),
                           'native_reason_code': native.get('failure_reason_code')})
            result.update({name: native.get(name) for name in ROLLBACK_BOOL_FIELDS})
            result['rollback_dialog_kinds'] = native.get('rollback_dialog_kinds')
            checks = native.get('checks')
            if type(checks) is list and len(checks) <= len(CHECKS) and all(type(item) is dict and item.get('name') == CHECKS[i]
                    and type(item.get('passed')) is bool for i, item in enumerate(checks)):
                result['native_checks_completed'] = len(checks)
                for check in checks:
                    if check['passed']:
                        result['last_passed_native_check'] = check['name']
                    else:
                        result['failed_native_check'] = check['name']
                        break
    except FileNotFoundError:
        result['native_record'] = 'MISSING'
    except Exception:
        result['native_record'] = 'INVALID'
    return sanitize_diagnostic(result)


def validate_native(report, pins, driver_sha):
    require(report.get('schema') == 'pianino-native-update-handoff3173-v1' and report.get('passed') is True
            and report.get('status') == 'PASS_NATIVE_HANDOFF_AND_ROLLBACK'
            and report.get('target_version') == VERSION and report.get('baseline_version') == BASELINE_VERSION
            and report.get('native_windows') is True and report.get('driver_sha256') == driver_sha,
            'Native identity differs')
    checks = report.get('checks')
    require(type(checks) is list and len(checks) == report.get('checks_count') == len(CHECKS) == 34
            and [item.get('name') for item in checks] == CHECKS
            and all(item.get('passed') is True for item in checks), 'Native checks incomplete')
    require(report.get('signed_feed_sha256') == pins['feed']['sha256']
            and report.get('package_sha256') == pins['package']['sha256']
            and report.get('application_sha256') == pins['application_sha256']
            and report.get('staged_feed_url') == pins['feed']['url']
            and report.get('signed_package_url') == pins['package']['url'], 'Native public input binding differs')
    for name in ('original_app_entrypoint_launched', 'original_updater_helper_launched', 'new_app_health_acknowledged',
                 'original_feed_transport_executed', 'original_package_transport_executed', 'owned_processes_retired',
                 *PROFILE_GUARD_FIELDS, *PRESERVATION):
        require(report.get(name) is True, 'Required native observation missing')
    require(report.get('native_rollback_process') == 'PASS_ACTUAL_HELPER_AND_RESTORED_MAIN_WINDOW'
            and report.get('real_user_installation_modified') is False and report.get('cleanup_errors') == []
            and report.get('original_playlist_files_preserved') == 128 and report.get('error') is None
            and type(report.get('usage_notice_dismissed')) is int and report['usage_notice_dismissed'] > 0,
            'Native lifecycle incomplete')


def verify_newer_profile_preservation(native_root, report):
    before = file_under(native_root, 'private-owned/newer-settings-before-rollback.json')
    after = file_under(native_root, 'private-owned/profile/settings/settings.json')
    require(0 < before.stat().st_size <= 1048576 and after.stat().st_size == before.stat().st_size,
            'Owned newer settings size differs')
    require(sha(before) == report.get('rollback_newer_settings_sha256_before')
            == report.get('rollback_newer_settings_sha256_after') == sha(after)
            and before.read_bytes() == after.read_bytes(), 'Rollback modified the protected newer settings')
    settings = read(before, 1048576)
    require(type(settings) is dict and settings.get('Format') == 1 and settings.get('Release') == VERSION
            and settings.get('Application') == 'Tower_Unite_Instrument_Autoplayer.Properties.Settings'
            and type(settings.get('Values')) is dict, 'Expected newer settings version missing')


def public_summary(pins, passed, stage, diagnostic=None):
    require(stage in STAGES, 'Unknown export stage')
    result = {'schema': 'pianino-private-upgrade-acceptance3173-v1', 'version': VERSION,
              'original_client_version': BASELINE_VERSION, 'passed': bool(passed),
              'status': 'PASS_PRIVATE_NATIVE_UPGRADE_AND_ROLLBACK' if passed else 'FAIL_PRIVATE_VALIDATION',
              'failure_stage': 'NONE' if passed else stage, 'private_artifacts_exported': False,
              'private_key_exported': False, 'stable_feed_written': False, 'publication_ready': False}
    if pins is not None:
        # These fields come only from the reviewed strict public input schema.
        result.update({name: pins[name] for name in ('candidate_source_tree_sha256', 'candidate_native_report_sha256',
                                                     'candidate_build_identity_sha256', 'application_sha256')})
        result.update({'feed_sha256': pins['feed']['sha256'], 'feed_bytes': pins['feed']['bytes'],
                       'package_sha256': pins['package']['sha256'], 'package_bytes': pins['package']['bytes'],
                       'public_key_xml_sha256': KEY_SHA})
    if passed:
        result.update({'native_windows': True, 'native_checks': 34, 'original_playlist_files_preserved': 128,
                       'original_transport_verified': True, 'anonymous_public_downloads_verified': True,
                       'genuine_new_main_window_health_verified': True, 'native_helper_rollback_verified': True,
                       'owned_processes_retired': True, 'full_private_contract_validated': True})
        result.update({name: True for name in PRESERVATION})
        result.update({name: True for name in PROFILE_GUARD_FIELDS})
    else:
        result['failure_diagnostic'] = sanitize_diagnostic(diagnostic)
    return result


def verify_private(private_root, pins, input_path, stage):
    evidence = Path(private_root) / 'Acceptance'
    stage('PRIVATE_RUN')
    run = read(file_under(evidence, 'upgrade-run3173.json'))
    require(run.get('schema') == 'pianino-private-upgrade-run3173-v1' and run.get('passed') is True
            and run.get('version') == VERSION and run.get('baseline_version') == BASELINE_VERSION
            and run.get('native_windows') is True and run.get('private_key_present') is False
            and run.get('published') is False and run.get('inputs_unchanged') is True
            and run.get('runtime_unchanged') is True and run.get('failure_stage') == 'NONE'
            and run.get('inputs_sha256') == sha(input_path) and run.get('error') is None, 'Private run incomplete')
    stage('HOST')
    env_path = file_under(private_root, 'Windows/environment.json')
    environment = read(env_path)
    require(sha(env_path) == run.get('environment_sha256') == sha(file_under(evidence, 'native-environment.json'))
            and environment.get('schema') == 'pianino-windows-environment3170-v1'
            and environment.get('status') == 'PASS_ENVIRONMENT_ONLY'
            and environment.get('native_windows') is True and environment.get('interactive') is True
            and environment.get('mono') is False and environment.get('is_mono') is False
            and environment.get('framework_release', 0) >= 528040
            and environment.get('script_sha256') == pins['harness_files_sha256']['WindowsEnvironment3173.ps1']
            and all(sha(path) == value for path, value in environment['host_files'].items()), 'Host binding differs')
    stage('PUBLIC_BYTES')
    paths = {}
    for role, pin in {'baseline': BASELINE, 'playlist': PLAYLIST, 'feed': pins['feed'], 'package': pins['package']}.items():
        paths[role] = file_under(evidence, 'private-owned/' + role + ('.json' if role == 'feed' else '.zip'))
        receipt = read(file_under(evidence, 'Public/' + role + '.json'))
        require(sha(paths[role]) == pin['sha256'] and paths[role].stat().st_size == pin['bytes']
                and receipt.get('passed') is True and receipt.get('anonymous') is True
                and receipt.get('authorization_header') is False and receipt.get('url') == pin['url']
                and receipt.get('sha256') == pin['sha256'] and receipt.get('bytes') == pin['bytes'], 'Public bytes/transport differ')
    verify_feed_shape(paths['feed'], pins)
    require(inspect_update(paths['package'], VERSION, pins['application_sha256']) == run['candidate_runtime_files_sha256'], 'Package manifest differs')
    baseline = baseline_files(paths['baseline'], paths['playlist'])
    stage('PROBE_CLOSURE')
    runtime = evidence / 'private-owned/baseline-runtime'
    driver_sha = sha(file_under(runtime, RUNNER))
    expected = {name: digest(data) for name, data in baseline.items()}
    expected[RUNNER], expected[RUNNER + '.config'] = driver_sha, expected[APP + '.config']
    require(driver_sha == run['driver_sha256'] and sha(file_under(runtime, APP)) == BASELINE_APP_SHA
            and inventory(runtime) == run['probe_runtime_files_sha256'] == expected
            and run['driver_source_sha256'] == pins['harness_files_sha256']['VerifyNativeUpgrade3173.cs']
            and sha(run['compiler_path']) == run['compiler_sha256'], 'Probe executable/input closure differs')
    for role, timeout in (('compile', 60), ('run', 720)):
        execution = run[role]
        require(execution.get('exit_code') == 0 and execution.get('timed_out') is False
                and execution.get('timeout_seconds') == timeout
                and execution.get('log_sha256') == sha(file_under(evidence, role + '.log')), 'Native execution failed')
    stage('NATIVE_CHECKS')
    native_root = evidence / 'NativeHandoff'
    report_path = file_under(native_root, 'native-upgrade3173.json')
    report = read(report_path)
    require(sha(report_path) == run['native_report_sha256'], 'Native report changed')
    validate_native(report, pins, driver_sha)
    stage('HEALTH')
    health = read(file_under(native_root, 'health-confirmation.json'))
    require(health.get('Version') == VERSION and re.fullmatch('[0-9a-f]{32}', health.get('Token', '')) is not None,
            'Real health confirmation missing')
    state = read(file_under(native_root, 'health-state.json'))
    require(state.get('HealthVersion') == VERSION and state.get('HealthConfirmed') is True
            and state.get('HealthToken') == health['Token'], 'Health attempt differs')
    require('Main window and profile confirmed healthy.' in file_under(native_root, 'native-update-result.log').read_text(encoding='utf-8-sig'),
            'Real updater acknowledgment missing')
    require(file_under(native_root, 'updated-3173-main-window.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'), 'Main-window capture missing')
    stage('PRESERVATION')
    verify_newer_profile_preservation(native_root, report)
    fixture = report['recognition_fixture']
    owned = (native_root / 'private-owned').resolve()
    for key, before, after in (('queue_file', 'queue_sha256_before', 'queue_sha256_after'),
                               ('midi_file', 'midi_sha256_before', 'midi_sha256_after'),
                               ('metadata_file', 'metadata_sha256_before', 'metadata_sha256_after')):
        path = regular(fixture[key])
        require(path.resolve().is_relative_to(owned) and sha(path) == fixture[before] == fixture[after], 'Recognition data changed')
    require(fixture.get('scope') == 'OWNED_SYNTHETIC_3172_QUEUE_PRESERVATION' and fixture.get('created_by_version') == BASELINE_VERSION
            and fixture.get('real_model_inference') is False and fixture.get('source_files_preserved') is True
            and fixture.get('interrupted_job_sha256_before') == fixture.get('interrupted_job_sha256_after'), 'Recognition fixture differs')
    for path, expected_hash in fixture['source_files_sha256'].items():
        require(regular(path).resolve().is_relative_to(owned) and sha(path) == expected_hash, 'Owned source changed')
    require(sha(file_under(native_root, 'private-owned/App/' + APP)) == BASELINE_APP_SHA, 'Rollback did not restore original bytes')
    stage('FINAL_CLOSURE')
    require(sha(report_path) == run['native_report_sha256'] and sha(input_path) == run['inputs_sha256'], 'Final input closure changed')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inputs', type=Path, required=True)
    parser.add_argument('--private-root', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    state, pins, passed = ['INPUTS'], None, False
    try:
        pins = validate_inputs(args.inputs, Path(__file__).resolve().parent)
        require(not args.output.exists() and not args.output.is_symlink(), 'Fresh safe output required')
        verify_private(args.private_root, pins, args.inputs, lambda value: state.__setitem__(0, value))
        require(validate_inputs(args.inputs, Path(__file__).resolve().parent) == pins, 'Helpers changed')
        passed = True
    except Exception:
        passed = False
    try:
        # A new object is constructed exclusively from fixed keys, public pins and
        # booleans. No arbitrary private dictionary/string is serialized here.
        args.output.mkdir(parents=True, exist_ok=False)
        diagnostic = None if passed else failure_diagnostic(args.private_root, pins)
        write_new(args.output / 'acceptance.json', public_summary(pins, passed, state[0], diagnostic))
    except Exception:
        print('PRIVATE_ACCEPTANCE_EXPORT_FAILED')
        return 1
    print('PASS_PRIVATE_NATIVE_UPGRADE_AND_ROLLBACK' if passed else 'FAIL_PRIVATE_VALIDATION_' + state[0])
    return 0 if passed else 1


if __name__ == '__main__':
    raise SystemExit(main())
