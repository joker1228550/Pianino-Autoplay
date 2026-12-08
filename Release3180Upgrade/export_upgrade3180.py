#!/usr/bin/env python3
"""Independently validate private native evidence; export fixed public fields only."""
import argparse
import json
import os
import ntpath
from pathlib import Path
import re

from upgrade_contract3180 import (APP, RUNNER, VERSION, BASELINE_VERSION, BASELINE, CHECKS, HOTKEY_SCENARIOS,
    KEY_SHA, BASELINE_APP_SHA, BASELINE_UPDATER_SHA, PRESERVATION, MIGRATION, HUD_SETTINGS, NEON_SETTINGS, baseline_files, digest, file_under, inspect_update,
    inventory, read, regular, require, sha, validate_inputs, verify_feed_shape, write_new)

STAGES = {'INPUTS', 'PRIVATE_RUN', 'HOST', 'PUBLIC_BYTES', 'PROBE_CLOSURE', 'NATIVE_CHECKS',
          'HEALTH', 'PRESERVATION', 'FINAL_CLOSURE', 'EXPORT', 'NONE'}
RUN_STAGES = {'PRE_RUN', 'INPUTS', 'DOWNLOADS', 'COMPILE', 'NATIVE_RUN', 'CLOSURE', 'NONE'}
RUN_OPERATIONS = set(('INPUTS_VALIDATION PLATFORM_RUNTIME HOST_VALIDATION COMPILER_BINDING '
    'DOWNLOAD_BASELINE DOWNLOAD_FEED DOWNLOAD_PACKAGE FEED_SHAPE PACKAGE_MANIFEST '
    'BASELINE_FILES PREPARE_PROBE COMPILE_PROBE BIND_PROBE EXECUTE_NATIVE READ_NATIVE_REPORT FINAL_INPUT_CLOSURE NONE').split())
REASONS = set(('NONE NOT_COMPLETED UNSUPPORTED_PLATFORM UNSUPPORTED_PYTHON PROCESS_TIMEOUT PROCESS_EXIT_NONZERO '
    'TIMEOUT NETWORK_ERROR FILE_NOT_FOUND ACCESS_DENIED IO_ERROR CONTRACT_REJECTED OTHER_EXCEPTION '
    'CHECK_FAILED CANCELLED TLS_ERROR CRYPTOGRAPHIC_ERROR INVALID_DATA WIN32_ERROR INVALID_ARGUMENT '
    'INVALID_OPERATION OWNED_PROCESSES_NOT_RETIRED').split())
ERROR_KINDS = set(('ValueError TypeError KeyError AttributeError AssertionError FileNotFoundError PermissionError '
    'OSError TimeoutError TimeoutExpired URLError HTTPError JSONDecodeError BadZipFile').split())
NATIVE_STAGES = set(('INITIALIZE HOST_AND_BASELINE VERIFY_STAGED_SIGNATURE READ_STAGED_FEED PREPARE_OWNED_INSTALLATION '
    'CREATE_OWNED_FIXTURES DOWNLOAD_PACKAGE PREPARE_PENDING_STATE START_OLD_APPLICATION WAIT_OLD_HELPER BIND_OLD_HELPER '
    'WAIT_OLD_EXIT WAIT_NEW_HEALTH VERIFY_INSTALLATION VERIFY_DEFAULT_MIGRATION VERIFY_PRESERVATION VERIFY_HEALTH_EVIDENCE VERIFY_NEW_WINDOW '
    'CLOSE_NEW_APPLICATION VERIFY_SHUTDOWN_PRESERVATION HOTKEY_RELAUNCH ROLLBACK_START ROLLBACK_WAIT_RECEIPT ROLLBACK_BIND_HELPER '
    'ROLLBACK_WAIT_HELPER ROLLBACK_VERIFY_BYTES ROLLBACK_WAIT_WINDOW ROLLBACK_CLOSE_WINDOW ROLLBACK_VERIFY_PRESERVATION ROLLBACK_VERIFY_PORTABLE_STARTUP CLEANUP NONE').split())
DOWNLOAD_CLASSES = set(('login-required quota-denied permission-denied malware-denied normal-download-confirmation '
    'unrecognized-html archive data').split())
