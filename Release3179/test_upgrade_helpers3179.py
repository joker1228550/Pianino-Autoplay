#!/usr/bin/env python3
"""Local contract/privacy tests only. Does not execute Windows, sign, or publish."""
import ast
import base64
import copy
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

import export_upgrade3179 as exporter
import run_upgrade3179 as runner
import upgrade_contract3179 as contract
import readback_contract3179 as readback_contract

HERE = Path(__file__).resolve().parent
PRIVATE_MARKER = 'PRIVATE_NONCE_AND_PROFILE_PATH_MUST_NOT_LEAVE_FIXTURE'


def fixture_inputs():
    return {'schema': 'pianino-upgrade-inputs3179-v1', 'version': contract.VERSION,
            'baseline_version': contract.BASELINE_VERSION,
            'candidate_source_tree_sha256': '1' * 64, 'candidate_native_report_sha256': '2' * 64,
            'candidate_build_identity_sha256': '3' * 64, 'application_sha256': '4' * 64,
            'feed': {'url': 'https://drive.google.com/uc?export=download&id=owned_fixture_feed3179', 'sha256': '5' * 64, 'bytes': 2500},
            'package': {'url': 'https://drive.google.com/uc?export=download&id=owned_fixture_package3179', 'sha256': '6' * 64, 'bytes': 12345},
            'harness_files_sha256': {name: contract.sha(HERE / name) for name in contract.HARNESS_FILES},
            'private_key_included': False, 'publication_performed': False}


def fixture_native(pins):
    report = {'schema': 'pianino-native-update-handoff3179-v1', 'passed': True,
              'status': 'PASS_NATIVE_HANDOFF_AND_ROLLBACK', 'target_version': contract.VERSION,
              'baseline_version': contract.BASELINE_VERSION, 'native_windows': True,
              'driver_sha256': '7' * 64, 'checks_count': len(contract.CHECKS),
              'checks': [{'name': name, 'passed': True} for name in contract.CHECKS],
              'signed_feed_sha256': pins['feed']['sha256'], 'package_sha256': pins['package']['sha256'],
              'application_sha256': pins['application_sha256'], 'staged_feed_url': pins['feed']['url'],
              'signed_package_url': pins['package']['url'],
              'native_rollback_process': 'PASS_ACTUAL_HELPER_AND_RESTORED_MAIN_WINDOW',
              'real_user_installation_modified': False, 'cleanup_errors': [],
              'original_playlist_files_preserved': 128, 'usage_notice_dismissed': 1,
              'private_profile': PRIVATE_MARKER}
    for name in ('original_app_entrypoint_launched', 'original_updater_helper_launched', 'new_app_health_acknowledged',
                 'original_feed_transport_executed', 'original_package_transport_executed', 'owned_processes_retired',
                 *exporter.NEW_APP_CLOSE_FIELDS, *exporter.PROFILE_GUARD_FIELDS, *exporter.ROLLBACK_IDENTITY_FIELDS, *contract.PRESERVATION, *contract.MIGRATION):
        report[name] = True
    return report