HTTP_CODES = {200, 301, 302, 303, 307, 308, 400, 401, 403, 404, 408, 429, 500, 502, 503, 504}
COMPILER_CODES = set(('CS0006 CS0012 CS0101 CS0103 CS0111 CS0117 CS0120 CS0122 CS0128 CS0136 CS0143 CS0165 '
    'CS0170 CS0234 CS0246 CS0266 CS0433 CS0507 CS0535 CS1002 CS1003 CS1026 CS1056 CS1061 CS1501 CS1502 CS1503 '
    'CS1617 CS1644 CS1674 CS1929 CS8026 CS_OTHER').split())
NEW_APP_CLOSE_FIELDS = ('new_app_process_handle_retained', 'new_app_close_request_accepted',
    'new_app_close_exited', 'new_app_close_exit_code_zero')
ROLLBACK_IDENTITY_FIELDS = ('rollback_restored_application_bytes_exact', 'rollback_restored_updater_bytes_exact',
    'rollback_restored_application_version_exact', 'rollback_restored_channel_bytes_exact',
    'rollback_original_client_has_no_rollback_offer')
ROLLBACK_BOOL_FIELDS = ('rollback_main_enabled', 'rollback_main_input_idle', 'rollback_main_responsive',
    'rollback_main_ready', 'rollback_close_request_accepted', 'rollback_close_exited', 'rollback_close_exit_code_zero',
    'rollback_newer_profile_guard_observed', 'rollback_newer_profile_guard_acknowledged', 'rollback_newer_profile_protected') + ROLLBACK_IDENTITY_FIELDS
PROFILE_GUARD_FIELDS = ('rollback_newer_profile_guard_observed', 'rollback_newer_profile_guard_acknowledged',
                       'rollback_newer_profile_protected')
DIALOG_KINDS = {'AUTHOR_USAGE_WARNING', 'APPLICATION_ERROR', 'SAVE_SESSION_WARNING',
                'RECOGNITION_CLOSE_CONFIRMATION', 'OTHER_DIALOG', 'OWNED_FORM'}
SELECTED_SETTINGS = ('HasRunBefore', 'KeyboardMode', 'TempoChangesExplicitlyAllowed', 'AutoTuneKeyboard',
                     'SpeedMultiplier', 'SingleKeyHoldMs', 'ChordInternalDelayMs', 'MaxNotesPerBurst',
                     'BurstGapMs', 'GetSongBpmApiKey', 'OutputChoice')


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
        'hotkey_scenario': allowed(value.get('hotkey_scenario'), set(HOTKEY_SCENARIOS)),
        'native_stage': allowed(value.get('native_stage'), NATIVE_STAGES),
        'native_reason_code': allowed(value.get('native_reason_code'), REASONS),
        'last_passed_native_check': allowed(value.get('last_passed_native_check'), set(CHECKS), 'NONE'),
        'failed_native_check': allowed(value.get('failed_native_check'), set(CHECKS), 'NONE'),
        'native_checks_completed': value.get('native_checks_completed') if type(value.get('native_checks_completed')) is int
            and 0 <= value['native_checks_completed'] <= len(CHECKS) else 0,
        'compiler_error_codes': sorted({x for x in value.get('compiler_error_codes', []) if type(x) is str and x in COMPILER_CODES})
            if type(value.get('compiler_error_codes')) is list else [],
    }
    result.update({name: value.get(name) if type(value.get(name)) is bool else None for name in ROLLBACK_BOOL_FIELDS + NEW_APP_CLOSE_FIELDS})
    result['rollback_dialog_kinds'] = sorted({x for x in value.get('rollback_dialog_kinds', [])
        if type(x) is str and x in DIALOG_KINDS}) if type(value.get('rollback_dialog_kinds')) is list else []
    return result


def failure_diagnostic(private_root, pins):
    """Read private evidence locally, projecting only fixed allowlisted categories."""
    root = Path(private_root) / 'Acceptance'
    result = {}
    try:
        run = read(file_under(root, 'upgrade-run3180.json'), 1024 * 1024)
    except FileNotFoundError:
        return sanitize_diagnostic(result)
    except Exception:
        result['run_record'] = 'INVALID'
        return sanitize_diagnostic(result)
    if type(run) is not dict or run.get('schema') != 'pianino-private-upgrade-run3180-v1' or run.get('version') != VERSION:
        result['run_record'] = 'INVALID'
        return sanitize_diagnostic(result)
    result.update({'run_record': 'PRESENT', 'run_stage': run.get('failure_stage'),
                   'run_operation': run.get('failure_operation'), 'run_reason_code': run.get('failure_reason_code'),
                   'run_error_kind': run.get('error_type')})
    role = allowed(run.get('download_role'), {'baseline', 'feed', 'package'}, None)
    if role is not None and pins is not None:
        try:
            pin = {'baseline': BASELINE, 'feed': pins['feed'], 'package': pins['package']}[role]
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
        scenario = allowed(run.get('active_scenario'), set(HOTKEY_SCENARIOS), 'default')
        result['hotkey_scenario'] = scenario
        native = read(file_under(root, 'NativeHandoff/' + scenario + '/native-upgrade3180.json'), 1024 * 1024)
        result['native_record'] = 'INVALID'
        if type(native) is dict and native.get('schema') == 'pianino-native-update-handoff3180-v1' \
                and native.get('target_version') == VERSION and native.get('baseline_version') == BASELINE_VERSION:
            result.update({'native_record': 'PRESENT', 'native_stage': native.get('failure_stage'),
                           'native_reason_code': native.get('failure_reason_code')})
            result.update({name: native.get(name) for name in ROLLBACK_BOOL_FIELDS + NEW_APP_CLOSE_FIELDS})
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


def validate_native(report, pins, driver_sha, scenario):
    require(report.get('schema') == 'pianino-native-update-handoff3180-v1' and report.get('passed') is True
            and report.get('status') == 'PASS_NATIVE_HANDOFF_AND_ROLLBACK'
            and report.get('target_version') == VERSION and report.get('baseline_version') == BASELINE_VERSION
            and report.get('native_windows') is True and report.get('driver_sha256') == driver_sha
            and report.get('hotkey_scenario') == scenario
            and report.get('expected_hotkeys') == list(HOTKEY_SCENARIOS[scenario]),
            'Native identity differs')
    checks = report.get('checks')
    require(type(checks) is list and len(checks) == report.get('checks_count') == len(CHECKS) == 56
            and [item.get('name') for item in checks] == CHECKS
            and all(item.get('passed') is True for item in checks), 'Native checks incomplete')
    require(report.get('signed_feed_sha256') == pins['feed']['sha256']
            and report.get('package_sha256') == pins['package']['sha256']
            and report.get('application_sha256') == pins['application_sha256']
            and report.get('staged_feed_url') == pins['feed']['url']
            and report.get('signed_package_url') == pins['package']['url'], 'Native public input binding differs')
    for name in ('original_app_entrypoint_launched', 'original_updater_helper_launched', 'new_app_health_acknowledged',
                 'original_feed_transport_executed', 'original_package_transport_executed', 'owned_processes_retired',
                 *NEW_APP_CLOSE_FIELDS, *PROFILE_GUARD_FIELDS, *ROLLBACK_IDENTITY_FIELDS, *PRESERVATION, *MIGRATION):
        require(report.get(name) is True, 'Required native observation missing')
    require(report.get('native_rollback_process') == 'PASS_ACTUAL_HELPER_AND_RESTORED_MAIN_WINDOW'
            and report.get('real_user_installation_modified') is False and report.get('cleanup_errors') == []
            and report.get('original_playlist_files_preserved') == 128 and report.get('error') is None
            and type(report.get('usage_notice_dismissed')) is int and report['usage_notice_dismissed'] > 0,
            'Native lifecycle incomplete')


def verify_newer_profile_preservation(native_root, report):
    before = file_under(native_root, 'private-owned/newer-settings-before-rollback.json')
    after = file_under(native_root, 'private-owned/App/UserData/settings.json')
    require(0 < before.stat().st_size <= 1048576 and after.stat().st_size == before.stat().st_size,
            'Owned newer settings size differs')
    require(sha(before) == report.get('rollback_newer_settings_sha256_before')
            == report.get('rollback_newer_settings_sha256_after') == sha(after)
            and before.read_bytes() == after.read_bytes(), 'Rollback modified the protected newer settings')
    settings = read(before, 1048576)
    require(type(settings) is dict and settings.get('Format') == 1 and settings.get('Release') == VERSION
            and settings.get('Application') == 'Tower_Unite_Instrument_Autoplayer.Properties.Settings'
            and type(settings.get('Values')) is dict, 'Expected newer settings version missing')