def fixture_default_migration(root):
    """Owned app-local filesystem for the independent exporter; never real AppData."""
    owned = root / 'private-owned'
    app, local = owned / 'App', root / 'OwnedLocalAppData'
    settings = app / 'UserData'
    external_settings, external_studio = local / 'PianinoAutoplay', local / 'PianinoStudio'
    cache = app / 'Cache/profiles' / exporter.windows_profile_scope(app, settings, settings / 'playlist')
    for folder in (settings, cache, owned / 'migration-before'):
        folder.mkdir(parents=True, exist_ok=True)
    rows = []
    def seed(target, data, kind):
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        before = owned / 'migration-before' / (str(len(rows)) + '.before')
        before.write_bytes(data)
        rows.append({'source': str(target), 'destination': str(target), 'original_copy': str(before),
                     'sha256': contract.digest(data), 'kind': kind})
        return target
    for index in range(10):
        seed(settings / 'workspace/data' / (str(index) + '.bin'), b'owned synthetic bytes ' + bytes([index]), 'bytes')
    keys = ('HasRunBefore', 'KeyboardMode', 'TempoChangesExplicitlyAllowed', 'AutoTuneKeyboard',
            'SpeedMultiplier', 'SingleKeyHoldMs', 'ChordInternalDelayMs', 'MaxNotesPerBurst', 'BurstGapMs',
            'GetSongBpmApiKey', 'OutputChoice')
    values = {key: PRIVATE_MARKER + ':' + key for key in keys}
    snapshot = {'Format': 1, 'Application': 'Tower_Unite_Instrument_Autoplayer.Properties.Settings',
                'Release': contract.BASELINE_VERSION, 'Values': values}
    target_settings = seed(settings / 'settings.json', json.dumps(snapshot).encode(), 'settings')
    snapshot['Release'] = contract.VERSION
    target_settings.write_text(json.dumps(snapshot))
    recordings = []
    for index, state in enumerate(('completed', 'interrupted')):
        record_id = ('a' if index == 0 else 'b') * 32
        directory = settings / 'diagnostics/game-audio' / record_id
        audio = seed(directory / 'capture.wav', b'RIFF' + bytes(40), 'bytes')
        take = {'Schema': 1, 'Id': record_id, 'State': state,
                'Error': '' if state == 'completed' else 'Owned synthetic interruption',
                'AudioSha256': contract.sha(audio), 'AudioBytes': audio.stat().st_size,
                'CaptureDetails': {'FilePath': str(audio)}, 'Capture': {'CapturedDurationMs': 1000},
                'Playback': {'AudioEvidence': {'Status': 'unavailable'} if state == 'completed' else None}}
        if state == 'completed':
            seed(directory / 'heard.mid', b'MThd' + bytes(12), 'bytes')
        seed(directory / 'take.json', json.dumps(take).encode(), 'json')
        recordings.append({'id': record_id, 'state': state, 'directory': str(directory)})
    for index in range(3):
        item = {'FilePath': str(settings / 'workspace/data' / (str(index) + '.bin')), 'title': PRIVATE_MARKER}
        suffix = '.json.bak' if index == 2 else '.json'
        seed(settings / 'workspace/records' / (str(index) + suffix), json.dumps(item).encode(), 'json')
    (app / 'portable.mode').write_bytes(b'Pianino Studio local user data\n')
    contract.write_new(settings / 'storage-migration3174.json',
        {'SchemaVersion': 1, 'Completed': True, 'ApplicationDirectory': str(app), 'RecognitionSourceReferencesVersion': 1})
    local_state = settings / 'updates/rollback'
    backup = 'backup-20261130T120000000-' + 'a' * 32
    journal_path = local_state / backup / 'journal.json'
    journal = {'State': 'complete', 'Version': contract.VERSION, 'TargetDirectory': str(app), 'Files': []}
    contract.write_new(journal_path, journal)
    (journal_path.parent / 'app-before.bin').write_bytes(b'owned original runtime bytes')
    (local_state / 'update.lock').write_bytes(b'')
    before_hashes = {str(local_state / name): sha for name, sha in contract.inventory(local_state).items()}
    (owned / 'local-journal-before-rollback.json').write_bytes(journal_path.read_bytes())
    journal['State'] = 'rolled-back'
    journal_path.write_text(json.dumps(journal))
    contract.write_new(owned / 'original-pointer-before-rollback.json', {'JournalPath': str(journal_path)})
    contract.write_new(app / '.pianino-last-update.json', {'JournalPath': str(journal_path)})
    report = {'migration_fixture': {'scope': 'OWNED_DEFAULT_LOCAL_PROFILE', 'synthetic_audio_only': True,
                'profile_overrides_absent': True, 'legacy_settings': str(external_settings), 'legacy_studio': str(external_studio),
                'local_settings': str(settings), 'cache_profile': str(cache), 'files': rows, 'recordings': recordings,
                'byte_identical_files': sum(row['kind'] == 'bytes' for row in rows),
                'unchanged_json_files': sum(row['kind'] == 'json' for row in rows)},
              'external_known_folder_snapshot': {},
              'completed_audio_analysis_preserved': True, 'interrupted_audio_analysis_preserved': True,
              'local_rollback_files_before': before_hashes, 'local_rollback_journal': str(journal_path)}
    return local, report