def windows_profile_scope(application, settings, playlist):
    app = ntpath.normpath(str(application)).rstrip('\\/')
    def canonical(value):
        path = ntpath.normpath(str(value)).rstrip('\\/')
        identity = 'app:.' if path.casefold() == app.casefold() else (
            'app:' + path[len(app) + 1:].replace('\\', '/') if path.casefold().startswith(app.casefold() + '\\')
            else 'absolute:' + path)
        return identity.upper()
    first, second = canonical(settings), canonical(playlist)
    # .NET string.Length counts UTF-16 code units. Hosted fixture paths are
    # ordinary ASCII, but the independent verifier preserves the exact contract.
    framed = 'pianino-cache-scope-1\n' + str(len(first.encode('utf-16-le')) // 2) + ':' + first \
        + str(len(second.encode('utf-16-le')) // 2) + ':' + second
    return digest(framed.encode())[:32]


def verify_default_migration(native_root, report):
    """Verify the current published client's app-local data through install and rollback."""
    owned = (Path(native_root) / 'private-owned').resolve()
    app, settings = owned / 'App', owned / 'App/UserData'
    local = Path(os.environ['LOCALAPPDATA']).absolute()
    external_settings, external_studio = local / 'PianinoAutoplay', local / 'PianinoStudio'
    cache = app / 'Cache/profiles' / windows_profile_scope(app, settings, settings / 'playlist')
    fixture = report.get('migration_fixture')
    require(type(fixture) is dict and fixture.get('scope') == 'OWNED_DEFAULT_LOCAL_PROFILE'
            and fixture.get('synthetic_audio_only') is True and fixture.get('profile_overrides_absent') is True
            and fixture.get('legacy_settings') == str(external_settings) and fixture.get('legacy_studio') == str(external_studio)
            and fixture.get('local_settings') == str(settings) and fixture.get('cache_profile') == str(cache)
            and 'mappings' not in fixture, 'Published local storage identity differs')
    rows = fixture.get('files')
    require(type(rows) is list and 10 <= len(rows) <= 1000
            and len({row['source'] for row in rows}) == len(rows)
            and len({row['original_copy'] for row in rows}) == len(rows), 'Owned local file set differs')
    immutable, json_files, settings_files = 0, 0, 0
    for row in rows:
        require(type(row) is dict and set(row) == {'source', 'destination', 'original_copy', 'sha256', 'kind'},
                'Unexpected local data row')
        source, target, before = regular(row['source']), regular(row['destination']), regular(row['original_copy'])
        require(before.resolve().is_relative_to(owned / 'migration-before') and source == target
                and (target.resolve().is_relative_to(settings) or target.resolve().is_relative_to(cache))
                and sha(before) == row['sha256'], 'Local data path or original snapshot differs')
        kind = row['kind']
        if kind == 'settings':
            settings_files += 1
            require(target == settings / 'settings.json', 'Settings redirected elsewhere')
            original, actual = read(before, 1048576), read(target, 1048576)
            require(original.get('Format') == actual.get('Format') == 1
                    and original.get('Release') == BASELINE_VERSION and actual.get('Release') == VERSION
                    and original.get('Application') == actual.get('Application')
                    == 'Tower_Unite_Instrument_Autoplayer.Properties.Settings'
                    and all(key in original['Values'] and actual['Values'].get(key) == original['Values'][key] for key in SELECTED_SETTINGS),
                    'Selected settings were not preserved locally')
        elif kind == 'json':
            require(sha(target) == row['sha256'] and target.read_bytes() == before.read_bytes()
                    and read(target, 16 * 1024 * 1024) == read(before, 16 * 1024 * 1024), 'Local JSON was rewritten')
            json_files += 1
        else:
            require(kind == 'bytes' and sha(target) == row['sha256'] and target.read_bytes() == before.read_bytes(),
                    'Local binary/user data differs')
            immutable += 1
    require(settings_files == 1 and immutable == fixture.get('byte_identical_files') and immutable >= 10
            and json_files == fixture.get('unchanged_json_files') and json_files >= 3, 'Local preservation counts differ')
    recordings = fixture.get('recordings')
    require(type(recordings) is list and len(recordings) == 2
            and {item['state'] for item in recordings} == {'completed', 'interrupted'}
            and len({item['id'] for item in recordings}) == 2, 'Audio preservation fixtures differ')
    covered = {row['source'] for row in rows}
    for item in recordings:
        require(type(item) is dict and set(item) == {'id', 'state', 'directory'}
                and re.fullmatch('[0-9a-f]{32}', item['id']) is not None, 'Invalid owned audio record')
        directory = settings / 'diagnostics/game-audio' / item['id']
        require(item['directory'] == str(directory), 'Audio record escaped local storage')
        take_path, audio_path = file_under(directory, 'take.json'), file_under(directory, 'capture.wav')
        require(str(take_path) in covered and str(audio_path) in covered, 'Audio snapshot is incomplete')
        take = read(take_path, 16 * 1024 * 1024)
        require(take.get('Schema') == 1 and take.get('Id') == item['id'] and take.get('State') == item['state']
                and take.get('AudioSha256') == sha(audio_path) and take.get('AudioBytes') == audio_path.stat().st_size
                and take['CaptureDetails']['FilePath'] == str(audio_path)
                and take['Capture']['CapturedDurationMs'] == 1000, 'Audio state or immutable binding changed')
        if item['state'] == 'completed':
            heard = file_under(directory, 'heard.mid')
            require(str(heard) in covered and heard.read_bytes().startswith(b'MThd')
                    and take['Playback']['AudioEvidence']['Status'] == 'unavailable', 'Completed analysis was lost')
        else:
            require(take.get('Error') == 'Owned synthetic interruption'
                    and take['Playback'].get('AudioEvidence') is None
                    and not (directory / 'heard.mid').exists(), 'Interrupted analysis state was lost or restarted')
        require(report.get(item['state'] + '_audio_analysis_preserved') is True, 'Audio preservation observation missing')
    require(file_under(app, 'portable.mode').read_bytes() == b'', 'Shipped Full portable marker changed')
    journal = read(file_under(settings, 'storage-migration3174.json'), 1048576)
    require(journal.get('SchemaVersion') == 1 and journal.get('Completed') is True
            and journal.get('ApplicationDirectory') == str(app)
            and journal.get('RecognitionSourceReferencesVersion') == 1, 'Local metadata revision is incomplete')
    require(report.get('external_known_folder_snapshot') == {}
            and not external_settings.exists() and not external_settings.is_symlink()
            and not external_studio.exists() and not external_studio.is_symlink(), 'Unexpected external Piano data was created')
    local_state = settings / 'updates/rollback'
    require(not (owned / '.pianino-updates/App').exists(), 'Unexpected legacy rollback storage was created')
    pointer_before = read(file_under(owned, 'original-pointer-before-rollback.json'), 65536)
    require(type(pointer_before) is dict and set(pointer_before) == {'JournalPath'}, 'Original pointer differs')
    local_journal = regular(pointer_before['JournalPath'])
    require(local_journal.resolve().is_relative_to(local_state) and local_journal.name == 'journal.json'
            and str(local_journal) == report.get('local_rollback_journal'), 'Original local pointer was redirected')
    before = file_under(owned, 'local-journal-before-rollback.json')
    expected_journal = read(before)
    require(expected_journal.get('State') == 'complete' and expected_journal.get('Version') == VERSION
            and expected_journal.get('TargetDirectory') == str(app), 'Pre-rollback journal identity differs')
    previous_rollback = report.get('local_rollback_files_before')
    actual_rollback = {str(local_state / name): value for name, value in inventory(local_state).items()}
    require(type(previous_rollback) is dict and len(previous_rollback) >= 2
            and set(previous_rollback) == set(actual_rollback)
            and previous_rollback.get(str(local_journal)) == sha(before), 'Local backup file closure differs')
    for path, expected_hash in previous_rollback.items():
        require(Path(path).resolve().is_relative_to(local_state), 'Rollback snapshot escaped local storage')
        if path != str(local_journal) and Path(path).name != 'update.lock':
            require(actual_rollback[path] == expected_hash, 'Local rollback backup bytes changed')
    expected_journal['State'] = 'rolled-back'
    require(read(local_journal) == expected_journal, 'Rollback did not finalize its local journal')
    current_pointer = read(file_under(app, '.pianino-last-update.json'), 65536)
    require(current_pointer == pointer_before, 'Local rollback pointer changed identity')


def verify_hotkey_hud_preservation(native_root, report, scenario):
    """Independently read before/after profile bytes from both real app launches."""
    owned = Path(native_root) / 'private-owned'
    settings_root = owned / 'App/UserData'
    rows = report['migration_fixture']['files']
    original_rows = [row for row in rows if row['kind'] == 'settings']
    require(len(original_rows) == 1, 'Expected exactly one original settings snapshot')

    def snapshot(path, version):
        value = read(path, 1048576)
        require(type(value) is dict and value.get('Format') == 1 and value.get('Release') == version
                and value.get('Application') == 'Tower_Unite_Instrument_Autoplayer.Properties.Settings'
                and type(value.get('Values')) is dict
                and all(type(k) is str and type(v) is str for k, v in value['Values'].items()),
                'Hotkey settings snapshot identity differs')
        return value['Values']

    def hotkeys(values, start, pause, stop):
        require(values.get('StartHotkey') == start and values.get('PauseHotkey') == pause
                and values.get('StopHotkey') == stop and values.get('PauseHotkeyMigrationVersion31710') == '1'
                and len({start, pause, stop}) == 3, 'Hotkey migration or custom bindings differ')

    original = snapshot(regular(original_rows[0]['original_copy']), BASELINE_VERSION)
    expected_hotkeys = HOTKEY_SCENARIOS[scenario]
    hotkeys(original, *expected_hotkeys)
    upgraded_path = file_under(owned, 'existing-hotkeys-after-upgrade.json')
    default = snapshot(upgraded_path, VERSION)
    hotkeys(default, *expected_hotkeys)
    relaunch_before_path = file_under(owned, 'existing-hotkeys-before-relaunch.json')
    custom_before = snapshot(relaunch_before_path, VERSION)
    hotkeys(custom_before, *expected_hotkeys)
    require(relaunch_before_path.read_bytes() == upgraded_path.read_bytes(), 'Relaunch must not reseed the upgraded profile')
    custom_after_path = file_under(owned, 'existing-hotkeys-after-relaunch.json')
    custom_after = snapshot(custom_after_path, VERSION)
    hotkeys(custom_after, *expected_hotkeys)
    current_path = file_under(settings_root, 'settings.json')
    current = snapshot(current_path, VERSION)
    hotkeys(current, *expected_hotkeys)
    require(current_path.read_bytes() == custom_after_path.read_bytes()
            == file_under(owned, 'newer-settings-before-rollback.json').read_bytes(),
            'Rollback did not preserve the exact custom hotkeys snapshot')
    require(all(key in original and all(values.get(key) == original[key]
                for values in (default, custom_before, custom_after, current)) for key in SELECTED_SETTINGS),
            'Hotkey scenarios changed unrelated selected preferences')
    hud_path = file_under(settings_root, 'manual-overlay31710.json')
    hud_rows = [row for row in rows if row['source'] == str(hud_path)]
    require(len(hud_rows) == 1 and hud_rows[0]['kind'] == 'json', 'Original HUD settings snapshot missing')
    before_hud = regular(hud_rows[0]['original_copy'])
    require(read(before_hud, 16384) == HUD_SETTINGS and read(hud_path, 16384) == HUD_SETTINGS
            and hud_path.read_bytes() == before_hud.read_bytes()
            == file_under(owned, 'manual-hud-after-upgrade.json').read_bytes()
            == file_under(owned, 'manual-hud-after-relaunch.json').read_bytes(),
            'HUD preferences were rewritten during upgrade, relaunch or rollback')
    require(all(report.get(name) is True for name in ('existing_hotkeys_preserved_after_update',
            'existing_hotkeys_preserved_after_relaunch', 'manual_hud_settings_preserved', 'rollback_hotkeys_and_manual_hud_preserved')),
            'Native hotkey/HUD observations incomplete')
    neon_path = file_under(settings_root, 'workspace/neon-ui3180.json')
    neon_rows = [row for row in rows if row['source'] == str(neon_path)]
    require(len(neon_rows) == 1 and neon_rows[0]['kind'] == 'json', 'Original neon preference snapshot missing')
    before_neon = regular(neon_rows[0]['original_copy'])
    expected_neon_bytes = before_neon.read_bytes()
    require(read(before_neon, 16384) == NEON_SETTINGS and read(neon_path, 16384) == NEON_SETTINGS
            and neon_path.read_bytes() == expected_neon_bytes
            and all(file_under(owned, name).read_bytes() == expected_neon_bytes for name in (
                'neon-ui-after-upgrade.json', 'neon-ui-after-relaunch.json', 'neon-ui-after-rollback.json')),
            'Neon preferences were rewritten during update, relaunch or rollback')
    require(all(report.get(name) is True for name in ('neon_preferences_preserved_after_update',
            'neon_preferences_preserved_after_relaunch', 'neon_preferences_preserved_after_rollback')),
            'Native neon preference preservation observations incomplete')


def public_summary(pins, passed, stage, diagnostic=None):
    require(stage in STAGES, 'Unknown export stage')
    result = {'schema': 'pianino-private-upgrade-acceptance3180-v1', 'version': VERSION,
              'original_client_version': BASELINE_VERSION, 'passed': bool(passed),
              'status': 'PASS_PRIVATE_NATIVE_UPGRADE_AND_ROLLBACK' if passed else 'FAIL_PRIVATE_VALIDATION',
              'failure_stage': 'NONE' if passed else stage, 'private_artifacts_exported': False,
              'private_key_exported': False, 'stable_feed_written': False, 'publication_ready': False,
              'baseline_full_sha256': BASELINE['sha256'], 'baseline_full_bytes': BASELINE['bytes'],
              'baseline_application_sha256': BASELINE_APP_SHA, 'baseline_updater_sha256': BASELINE_UPDATER_SHA}
    if pins is not None:
        # These fields come only from the reviewed strict public input schema.
        result.update({name: pins[name] for name in ('candidate_source_tree_sha256', 'candidate_native_report_sha256',
                                                     'candidate_build_identity_sha256', 'application_sha256')})
        result.update({'feed_sha256': pins['feed']['sha256'], 'feed_bytes': pins['feed']['bytes'],
                       'package_sha256': pins['package']['sha256'], 'package_bytes': pins['package']['bytes'],
                       'public_key_xml_sha256': KEY_SHA})
    if passed:
        result.update({'native_windows': True, 'native_checks': len(CHECKS) * len(HOTKEY_SCENARIOS),
                       'native_checks_per_scenario': {name: len(CHECKS) for name in HOTKEY_SCENARIOS},
                       'tested_baseline_hotkey_scenarios': list(HOTKEY_SCENARIOS),
                       'original_playlist_files_preserved': 128,
                       'original_transport_verified': True, 'anonymous_public_downloads_verified': True,
                       'genuine_new_main_window_health_verified': True, 'native_helper_rollback_verified': True,
                       'owned_processes_retired': True, 'full_private_contract_validated': True})
        result.update({name: True for name in PRESERVATION})
        result.update({name: True for name in NEW_APP_CLOSE_FIELDS})
        result.update({name: True for name in PROFILE_GUARD_FIELDS})
        result.update({name: True for name in ROLLBACK_IDENTITY_FIELDS})
        result.update({name: True for name in MIGRATION})
    else:
        result['failure_diagnostic'] = sanitize_diagnostic(diagnostic)
    return result


def verify_private(private_root, pins, input_path, stage):
    evidence = Path(private_root) / 'Acceptance'
    stage('PRIVATE_RUN')
    run = read(file_under(evidence, 'upgrade-run3180.json'))
    require(run.get('schema') == 'pianino-private-upgrade-run3180-v1' and run.get('passed') is True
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
            and environment.get('script_sha256') == pins['harness_files_sha256']['WindowsEnvironment3180.ps1']
            and all(sha(path) == value for path, value in environment['host_files'].items()), 'Host binding differs')
    stage('PUBLIC_BYTES')
    paths = {}
    for role, pin in {'baseline': BASELINE, 'feed': pins['feed'], 'package': pins['package']}.items():
        paths[role] = file_under(evidence, 'private-owned/' + role + ('.json' if role == 'feed' else '.zip'))
        receipt = read(file_under(evidence, 'Public/' + role + '.json'))
        require(sha(paths[role]) == pin['sha256'] and paths[role].stat().st_size == pin['bytes']
                and receipt.get('passed') is True and receipt.get('anonymous') is True
                and receipt.get('authorization_header') is False and receipt.get('url') == pin['url']
                and receipt.get('sha256') == pin['sha256'] and receipt.get('bytes') == pin['bytes'], 'Public bytes/transport differ')
    verify_feed_shape(paths['feed'], pins)
    require(inspect_update(paths['package'], VERSION, pins['application_sha256']) == run['candidate_runtime_files_sha256'], 'Package manifest differs')
    baseline = baseline_files(paths['baseline'])
    stage('PROBE_CLOSURE')
    runtime = evidence / 'private-owned/baseline-runtime'
    driver_sha = sha(file_under(runtime, RUNNER))
    expected = {name: digest(data) for name, data in baseline.items()}
    expected[RUNNER], expected[RUNNER + '.config'] = driver_sha, expected[APP + '.config']
    require(driver_sha == run['driver_sha256'] and sha(file_under(runtime, APP)) == BASELINE_APP_SHA
            and inventory(runtime) == run['probe_runtime_files_sha256'] == expected
            and run['driver_source_sha256'] == pins['harness_files_sha256']['VerifyNativeUpgrade3180.cs']
            and sha(run['compiler_path']) == run['compiler_sha256'], 'Probe executable/input closure differs')
    execution = run['compile']
    require(execution.get('exit_code') == 0 and execution.get('timed_out') is False
            and execution.get('timeout_seconds') == 60
            and execution.get('log_sha256') == sha(file_under(evidence, 'compile.log')), 'Native compile failed')
    scenarios = run.get('scenarios')
    require(type(scenarios) is list and len(scenarios) == len(HOTKEY_SCENARIOS)
            and [record.get('name') for record in scenarios] == list(HOTKEY_SCENARIOS), 'Both baseline scenarios are required')
    seen_health_tokens = set()
    for scenario_record in scenarios:
        scenario = scenario_record['name']
        native_root = evidence / 'NativeHandoff' / scenario
        execution = scenario_record['run']
        expected_command = [str(runtime / RUNNER), str(runtime), str(paths['feed']), str(paths['package']), str(native_root),
                            pins['application_sha256'], pins['feed']['url'], scenario]
        require(execution.get('exit_code') == 0 and execution.get('timed_out') is False
                and execution.get('timeout_seconds') == 720 and execution.get('command') == expected_command
                and execution.get('log_sha256') == sha(file_under(evidence, 'run-' + scenario + '.log')), 'Native scenario execution failed')
        stage('NATIVE_CHECKS')
        report_path = file_under(native_root, 'native-upgrade3180.json')
        report = read(report_path)
        require(sha(report_path) == scenario_record['native_report_sha256'], 'Native report changed')
        validate_native(report, pins, driver_sha, scenario)
        stage('HEALTH')
        health = read(file_under(native_root, 'health-confirmation.json'))
        require(health.get('Version') == VERSION and re.fullmatch('[0-9a-f]{32}', health.get('Token', '')) is not None,
                'Real health confirmation missing')
        require(health['Token'] not in seen_health_tokens, 'Scenarios must have distinct actual update handoffs')
        seen_health_tokens.add(health['Token'])
        state = read(file_under(native_root, 'health-state.json'))
        require(state.get('HealthVersion') == VERSION and state.get('HealthConfirmed') is True
                and state.get('HealthToken') == health['Token'], 'Health attempt differs')
        local_health = read(file_under(native_root, 'local-health-confirmation.json'))
        local_state = read(file_under(native_root, 'local-health-state.json'))
        require(local_health.get('Token') == health['Token'] and local_health.get('Version') == VERSION
                and local_state.get('HealthToken') == health['Token'] and local_state.get('HealthVersion') == VERSION
                and local_state.get('HealthConfirmed') is True, 'Original signed local handoff health differs')
        require('Main window and profile confirmed healthy.' in file_under(native_root, 'native-update-result.log').read_text(encoding='utf-8-sig'),
                'Real updater acknowledgment missing')
        require(file_under(native_root, 'updated-3180-main-window.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'), 'Main-window capture missing')
        stage('PRESERVATION')
        verify_newer_profile_preservation(native_root, report)
        verify_default_migration(native_root, report)
        verify_hotkey_hud_preservation(native_root, report, scenario)
        fixture = report['recognition_fixture']
        owned = (native_root / 'private-owned').resolve()
        for key, before, after in (('queue_file', 'queue_sha256_before', 'queue_sha256_after'),
                                   ('midi_file', 'midi_sha256_before', 'midi_sha256_after'),
                                   ('metadata_file', 'metadata_sha256_before', 'metadata_sha256_after')):
            path = regular(fixture[key])
            require(path.resolve().is_relative_to(owned) and sha(path) == fixture[before] == fixture[after], 'Recognition data changed')
        require(fixture.get('scope') == 'OWNED_SYNTHETIC_3180_QUEUE_PRESERVATION' and fixture.get('created_by_version') == BASELINE_VERSION
                and fixture.get('real_model_inference') is False and fixture.get('source_files_preserved') is True
                and fixture.get('local_baseline_verified') is True
                and fixture.get('interrupted_job_sha256_before') == fixture.get('interrupted_job_sha256_after'), 'Recognition fixture differs')
        for path, expected_hash in fixture['source_files_sha256'].items():
            require(regular(path).resolve().is_relative_to(owned) and sha(path) == expected_hash, 'Owned source changed')
        require(sha(file_under(native_root, 'private-owned/App/' + APP)) == BASELINE_APP_SHA, 'Rollback did not restore original bytes')
        stage('FINAL_CLOSURE')
        require(sha(report_path) == scenario_record['native_report_sha256'] and sha(input_path) == run['inputs_sha256'], 'Final input closure changed')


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