class UpgradeHelpers3179Tests(unittest.TestCase):
    def test_native_probe_baseline_pins_match_verified_download_contract(self):
        expected = {
            'VerifyNativeUpgrade3179.cs': {'OriginalAppSha': contract.BASELINE_APP_SHA,
                'OriginalUpdaterSha': contract.BASELINE_UPDATER_SHA, 'ChannelSha': contract.CHANNEL_SHA,
                'Version': contract.VERSION},
            'VerifyPermanentReadback3179.cs': {'OriginalAppSha': readback_contract.BASELINE_APP_SHA,
                'ChannelSha': contract.CHANNEL_SHA, 'Fingerprint': contract.KEY_SHA},
        }
        for filename, pins in expected.items():
            source = (HERE / filename).read_text()
            for name, value in pins.items():
                with self.subTest(file=filename, constant=name):
                    match = re.search(r'private const string ' + re.escape(name) + r' = "([^"]+)";', source)
                    self.assertIsNotNone(match)
                    self.assertEqual(value, match.group(1))

    def test_current_local_verifier_requires_byte_identity_and_local_rollback(self):
        with tempfile.TemporaryDirectory(prefix='piano-local-upgrade-') as temp:
            root = Path(temp)
            local, report = fixture_default_migration(root)
            self.assertTrue(report['migration_fixture']['files'][-1]['destination'].endswith('.json.bak'))
            with mock.patch.dict('os.environ', {'LOCALAPPDATA': str(local)}):
                exporter.verify_default_migration(root, report)

    def test_local_verifier_rejects_data_loss_redirects_external_writes_and_stale_backup(self):
        for mutation in ('source', 'destination', 'non_path_json', 'original_missing', 'later_external_write',
                         'empty_external_root', 'wrong_local_journal', 'foreign_pointer', 'missing_marker',
                         'foreign_cache', 'backup_changed', 'backup_added', 'metadata_revision', 'redirect_source'):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory(prefix='piano-local-upgrade-') as temp:
                root = Path(temp)
                local, report = fixture_default_migration(root)
                fixture = report['migration_fixture']
                row = fixture['files'][0]
                if mutation in ('source', 'destination'):
                    Path(row[mutation]).write_bytes(b'corrupted or lost bytes')
                elif mutation == 'non_path_json':
                    row = fixture['files'][-1]
                    path = Path(row['destination']); changed = contract.read(path)
                    changed['title'] = 'changed non-path content'; path.write_text(json.dumps(changed))
                elif mutation == 'original_missing':
                    Path(fixture['files'][-1]['original_copy']).unlink()
                elif mutation in ('later_external_write', 'empty_external_root'):
                    folder = Path(fixture['legacy_settings']); folder.mkdir(parents=True)
                    if mutation == 'later_external_write':
                        (folder / 'unexpected-new-file.json').write_text('{}')
                elif mutation == 'wrong_local_journal':
                    path = Path(report['local_rollback_journal']); changed = contract.read(path)
                    changed['State'] = 'complete'; path.write_text(json.dumps(changed))
                elif mutation == 'foreign_pointer':
                    (root / 'private-owned/App/.pianino-last-update.json').write_text(json.dumps({'JournalPath': str(root / 'foreign/journal.json')}))
                elif mutation == 'missing_marker':
                    (root / 'private-owned/App/portable.mode').unlink()
                elif mutation == 'metadata_revision':
                    path = root / 'private-owned/App/UserData/storage-migration3174.json'
                    changed = contract.read(path); changed['RecognitionSourceReferencesVersion'] = 0
                    path.write_text(json.dumps(changed))
                elif mutation in ('backup_changed', 'backup_added'):
                    path = Path(report['local_rollback_journal']).parent / ('app-before.bin' if mutation == 'backup_changed' else 'unobserved.bin')
                    path.write_bytes(b'unverified backup mutation')
                elif mutation == 'redirect_source':
                    row['source'] = fixture['files'][1]['source']
                else:
                    fixture['cache_profile'] = str(root / 'foreign')
                with mock.patch.dict('os.environ', {'LOCALAPPDATA': str(local)}), self.assertRaises((ValueError, FileNotFoundError)):
                    exporter.verify_default_migration(root, report)

    def test_completed_and_interrupted_analysis_semantics_are_independent_of_snapshot_hash(self):
        for state in ('completed', 'interrupted'):
            for mutation in ('state', 'audio_binding', 'evidence', 'missing_observation'):
                with self.subTest(state=state, mutation=mutation), tempfile.TemporaryDirectory(prefix='piano-local-audio-') as temp:
                    root = Path(temp); local, report = fixture_default_migration(root)
                    item = next(value for value in report['migration_fixture']['recordings'] if value['state'] == state)
                    path = Path(item['directory']) / 'take.json'
                    take = contract.read(path)
                    if mutation == 'state': take['State'] = 'analyzing'
                    elif mutation == 'audio_binding': take['AudioSha256'] = '0' * 64
                    elif mutation == 'evidence': take['Playback']['AudioEvidence'] = None if state == 'completed' else {'Status': 'unavailable'}
                    else: report[state + '_audio_analysis_preserved'] = False
                    path.write_text(json.dumps(take))
                    row = next(value for value in report['migration_fixture']['files'] if value['source'] == str(path))
                    Path(row['original_copy']).write_bytes(path.read_bytes()); row['sha256'] = contract.sha(path)
                    with mock.patch.dict('os.environ', {'LOCALAPPDATA': str(local)}), self.assertRaises((ValueError, TypeError)):
                        exporter.verify_default_migration(root, report)

    def test_all_new_migration_observations_are_required_and_exported_as_booleans(self):
        pins = fixture_inputs()
        for flag in contract.MIGRATION:
            value = fixture_native(pins); value[flag] = False
            with self.subTest(flag=flag), self.assertRaises(ValueError):
                exporter.validate_native(value, pins, '7' * 64)
        public = exporter.public_summary(pins, True, 'NONE')
        self.assertEqual(47, public['native_checks'])
        self.assertTrue(all(public[flag] is True for flag in contract.MIGRATION))
        self.assertNotIn(PRIVATE_MARKER, json.dumps(public))

    def test_new_application_close_components_are_mandatory_and_strict_booleans(self):
        pins = fixture_inputs()
        for name in exporter.NEW_APP_CLOSE_FIELDS:
            for state in (False, None, 1, PRIVATE_MARKER):
                report = fixture_native(pins); report[name] = state
                with self.subTest(name=name, state=state), self.assertRaises(ValueError):
                    exporter.validate_native(report, pins, '7' * 64)
        public = exporter.public_summary(pins, True, 'NONE')
        self.assertTrue(all(public[name] is True for name in exporter.NEW_APP_CLOSE_FIELDS))
        values = dict(zip(exporter.NEW_APP_CLOSE_FIELDS, (True, False, None, PRIVATE_MARKER)))
        diagnostic = exporter.sanitize_diagnostic(values)
        self.assertEqual([True, False, None, None], [diagnostic[name] for name in exporter.NEW_APP_CLOSE_FIELDS])
        self.assertNotIn(PRIVATE_MARKER, json.dumps(diagnostic))

    def test_rollback_identity_conjuncts_are_required_independently(self):
        pins = fixture_inputs()
        for flag in exporter.ROLLBACK_IDENTITY_FIELDS:
            for state in (False, None, 1):
                value = fixture_native(pins); value[flag] = state
                with self.subTest(flag=flag, state=state), self.assertRaises(ValueError):
                    exporter.validate_native(value, pins, '7' * 64)
        public = exporter.public_summary(pins, True, 'NONE')
        self.assertTrue(all(public[flag] is True for flag in exporter.ROLLBACK_IDENTITY_FIELDS))

    def test_rollback_identity_projection_has_only_fixed_boolean_or_unknown_results(self):
        fields = exporter.ROLLBACK_IDENTITY_FIELDS
        values = dict(zip(fields, (True, False, None, 1, PRIVATE_MARKER)))
        values[fields[2] + '_private_error_type'] = PRIVATE_MARKER
        values['observed_app_sha256'] = PRIVATE_MARKER
        diagnostic = exporter.sanitize_diagnostic(values)
        self.assertEqual([True, False, None, None, None], [diagnostic[key] for key in fields])
        self.assertNotIn(PRIVATE_MARKER, json.dumps(diagnostic))

    def test_exact_native_contract_order(self):
        code = (HERE / 'VerifyNativeUpgrade3179.cs').read_text()
        self.assertEqual(contract.CHECKS, re.findall(r'Check\("([a-z0-9_]+)"', code))
        self.assertEqual(47, len(set(contract.CHECKS)))

    def test_local_python_syntax_and_cli_entries(self):
        names = ['upgrade_contract3179.py', 'run_upgrade3179.py', 'export_upgrade3179.py',
                 'freeze_upgrade_inputs3179.py', 'release_package3179.py', 'sign_release3179.py']
        for name in names:
            ast.parse((HERE / name).read_text(), filename=name)
        for name in names[1:]:
            result = subprocess.run([sys.executable, str(HERE / name), '--help'], capture_output=True, timeout=10)
            self.assertEqual(0, result.returncode, name)

    def test_valid_synthetic_native_contract(self):
        pins = fixture_inputs()
        exporter.validate_native(fixture_native(pins), pins, '7' * 64)

    def test_incomplete_native_checks_rejected(self):
        pins = fixture_inputs()
        for change in ('missing', 'reordered', 'duplicate', 'failed'):
            report = fixture_native(pins)
            if change == 'missing':
                report['checks'].pop()
            elif change == 'reordered':
                report['checks'][0], report['checks'][1] = report['checks'][1], report['checks'][0]
            elif change == 'duplicate':
                report['checks'][1] = report['checks'][0]
            else:
                report['checks'][2]['passed'] = False
            with self.subTest(change=change), self.assertRaises(ValueError):
                exporter.validate_native(report, pins, '7' * 64)

    def test_warning_health_rollback_and_preservation_required(self):
        pins = fixture_inputs()
        for name in ('author_usage_warning_preserved', 'new_app_health_acknowledged', 'owned_processes_retired',
                     *exporter.PROFILE_GUARD_FIELDS, *contract.PRESERVATION, *contract.MIGRATION):
            report = fixture_native(pins)
            report[name] = False
            with self.subTest(name=name), self.assertRaises(ValueError):
                exporter.validate_native(report, pins, '7' * 64)
        report = fixture_native(pins)
        report['native_rollback_process'] = 'NOT_RUN'
        with self.assertRaises(ValueError):
            exporter.validate_native(report, pins, '7' * 64)

    def test_newer_profile_bytes_and_version_independently_verified(self):
        settings = {'Format': 1, 'Application': 'Tower_Unite_Instrument_Autoplayer.Properties.Settings',
                    'Release': contract.VERSION, 'Values': {'owned_synthetic_key': PRIVATE_MARKER}}
        with tempfile.TemporaryDirectory(prefix='piano-downgrade-protection-') as temp:
            root = Path(temp)
            before = root / 'private-owned/newer-settings-before-rollback.json'
            after = root / 'private-owned/App/UserData/settings.json'
            before.parent.mkdir(parents=True)
            after.parent.mkdir(parents=True)
            original = json.dumps(settings).encode()
            before.write_bytes(original)
            after.write_bytes(original)
            report = {'rollback_newer_settings_sha256_before': contract.sha(before),
                      'rollback_newer_settings_sha256_after': contract.sha(after)}
            exporter.verify_newer_profile_preservation(root, report)
            after.write_bytes(original.replace(PRIVATE_MARKER.encode(), b'changed'))
            with self.assertRaises(ValueError):
                exporter.verify_newer_profile_preservation(root, report)
            # Even self-consistent bytes and hashes cannot substitute the old version.
            settings['Release'] = contract.BASELINE_VERSION
            old = json.dumps(settings).encode()
            before.write_bytes(old)
            after.write_bytes(old)
            report = {'rollback_newer_settings_sha256_before': contract.sha(before),
                      'rollback_newer_settings_sha256_after': contract.sha(after)}
            with self.assertRaises(ValueError):
                exporter.verify_newer_profile_preservation(root, report)

    def test_profile_guard_projection_contains_booleans_only(self):
        diagnostic = {name: PRIVATE_MARKER for name in exporter.PROFILE_GUARD_FIELDS}
        diagnostic.update({'dialog_title': PRIVATE_MARKER, 'dialog_body': PRIVATE_MARKER,
                           'rollback_newer_settings_sha256_before': PRIVATE_MARKER})
        safe = exporter.public_summary(fixture_inputs(), False, 'PRIVATE_RUN', diagnostic)
        self.assertNotIn(PRIVATE_MARKER, json.dumps(safe))
        for name in exporter.PROFILE_GUARD_FIELDS:
            self.assertIsNone(safe['failure_diagnostic'][name])
        safe = exporter.public_summary(fixture_inputs(), True, 'NONE')
        for name in exporter.PROFILE_GUARD_FIELDS:
            self.assertIs(safe[name], True)
        self.assertNotIn('rollback_newer_settings_sha256_before', safe)

    def test_error_or_boolean_alias_cannot_pass(self):
        pins = fixture_inputs()
        for values in ({'error': PRIVATE_MARKER}, {'passed': 1}, {'native_windows': 1}, {'usage_notice_dismissed': 0}):
            report = fixture_native(pins)
            report.update(values)
            with self.assertRaises(ValueError):
                exporter.validate_native(report, pins, '7' * 64)

    def test_export_projection_contains_no_private_fields(self):
        pins = fixture_inputs()
        report = fixture_native(pins)
        exporter.validate_native(report, pins, '7' * 64)
        for passed in (False, True):
            summary = exporter.public_summary(pins, passed, 'NATIVE_CHECKS')
            text = json.dumps(summary)
            self.assertNotIn(PRIVATE_MARKER, text)
            self.assertNotIn('driver_sha256', summary)
            self.assertNotIn('error', summary)
            self.assertNotIn('profile', summary)
            self.assertNotIn('checks', summary)
            self.assertIs(False, summary['private_artifacts_exported'])
            self.assertIs(False, summary['publication_ready'])
            self.assertIs(False, summary['stable_feed_written'])

    def test_valid_inputs_close_over_exact_helper_bytes(self):
        pins = fixture_inputs()
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-contract-') as temp:
            path = Path(temp) / 'inputs.json'
            contract.write_new(path, pins)
            self.assertEqual(pins, contract.validate_inputs(path, HERE))
            pins['harness_files_sha256']['VerifyNativeUpgrade3179.cs'] = '0' * 64
            path.write_text(json.dumps(pins))
            with self.assertRaises(ValueError):
                contract.validate_inputs(path, HERE)

    def test_input_private_extras_and_stable_feed_rejected(self):
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-contract-') as temp:
            path = Path(temp) / 'inputs.json'
            for kind in ('extra', 'stable', 'credential_url'):
                pins = fixture_inputs()
                if kind == 'extra':
                    pins['private_profile'] = PRIVATE_MARKER
                elif kind == 'stable':
                    pins['feed']['url'] = 'https://drive.google.com/uc?export=download&id=10koSxg68qmzfcyArJFM3Q4iw6K9b8unb'
                else:
                    pins['feed']['url'] = 'https://user:secret@drive.google.com/uc?export=download&id=owned_fixture'
                path.write_text(json.dumps(pins))
                with self.subTest(kind=kind), self.assertRaises(ValueError):
                    contract.validate_inputs(path, HERE)

    def test_anonymous_uc_feed_rejects_drive_api_selector_fields(self):
        pins = fixture_inputs()
        original = {'SchemaVersion': 1, 'Product': 'PianinoStudio', 'Version': contract.VERSION,
                    'PackageUrl': pins['package']['url'], 'Sha256': pins['package']['sha256'], 'Length': pins['package']['bytes']}
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-transport-') as temp:
            path = Path(temp) / 'feed.json'
            cases = [(None, None, True), ('GoogleDriveFileId', '', True), ('GoogleDriveResourceKey', None, True),
                     ('GoogleDriveFileId', 'owned_fixture_package3179', False), ('GoogleDriveResourceKey', 'owned_resource', False),
                     ('GoogleDriveFileId', False, False), ('GoogleDriveResourceKey', {}, False)]
            for field, value, accepted in cases:
                payload = dict(original)
                if field is not None:
                    payload[field] = value
                envelope = {'SchemaVersion': 1, 'Algorithm': 'RSA-SHA256',
                            'Payload': base64.b64encode(json.dumps(payload).encode()).decode(),
                            'Signature': base64.b64encode(bytes(384)).decode()}
                path.write_text(json.dumps(envelope))
                if accepted:
                    self.assertEqual(payload, contract.verify_feed_shape(path, pins))
                else:
                    with self.subTest(field=field, value=value), self.assertRaisesRegex(ValueError, 'must not select Drive API'):
                        contract.verify_feed_shape(path, pins)

    def test_duplicate_json_and_traversal_rejected(self):
        with self.assertRaises(ValueError):
            contract.decode_json(b'{"passed":false,"passed":true}')
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-contract-') as temp:
            with self.assertRaises(ValueError):
                contract.file_under(temp, '../private.txt')
            target = Path(temp) / 'original.txt'
            target.write_text('owned')
            link = Path(temp) / 'alias.txt'
            link.symlink_to(target)
            with self.assertRaises(ValueError):
                contract.regular(link)

    def test_exporter_missing_private_evidence_outputs_only_safe_failure(self):
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-contract-') as temp:
            root = Path(temp)
            inputs = root / 'inputs.json'
            contract.write_new(inputs, fixture_inputs())
            result = subprocess.run([sys.executable, str(HERE / 'export_upgrade3179.py'), '--inputs', str(inputs),
                '--private-root', str(root / PRIVATE_MARKER), '--output', str(root / 'SafeExport')], capture_output=True, text=True, timeout=10)
            self.assertEqual(1, result.returncode)
            summary = contract.read(root / 'SafeExport/acceptance.json')
            self.assertIs(False, summary['passed'])
            self.assertEqual('PRIVATE_RUN', summary['failure_stage'])
            self.assertEqual('MISSING', summary['failure_diagnostic']['run_record'])
            self.assertNotIn(PRIVATE_MARKER, json.dumps(summary) + result.stdout + result.stderr)
            self.assertEqual(['acceptance.json'], [p.name for p in (root / 'SafeExport').iterdir()])

    def test_failure_projection_rejects_private_strings_and_boolean_aliases(self):
        data = {name: PRIVATE_MARKER for name in exporter.sanitize_diagnostic(None)}
        data.update({'private_profile': PRIVATE_MARKER, 'compiler_error_codes': ['CS0012', PRIVATE_MARKER, ['CS0246']],
                     'native_checks_completed': True, 'download_http_status': True})
        summary = exporter.public_summary(fixture_inputs(), False, 'PRIVATE_RUN', data)
        self.assertNotIn(PRIVATE_MARKER, json.dumps(summary))
        diagnostic = summary['failure_diagnostic']
        self.assertEqual(['CS0012'], diagnostic['compiler_error_codes'])
        self.assertEqual(0, diagnostic['native_checks_completed'])
        self.assertEqual(0, diagnostic['download_http_status'])
        self.assertNotIn('failure_diagnostic', exporter.public_summary(fixture_inputs(), True, 'NONE', data))

    def test_rollback_failure_projects_close_components_without_private_dialog_titles(self):
        values = {'rollback_main_ready': True, 'rollback_close_request_accepted': True,
                  'rollback_close_exited': False, 'rollback_close_exit_code_zero': False,
                  'rollback_main_enabled': 1, 'rollback_main_input_idle': PRIVATE_MARKER,
                  'rollback_dialog_kinds': ['SAVE_SESSION_WARNING', PRIVATE_MARKER, {'title': PRIVATE_MARKER}]}
        result = exporter.sanitize_diagnostic(values)
        self.assertIs(True, result['rollback_main_ready'])
        self.assertIs(True, result['rollback_close_request_accepted'])
        self.assertIs(False, result['rollback_close_exited'])
        self.assertIs(False, result['rollback_close_exit_code_zero'])
        self.assertIsNone(result['rollback_main_enabled'])
        self.assertIsNone(result['rollback_main_input_idle'])
        self.assertEqual(['SAVE_SESSION_WARNING'], result['rollback_dialog_kinds'])
        self.assertNotIn(PRIVATE_MARKER, json.dumps(result))

    def test_download_failure_exports_only_pinned_role_and_fixed_category(self):
        pins = fixture_inputs()
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-diagnostic-') as temp:
            root = Path(temp); acceptance = root / 'Acceptance'
            run = {'schema': 'pianino-private-upgrade-run3179-v1', 'version': contract.VERSION,
                   'failure_stage': 'DOWNLOADS', 'failure_operation': 'DOWNLOAD_FEED',
                   'failure_reason_code': 'CONTRACT_REJECTED', 'error_type': 'ValueError',
                   'download_role': 'feed', 'error': PRIVATE_MARKER}
            contract.write_new(acceptance / 'upgrade-run3179.json', run)
            receipt = {'url': pins['feed']['url'], 'expected_sha256': pins['feed']['sha256'],
                       'responses': [{'classification': 'permission-denied', 'http_status': 403,
                                      'private_headers': PRIVATE_MARKER}], 'error': PRIVATE_MARKER}
            contract.write_new(acceptance / 'Public/feed.json', receipt)
            result = exporter.failure_diagnostic(root, pins)
            self.assertEqual(('PRESENT', 'DOWNLOADS', 'DOWNLOAD_FEED', 'CONTRACT_REJECTED', 'ValueError'),
                             tuple(result[x] for x in ['run_record', 'run_stage', 'run_operation', 'run_reason_code', 'run_error_kind']))
            self.assertEqual(('permission-denied', 403), (result['download_classification'], result['download_http_status']))
            self.assertNotIn(PRIVATE_MARKER, json.dumps(result))

    def test_compile_failure_exports_allowlisted_codes_without_log_lines(self):
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-diagnostic-') as temp:
            root = Path(temp); acceptance = root / 'Acceptance'
            contract.write_new(acceptance / 'upgrade-run3179.json',
                {'schema': 'pianino-private-upgrade-run3179-v1', 'version': contract.VERSION,
                 'failure_stage': 'COMPILE', 'failure_operation': 'COMPILE_PROBE',
                 'failure_reason_code': 'PROCESS_EXIT_NONZERO', 'error': PRIVATE_MARKER})
            (acceptance / 'compile.log').write_text('secret/' + PRIVATE_MARKER + ': error CS0012: ' + PRIVATE_MARKER
                                                  + '\nerror CS9999: ' + PRIVATE_MARKER)
            result = exporter.failure_diagnostic(root, fixture_inputs())
            self.assertEqual(['CS0012', 'CS_OTHER'], result['compiler_error_codes'])
            self.assertEqual('MISSING', result['native_record'])
            self.assertNotIn(PRIVATE_MARKER, json.dumps(result))

    def test_native_failure_reports_only_exact_approved_check_prefix(self):
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-diagnostic-') as temp:
            root = Path(temp); acceptance = root / 'Acceptance'; pins = fixture_inputs()
            contract.write_new(acceptance / 'upgrade-run3179.json',
                {'schema': 'pianino-private-upgrade-run3179-v1', 'version': contract.VERSION,
                 'failure_stage': 'NATIVE_RUN', 'failure_operation': 'EXECUTE_NATIVE'})
            native = fixture_native(pins)
            native.update({'passed': False, 'failure_stage': 'START_OLD_APPLICATION',
                           'failure_reason_code': 'CHECK_FAILED', 'error': PRIVATE_MARKER})
            native['checks'] = native['checks'][:8]; native['checks'][-1]['passed'] = False
            path = acceptance / 'NativeHandoff/native-upgrade3179.json'; contract.write_new(path, native)
            result = exporter.failure_diagnostic(root, pins)
            self.assertEqual((8, contract.CHECKS[6], contract.CHECKS[7]),
                             (result['native_checks_completed'], result['last_passed_native_check'], result['failed_native_check']))
            self.assertEqual(('START_OLD_APPLICATION', 'CHECK_FAILED'), (result['native_stage'], result['native_reason_code']))
            self.assertNotIn(PRIVATE_MARKER, json.dumps(result))
            native['checks'][0]['name'] = PRIVATE_MARKER; path.write_text(json.dumps(native))
            result = exporter.failure_diagnostic(root, pins)
            self.assertEqual((0, 'NONE', 'NONE'), (result['native_checks_completed'], result['last_passed_native_check'], result['failed_native_check']))
            self.assertNotIn(PRIVATE_MARKER, json.dumps(result))

    def test_pre_run_platform_failure_creates_private_record(self):
        if sys.platform == 'win32':
            self.skipTest('This test proves unsupported-platform preflight without starting Windows work')
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-diagnostic-') as temp:
            root = Path(temp); inputs = root / 'inputs.json'; output = root / 'Private/Acceptance'
            contract.write_new(inputs, fixture_inputs())
            result = subprocess.run([sys.executable, str(HERE / 'run_upgrade3179.py'), '--inputs', str(inputs),
                '--environment', str(root / PRIVATE_MARKER), '--output', str(output)], capture_output=True, text=True, timeout=10)
            self.assertEqual(1, result.returncode)
            record = contract.read(output / 'upgrade-run3179.json')
            self.assertEqual(('PRE_RUN', 'PLATFORM_RUNTIME', 'UNSUPPORTED_PLATFORM'),
                             (record['failure_stage'], record['failure_operation'], record['failure_reason_code']))
            self.assertNotIn(PRIVATE_MARKER, result.stdout + result.stderr)

    def test_fixed_exception_categories_and_native_stages(self):
        self.assertEqual('FILE_NOT_FOUND', runner.failure_reason(FileNotFoundError(PRIVATE_MARKER), {}))
        self.assertEqual('CONTRACT_REJECTED', runner.failure_reason(ValueError(PRIVATE_MARKER), {}))
        self.assertEqual('PROCESS_EXIT_NONZERO', runner.failure_reason(ValueError(PRIVATE_MARKER),
            {'failure_operation': 'EXECUTE_NATIVE', 'run': {'exit_code': 1, 'timed_out': False}}))
        code = (HERE / 'VerifyNativeUpgrade3179.cs').read_text()
        self.assertTrue(set(re.findall(r'DiagnosticStage\s*=\s*"([A-Z_]+)"', code)) <= exporter.NATIVE_STAGES)
        self.assertTrue(set(re.findall(r'return "([A-Z_]+)";', code)) <= exporter.REASONS)

    def test_exporter_does_not_overwrite_previous_output(self):
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-contract-') as temp:
            root = Path(temp)
            inputs, output = root / 'inputs.json', root / 'SafeExport'
            contract.write_new(inputs, fixture_inputs())
            output.mkdir()
            (output / 'acceptance.json').write_text('original evidence')
            result = subprocess.run([sys.executable, str(HERE / 'export_upgrade3179.py'), '--inputs', str(inputs),
                '--private-root', str(root / 'Private'), '--output', str(output)], capture_output=True, timeout=10)
            self.assertEqual(1, result.returncode)
            self.assertEqual('original evidence', (output / 'acceptance.json').read_text())

    def test_workflow_exports_one_fixed_file(self):
        import yaml
        workflow = yaml.load((HERE / 'pianino-private-upgrade3179.yml').read_text(), Loader=yaml.BaseLoader)
        self.assertEqual({'contents': 'read'}, workflow['permissions'])
        steps = workflow['jobs']['upgrade']['steps']
        exports = [step for step in steps if str(step.get('uses', '')).startswith('actions/upload-artifact@')]
        self.assertEqual(1, len(exports))
        self.assertEqual('${{ runner.temp }}/pianino3179-private-upgrade/SafeExport/acceptance.json', exports[0]['with']['path'])
        self.assertTrue(all('Private/' not in step['with']['path'] for step in exports))

    def test_update_manifest_excludes_private_and_extra_files(self):
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-contract-') as temp:
            root = Path(temp)
            payload = {name: ('synthetic package member: ' + name).encode() for name in contract.PRODUCTION_FILES}
            payload['update-channel.json'] = (HERE / 'update-channel.json').read_bytes()
            rows = [{'Path': n, 'Length': len(b), 'Sha256': contract.digest(b)} for n, b in sorted(payload.items())]
            manifest = {'SchemaVersion': 1, 'Product': 'PianinoStudio', 'Version': contract.VERSION, 'EntryPoint': contract.APP, 'Files': rows}
            for label in ('valid', 'extra', 'hash', 'duplicate'):
                changed = copy.deepcopy(manifest)
                if label == 'hash':
                    changed['Files'][0]['Sha256'] = '0' * 64
                elif label == 'duplicate':
                    changed['Files'].append(changed['Files'][0])
                path = root / (label + '.zip')
                with zipfile.ZipFile(path, 'x') as archive:
                    for name, data in payload.items():
                        archive.writestr('App/' + name, data)
                    archive.writestr('update-manifest.json', json.dumps(changed))
                    if label == 'extra':
                        archive.writestr('App/profiles/private.json', PRIVATE_MARKER)
                if label == 'valid':
                    result = contract.inspect_update(path, contract.VERSION, contract.digest(payload[contract.APP]))
                    self.assertEqual(contract.PRODUCTION_FILES, set(result))
                else:
                    with self.subTest(label=label), self.assertRaises(ValueError):
                        contract.inspect_update(path, contract.VERSION, contract.digest(payload[contract.APP]))

    def test_original_corpus_member_above_four_mib_and_exact_bound(self):
        with tempfile.TemporaryDirectory(prefix='piano-upgrade-corpus-') as temp:
            root = Path(temp)
            for size in (4326633, 4326634):
                path = root / (str(size) + '.zip')
                prefix = 'Pianino_Studio_3.16.3_Keyboard/App/playlist/'
                with zipfile.ZipFile(path, 'x', compression=zipfile.ZIP_DEFLATED) as archive:
                    archive.writestr(prefix + 'large-original-fixture.txt', b'x' * size)
                    for index in range(127):
                        archive.writestr(prefix + 'song-' + str(index) + '.txt', b'owned fixture')
                # Only this synthetic test input's outer identity is replaced;
                # all membership, CRC, path and decompressed-size checks execute.
                with mock.patch.dict(contract.PLAYLIST, {'sha256': contract.sha(path), 'bytes': path.stat().st_size}):
                    if size == 4326633:
                        files = contract.playlist_files(path)
                        self.assertEqual(128, len(files))
                        self.assertEqual(size, len(files['playlist/large-original-fixture.txt']))
                    else:
                        with self.assertRaisesRegex(ValueError, 'Invalid playlist member'):
                            contract.playlist_files(path)


if __name__ == '__main__':
    unittest.main(verbosity=2)

