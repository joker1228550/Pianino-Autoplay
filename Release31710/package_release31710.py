#!/usr/bin/env python3
"""Package the exact Windows-verified 3.17.10 runtime. No signing or upload."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import stat
import zipfile

VERSION = '3.17.10.0'
PREFIX = 'Pianino_Studio_3.17.10'
APP = 'Tower Unite Instrument Autoplayer.exe'
BASELINE_SHA = 'dceb65734a8d7f8a08b0187fb91c2752b5a00b9b6aef3b6bfebfdce4e353ed83'
CHANNEL_SHA = '0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9'
STAMP = (2026, 12, 7, 0, 0, 0)

# Reviewed contract from native_validation31710.py. Any gate-contract change must be reviewed here.
NATIVE_VALIDATION_SHA = 'ea971be73cdaf1907932922686e3e65516b03c18038bde0fd64f28b586ff2824'
FULL_GATES = {'core': ((), 2494, False, ()),
 'queue-maintenance3175': (('--queue-maintenance3175',), 48, False, ()),
 'runtime-size3175': (('--runtime-size3175',), 11, False, ()),
 'runtime-maintenance3176': (('--runtime-maintenance3176',), 39, False, ()),
 'queue-ui3175': (('--queue-ui3175',), 25, True, ()),
 'storage-core3174': (('--storage-core3174',), 42, False, ()),
 'playback-fixes3175': (('--playback-fixes3175',), 95, False, ()),
 'recognition-storage3175': (('--recognition-storage3175',), 31, False, ()),
 'playback-ui3175': (('--playback-ui3175',),
                     100,
                     True,
                     ('keyboard-arrangement3175-100-narrow.png',
                      'keyboard-arrangement3175-110-narrow.png',
                      'keyboard-arrangement3175-125-narrow.png',
                      'studio-prepare3175-100-narrow.png',
                      'studio-prepare3175-110-narrow.png',
                      'studio-prepare3175-125-narrow.png',
                      'keyboard-overload3179-100-narrow.png',
                      'keyboard-overload3179-125-narrow.png',
                      'keyboard-sustain3179-100-narrow.png',
                      'keyboard-sustain3179-125-narrow.png')),
 'audio-core3173': (('--audio-core3173',), 1, False, ()),
 'core3162': (('--core3162',), 1, False, ()),
 'core3161': (('--core3161',), 1, False, ()),
 'recognition': (('--recognition3170',), 188, False, ()),
 'audio-ui3173': (('--audio-ui3173',),
                  1,
                  True,
                  ('game-audio-options3173-100.png',
                   'game-audio-options3173-150.png',
                   'game-audio-report3173-100.png',
                   'game-audio-report3173-150.png')),
 'diagnostics-ui3174': (('--diagnostics-ui3174',),
                        20,
                        True,
                        ('diagnostics-hub3174-100-narrow.png',
                         'diagnostics-hub3174-100-expanded.png',
                         'cache3174-100-narrow.png',
                         'audio-options3174-100-narrow.png',
                         'audio-result3174-100-narrow.png',
                         'diagnostics-hub3174-125-narrow.png',
                         'diagnostics-hub3174-125-expanded.png',
                         'cache3174-125-narrow.png',
                         'audio-options3174-125-narrow.png',
                         'audio-result3174-125-narrow.png')),
 'song-ui': (('--song-ui3170',),
             106,
             True,
             ('song-recognition3172-analysis-studio-100.png',
              'song-recognition3172-analysis-result-125.png',
              'song-recognition3172-transport-pending-125.png',
              'song-recognition3172-after-stop-125.png')),
 'preview-concurrency-repeat3172': (('--song-ui3170',),
                                    106,
                                    True,
                                    ('song-recognition3172-analysis-studio-100.png',
                                     'song-recognition3172-analysis-result-125.png',
                                     'song-recognition3172-transport-pending-125.png',
                                     'song-recognition3172-after-stop-125.png')),
 'studio-layout-stability3124': (('--studio-playback-layout3124', '{output}'), 100, True, ()),
 'tempo-ui': (('--tempo-ui3162',), 45, True, ()),
 'game-ui': (('--game-ui3161',), 1, True, ()),
 'startup-ui': (('--ui-suite3163', 'GuiRegressionTests', '{output}'), 1, True, ()),
 'diagnostics-ui': (('--ui-suite3163', 'AudioDiagnostics39GuiRegressionTests', '{output}'), 1, True, ()),
 'button-text3151': (('--button-text3151', '{output}'), 1, True, ()),
 'visible-startup3150': (('--visual3150', '--output', '{output}'), 1, True, ()),
 'full-ui-OnlineCatalogGuiRegressionTests': (('--ui-suite3163',
                                              'OnlineCatalogGuiRegressionTests',
                                              '{output}'),
                                             1,
                                             True,
                                             ()),
 'full-ui-PlaybackUiRegressionTests': (('--ui-suite3163', 'PlaybackUiRegressionTests', '{output}'),
                                       1,
                                       True,
                                       ()),
 'full-ui-InterfaceAuditRegressionTests': (('--ui-suite3163', 'InterfaceAuditRegressionTests', '{output}'),
                                           1,
                                           True,
                                           ()),
 'full-ui-FullWorkflowRegressionTests': (('--ui-suite3163', 'FullWorkflowRegressionTests', '{output}'),
                                         1,
                                         True,
                                         ()),
 'full-ui-OnlineCatalogPreviewRegressionTests': (('--ui-suite3163',
                                                  'OnlineCatalogPreviewRegressionTests',
                                                  '{output}'),
                                                 1,
                                                 True,
                                                 ()),
 'full-ui-CatalogAutomationGuiRegressionTests': (('--ui-suite3163',
                                                  'CatalogAutomationGuiRegressionTests',
                                                  '{output}'),
                                                 1,
                                                 True,
                                                 ()),
 'full-ui-CatalogBrowsing310GuiRegressionTests': (('--ui-suite3163',
                                                   'CatalogBrowsing310GuiRegressionTests',
                                                   '{output}'),
                                                  1,
                                                  True,
                                                  ()),
 'full-ui-StudioHotkeyRegressionTests': (('--ui-suite3163', 'StudioHotkeyRegressionTests', '{output}'),
                                         1,
                                         True,
                                         ()),
 'full-ui-StudioBackgroundHotkeyRegressionTests': (('--ui-suite3163',
                                                    'StudioBackgroundHotkeyRegressionTests',
                                                    '{output}'),
                                                   1,
                                                   True,
                                                   ()),
 'full-ui-PlaylistGuiRegressionTests': (('--ui-suite3163', 'PlaylistGuiRegressionTests', '{output}'),
                                        1,
                                        True,
                                        ()),
 'full-ui-StudioResponsivenessGuiRegressionTests': (('--ui-suite3163',
                                                     'StudioResponsivenessGuiRegressionTests',
                                                     '{output}'),
                                                    1,
                                                    True,
                                                    ()),
 'full-ui-DraftHistoryGuiRegressionTests': (('--ui-suite3163', 'DraftHistoryGuiRegressionTests', '{output}'),
                                            1,
                                            True,
                                            ()),
 'full-ui-NotationEditorGuiRegressionTests': (('--ui-suite3163',
                                               'NotationEditorGuiRegressionTests',
                                               '{output}'),
                                              1,
                                              True,
                                              ()),
 'full-ui-StudioDocumentTransitionGuiRegressionTests': (('--ui-suite3163',
                                                         'StudioDocumentTransitionGuiRegressionTests',
                                                         '{output}'),
                                                        1,
                                                        True,
                                                        ()),
 'full-ui-MusicWorkspaceGuiRegressionTests': (('--ui-suite3163',
                                               'MusicWorkspaceGuiRegressionTests',
                                               '{output}'),
                                              1,
                                              True,
                                              ()),
 'full-ui-CollectionCatalog38GuiRegressionTests': (('--ui-suite3163',
                                                    'CollectionCatalog38GuiRegressionTests',
                                                    '{output}'),
                                                   1,
                                                   True,
                                                   ()),
 'full-ui-Workbench38GuiRegressionTests': (('--ui-suite3163', 'Workbench38GuiRegressionTests', '{output}'),
                                           1,
                                           True,
                                           ()),
 'full-ui-MetadataCollections39GuiRegressionTests': (('--ui-suite3163',
                                                      'MetadataCollections39GuiRegressionTests',
                                                      '{output}'),
                                                     1,
                                                     True,
                                                     ()),
 'full-ui-StudioGuide39GuiRegressionTests': (('--ui-suite3163',
                                              'StudioGuide39GuiRegressionTests',
                                              '{output}'),
                                             1,
                                             True,
                                             ()),
 'sources-ui': (('--sources-ui3170',), 1, True, ()),
 'sources-core': (('--sources3170',), 1, False, ()),
 'painting': (('--painting3163',), 1, True, ()),
 'settings-preview': (('--settings-preview311', '{output}'), 1, True, ()),
 'playlist-view': (('--playlist-view311', '{output}'), 1, True, ()),
 'usability': (('--usability3140', '{output}'), 1, True, ())}
FOCUSED_GATES = {'focused-pause31710': (('--pause31710',), 1, False, ()),
 'focused-pause-ui31710': (('--pause-ui31710',), 1, True, ('main-pause31710.png',)),
 'focused-manual31710': (('--manual31710',), 1, False, ()),
 'focused-overlay31710': (('--overlay31710',), 1, False, ()),
 'focused-manual-ui31710': (('--manual-ui31710',), 1, True, ()),
 'focused-overlay-ui31710': (('--overlay-ui31710',), 1, True, ()),
 'focused-playback': (('--playback-fixes3175',), 95, False, ()),
 'focused-tempo-consent': (('--tempo-ui3162',), 51, True, ()),
 'focused-preparation-ui': (('--playback-ui3175',),
                            100,
                            True,
                            ('keyboard-overload3179-100-narrow.png',
                             'keyboard-overload3179-125-narrow.png',
                             'keyboard-sustain3179-100-narrow.png',
                             'keyboard-sustain3179-125-narrow.png')),
 'focused-compact-startup': (('--visual3150', '--output', '{output}'), 34, True, ()),
 'focused-usability': (('--usability3140', '{output}'), 7923, True, ()),
 'focused-preview-volume': (('--studio-convenience3130', '{output}'), 100, True, ())}

# Fixed public acceptance schema exported by export_upgrade31710.public_summary.
UPGRADE_TRUE_FIELDS = ('native_windows',
 'original_transport_verified',
 'anonymous_public_downloads_verified',
 'genuine_new_main_window_health_verified',
 'native_helper_rollback_verified',
 'owned_processes_retired',
 'full_private_contract_validated',
 'user_data_preserved',
 'recognition_queue_preserved',
 'ready_midi_preserved',
 'ready_metadata_preserved',
 'interrupted_job_preserved',
 'selected_tempo_settings_preserved',
 'execution_profile_preserved',
 'synthetic_key_preserved',
 'model_workspace_files_preserved',
 'author_usage_warning_preserved',
 'rollback_user_data_preserved',
 'completed_audio_analysis_preserved',
 'interrupted_audio_analysis_preserved',
 'legacy_default_hotkeys_migrated',
 'custom_hotkeys_preserved',
 'manual_hud_settings_preserved',
 'rollback_hotkeys_and_manual_hud_preserved',
 'new_app_process_handle_retained',
 'new_app_close_request_accepted',
 'new_app_close_exited',
 'new_app_close_exit_code_zero',
 'rollback_newer_profile_guard_observed',
 'rollback_newer_profile_guard_acknowledged',
 'rollback_newer_profile_protected',
 'rollback_restored_application_bytes_exact',
 'rollback_restored_updater_bytes_exact',
 'rollback_restored_application_version_exact',
 'rollback_restored_channel_bytes_exact',
 'rollback_original_client_has_no_rollback_offer',
 'default_known_folders_initially_absent',
 'default_profile_without_overrides',
 'local_health_acknowledgement_matches_original_handoff',
 'local_user_data_retained_with_byte_identity',
 'local_json_results_unchanged',
 'owned_original_snapshots_preserved',
 'local_data_marker_and_migration_completed',
 'new_settings_written_to_local_profile',
 'external_known_folders_remain_absent',
 'original_rollback_pointer_uses_local_backup',
 'native_rollback_finalizes_local_state_only',
 'native_rollback_default_local_relaunch_without_overrides',
 'rollback_local_marker_and_external_roots_preserved')
BASELINE_BYTES = 27584373
BASELINE_APP_SHA = 'e9a3b7295301e9585d70a5dbd2f9fbd4012f570624e78c23b938261777ad4d64'
BASELINE_UPDATER_SHA = '0e96707d723509140550084af7e41c2c31046be223ecdf58632b331a7f846854'
PUBLIC_KEY_SHA = 'dd56b1f18b9f81edcf45b9b2268058f4ec5c64fb85bd9359499f4ec05a4b79de'


def require(value, message):
    if not value:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def sha(path):
    return digest(regular(path).read_bytes())


def read(path):
    return json.loads(regular(path).read_text(encoding='utf-8-sig'))


def unlinked(path):
    """Do not resolve a link before checking it; also reject Windows junctions."""
    path = Path(path).absolute()
    for parent in (path, *path.parents):
        info = parent.lstat()
        require(not stat.S_ISLNK(info.st_mode) and not getattr(info, 'st_file_attributes', 0) & 0x400,
                'Linked input is not public evidence: ' + str(parent))
    return path


def regular(path):
    path = unlinked(path)
    require(stat.S_ISREG(path.stat().st_mode), 'Expected a regular file: ' + str(path))
    return path


def encoded(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + '\n').encode('utf-8')


def safe(name):
    require(type(name) is str and name and not name.startswith('/') and '\\' not in name and ':' not in name
            and all(ord(c) >= 32 for c in name)
            and all(p not in ('', '.', '..') for p in name.split('/')), 'Unsafe archive path')
    return name


def valid_sha(value):
    return type(value) is str and re.fullmatch('[0-9a-f]{64}', value) is not None


UNPINNED = object()


class PublicEvidence:
    """Only explicitly verified names enter the frozen export, never a recursive copy."""
    def __init__(self, root):
        self.root = unlinked(root)
        require(self.root.is_dir(), 'Missing public Evidence directory')
        self.files = {}

    def add(self, name, expected=UNPINNED):
        name = safe(name)
        data = regular(self.root / name).read_bytes()
        if expected is not UNPINNED:
            require(valid_sha(expected) and digest(data) == expected, 'Evidence hash differs: ' + name)
        require(name not in self.files or self.files[name] == data, 'Evidence changed while reading: ' + name)
        self.files[name] = data
        return data

    def read(self, name, expected=UNPINNED):
        return json.loads(self.add(name, expected).decode('utf-8-sig'))

    def freeze(self):
        expected = set(self.files)
        directories = {p.as_posix() for name in expected for p in Path(name).parents if p.as_posix() != '.'}
        # Native run_gate creates these even when a suite has no screenshots.
        directories.update('Gates/' + name + '/artifacts' for name in (*FULL_GATES, *FOCUSED_GATES))
        actual = set()
        for folder, dirs, names in os.walk(self.root, followlinks=False):
            for name in dirs:
                path = unlinked(Path(folder) / name)
                relative = path.relative_to(self.root).as_posix()
                require(relative in directories, 'Unexpected public evidence directory: ' + relative)
            for name in names:
                path = regular(Path(folder) / name)
                relative = safe(path.relative_to(self.root).as_posix())
                require(relative in expected, 'Unexpected public evidence file: ' + relative)
                require(path.read_bytes() == self.files[relative], 'Evidence changed after verification: ' + relative)
                actual.add(relative)
        require(actual == expected, 'Public evidence file disappeared')
        require(len({n.casefold() for n in actual}) == len(actual), 'Case-colliding public evidence')
        return {name: digest(data) for name, data in sorted(self.files.items())}


def named_records(records, names, context):
    require(type(records) is list and len(records) == len(names)
            and all(type(x) is dict and type(x.get('name')) is str for x in records),
            'Incomplete ' + context)
    mapped = {item['name']: item for item in records}
    require(len(mapped) == len(records) and set(mapped) == set(names), 'Unexpected or duplicate ' + context)
    return mapped


def verify_process(public, process, log_name, exit_code=0, flags=None, artifact_suffix=None):
    require(type(process) is dict and type(process.get('exit_code')) is int
            and process['exit_code'] == exit_code and process.get('timed_out') is False,
            'Native process did not complete successfully: ' + log_name)
    log = public.add(log_name, process.get('log_sha256')).decode('utf-8-sig', errors='replace')
    if flags is not None:
        command = process.get('command')
        require(type(command) is list and len(command) == len(flags) + 1
                and all(type(v) is str for v in command)
                and command[0].replace('\\', '/').rsplit('/', 1)[-1] == 'Pianino.RegressionTests.exe',
                'Unexpected native test command: ' + log_name)
        for actual, expected in zip(command[1:], flags):
            require(actual == expected if expected != '{output}' else
                    artifact_suffix is not None and actual.replace('\\', '/').endswith(artifact_suffix),
                    'Native test arguments changed: ' + log_name)
    return log


# These are the only non-PNG sidecars produced by the reviewed native gates.
GATE_SIDECARS = {
    'studio-layout-stability3124': ('studio-playback-layout3124.json',),
    'button-text3151': ('button-text3151.json',),
    'visible-startup3150': ('visual3150.json',),
    'playlist-view': ('playlist-view311-results.txt',),
    'usability': ('usability3140.json',),
    'focused-compact-startup': ('visual3150.json',),
    'focused-usability': ('usability3140.json',),
    'focused-preview-volume': ('studio-convenience3130.json',),
}


def verify_gate(public, name, contract, runtime_sha, application_sha):
    flags, minimum, gui, required_pngs = contract
    prefix = 'Gates/' + name + '/'
    gate = public.read(prefix + 'identity.json')
    require(gate.get('schema') == 'pianino-native-gate31710-v1' and gate.get('name') == name
            and gate.get('passed') is True and gate.get('native_windows') is True
            and gate.get('runtime_identity_sha256') == runtime_sha
            and gate.get('source_unchanged') is True and gate.get('runtime_unchanged') is True
            and gate.get('gui') is gui and gate.get('minimum_checks') == minimum
            and type(gate.get('checks')) is int and gate['checks'] >= minimum
            and type(gate.get('failures')) is int and gate['failures'] == 0
            and gate.get('failure_lines') == [] and gate.get('required_screenshots_complete') is True,
            'Native gate identity is not accepted: ' + name)
    log = verify_process(public, gate.get('process'), prefix + 'run.log', flags=flags,
                         artifact_suffix='/Evidence/' + prefix + 'artifacts')
    for sidecar in GATE_SIDECARS.get(name, ()):
        data = public.add(prefix + 'artifacts/' + sidecar)
        if sidecar.endswith('.json'):
            report = json.loads(data.decode('utf-8-sig'))
            version = report.get('application_version', report.get('ApplicationVersion'))
            app_sha = report.get('application_sha256', report.get('ApplicationSha256'))
            require(version == VERSION and app_sha == application_sha, 'Native UI sidecar is from another EXE: ' + name)
        elif name == 'playlist-view':
            log += data.decode('utf-8-sig')
    summaries = re.findall(r'RESULT(?: settings311)?:\s*(\d+)\s+(?:native visible layout )?checks[,;]\s*(\d+)\s+failures', log)
    require(summaries and tuple(map(int, summaries[-1])) == (gate['checks'], 0)
            and not any(line.startswith(('FAIL', 'UI ERROR', 'SKIP', 'NOT_RUN')) or ' TEST ERROR' in line
                        for line in log.splitlines()), 'Native gate log disagrees with PASS identity: ' + name)
    images = gate.get('screenshots_sha256')
    require(type(images) is dict and set(required_pngs) <= set(images), 'Required native screenshots are missing: ' + name)
    for filename, expected in images.items():
        require(safe(filename) == Path(filename).name and filename.endswith('.png'), 'Unexpected screenshot name')
        require(public.add(prefix + 'artifacts/' + filename, expected).startswith(b'\x89PNG\r\n\x1a\n'),
                'Invalid native screenshot: ' + filename)
    return gate


def verify_integrations(public, candidate, source_sha, runtime_sha):
    records = named_records(candidate.get('integrations'), ('model3173', 'capture3173'), 'native integrations')
    for name, report_name, flag, schema in (
            ('model3173', 'model-evidence3173.json', '--audio-model3173', 'pianino-game-audio-model3173-v1'),
            ('capture3173', 'audio-capture-native3173.json', '--audio-capture-native3173', 'pianino-game-audio-native-smoke3173-v1')):
        prefix = 'Integrations/' + name + '/'
        identity = public.read(prefix + 'identity.json')
        require(identity == records[name] and identity.get('schema') == 'pianino-native-integration31710-v1'
                and identity.get('name') == name and identity.get('source_identity_sha256') == source_sha
                and identity.get('runtime_identity_sha256') == runtime_sha and identity.get('real_game_verified') is False,
                'Integration is not bound to this native runtime: ' + name)
        unavailable = name == 'capture3173' and identity.get('status') == 'UNAVAILABLE'
        require(identity.get('passed') is (not unavailable) and identity.get('unavailable') is unavailable
                and identity.get('status') == ('UNAVAILABLE' if unavailable else 'PASS'), 'Native integration failed: ' + name)
        verify_process(public, identity.get('process'), prefix + 'run.log', 2 if unavailable else 0,
                       (flag, '{output}'), '/Evidence/' + prefix + 'artifacts')
        report = public.read(prefix + 'artifacts/' + report_name, identity.get('report_sha256'))
        require(report.get('schema', report.get('Schema')) == schema
                and str(report.get('status', report.get('Status'))).lower() == ('unavailable' if unavailable else 'pass')
                and report.get('passed', report.get('Passed')) is (not unavailable),
                'Integration report disagrees with its identity: ' + name)
        if name == 'model3173':
            require(all(report.get(k) is True for k in ('fixture_synthesized', 'real_production_model', 'environment_restored'))
                    and all(report.get(k) is False for k in ('game_confirmed', 'real_game', 'real_audio_device', 'real_keyboard_input'))
                    and type(report.get('checks')) is list and len(report['checks']) >= 10
                    and all(c.get('passed') is True for c in report['checks']), 'Production model fixture failed')
            for filename, file_id in (('synthetic-piano3173.wav', report.get('fixture', {}).get('wav', {})),
                                      ('recognized3173.mid', report.get('recognition', {}).get('midi', {}))):
                public.add(prefix + 'artifacts/' + filename, file_id.get('sha256'))
            for filename in ('comparison-reference3173.json', 'comparison-adversarial3173.json'):
                public.read(prefix + 'artifacts/' + filename)
        else:
            require(report.get('SyntheticAudioOnly') is True and report.get('Scope') == 'ProcessTree'
                    and report.get('Unavailable') is unavailable, 'Capture scope changed')
            if not unavailable:
                capture = report.get('Capture', {})
                require(report.get('ActivationPassed') is True and capture.get('Scope') == 'ProcessTree'
                        and capture.get('TargetProcessId') == report.get('TargetProcessId')
                        and capture.get('PacketCount', 0) > 0 and capture.get('HasSignal') is True,
                        'Native process capture did not pass')
    require(candidate.get('production_model_fixture_verified') is True
            and candidate.get('native_capture_verified') is records['capture3173']['passed']
            and candidate.get('native_capture_unavailable') is records['capture3173']['unavailable'],
            'Candidate integration summary disagrees')


DETTATO_FILES = (
    'identity.json', 'compile.log', 'install.log', 'paths.json', 'cleanup-compile.log', 'cleanup.log',
    'cleanup3176.json', 'cleanup-repeat.log', 'cleanup-repeat3176.json', 'installed-cleanup3176.json', 'probe.log',
    'synthetic-piano.wav', 'recognized.mid', 'recognition.json', 'request.json', 'ui-compile.log',
    'ui-response.log', 'ui-response/ready.json', 'ui-response/responsiveness.json', 'ui-responsiveness.json', 'inference.log',
)


def verify_compact_runtime(public):
    # This legacy step has no source/runtime SHA fields. Its execution is bound by
    # the successful exact-commit Actions receipt; do not invent a stronger claim.
    prefix = 'Integrations/dettato-runtime3175/'
    for name in DETTATO_FILES:
        public.add(prefix + name)
    recognition = public.read(prefix + 'recognition.json')
    projection = recognition.get('usesPianoProjection')
    require(type(projection) is bool, 'Compact runtime projection declaration is missing')
    if projection:
        request = public.read(prefix + 'request.json')
        studio_path = recognition.get('studioMidiPath')
        require(type(studio_path) is str and studio_path == request.get('outputStudioMidiPath')
                and studio_path.replace('\\', '/').endswith('/Evidence/' + prefix + 'studio.mid')
                and type(recognition.get('studioNoteCount')) is int and recognition['studioNoteCount'] > 0,
                'Compact runtime projection declaration is inconsistent')
        require((public.root / prefix / 'studio.mid').exists(), 'Declared compact runtime projection is missing')
        public.add(prefix + 'studio.mid')
    else:
        require(recognition.get('studioMidiPath') is None and recognition.get('studioNoteCount') is None,
                'Compact runtime declares a projection without using it')
        # A stray studio.mid is deliberately not allowed into the frozen inventory.
    identity = public.read(prefix + 'identity.json')
    require(all(identity.get(k) is True for k in ('native_windows', 'passed', 'isolated_fresh_runtime', 'installed_cleanup_verified'))
            and identity.get('omitted_link_archives') == 18 and identity.get('installed_bytes_freed') == 803227378
            and identity.get('note_count', 0) > 0
            and identity.get('model_stages') == ['transcriber', 'evidence', 'grouper', 'drums']
            and identity.get('backend', {}).get('dettatoVersion') == '2.0.1'
            and identity.get('backend', {}).get('device') == 'CPU', 'Compact native runtime did not pass')
    public.add(prefix + 'synthetic-piano.wav', identity.get('fixture_sha256'))
    cleanup = public.read(prefix + 'installed-cleanup3176.json')
    require(all(cleanup.get(k) is True for k in ('passed', 'native_windows', 'existing_full_footprint_recreated',
                'production_cleanup_used', 'retained_files_byte_identical', 'idempotent'))
            and cleanup.get('files_removed') == 18 and cleanup.get('bytes_freed') == 803227378,
            'Installed compact runtime preservation failed')
    for name in ('ui-response/responsiveness.json', 'ui-responsiveness.json'):
        report = public.read(prefix + name)
        require(report.get('passed') is True and report.get('native_windows') is True, 'Native model UI fixture failed')


def verify_native_evidence(evidence):
    public = PublicEvidence(evidence)
    source = public.read('source-identity.json')
    build = public.read('Build/build-identity.json')
    runtime = public.read('Build/runtime-identity.json')
    regression = public.read('regression-report.json')
    candidate = public.read('candidate-report.json')
    focused = public.read('focused-report.json')
    source_sha = digest(public.files['source-identity.json'])
    build_sha = digest(public.files['Build/build-identity.json'])
    runtime_sha = digest(public.files['Build/runtime-identity.json'])
    require(source.get('schema') == 'pianino-native-source31710-v1' and source.get('candidate_version') == VERSION
            and source.get('recognition_worker_unchanged') is True
            and source.get('validation_helpers_sha256', {}).get('native_validation31710.py') == NATIVE_VALIDATION_SHA,
            'Native source or gate contract is not the reviewed version')
    require(build.get('schema') == 'pianino-native-build31710-v1' and build.get('passed') is True
            and build.get('deterministic_outputs_identical') is True and build.get('candidate_version') == VERSION
            and build.get('source_identity_sha256') == source_sha
            and build.get('candidate_tree_sha256') == source.get('candidate_tree_sha256')
            and runtime.get('version') == VERSION and runtime.get('build_identity_sha256') == build_sha,
            'Source, native build and runtime identity are not the same build')
    builds = named_records(build.get('builds'), ('CandidateA', 'CandidateB'), 'independent native builds')
    outputs = builds['CandidateA'].get('outputs_sha256')
    require(type(outputs) is dict and outputs and outputs == builds['CandidateB'].get('outputs_sha256')
            and builds['CandidateA'].get('packages_sha512') and
            builds['CandidateA']['packages_sha512'] == builds['CandidateB'].get('packages_sha512'),
            'Independent native build outputs disagree')
    frozen = {}
    for prefix in ('Tests/bin/Release/net48/', 'Updater/bin/Release/net48/'):
        frozen.update({n[len(prefix):]: value for n, value in outputs.items() if n.startswith(prefix)})
    require(len(frozen) == 26 and frozen == runtime.get('files') and all(valid_sha(v) for v in frozen.values()),
            'Runtime is not the exact deterministic test output')
    for name, record in builds.items():
        for phase in ('restore', 'build'):
            verify_process(public, record.get(phase), 'Build/' + name + '-' + phase + '.log')
    environment = public.read('Windows/environment.json')
    require(environment.get('schema') == 'pianino-windows-environment3170-v1'
            and environment.get('status') == 'PASS_ENVIRONMENT_ONLY'
            and environment.get('native_windows') is True and environment.get('interactive') is True
            and environment.get('mono') is False and environment.get('is_mono', False) is False
            and str(environment.get('run_id')) == str(source.get('run_id'))
            and environment.get('source_commit') == source.get('repository_commit')
            and build.get('host', {}).get('original_environment_sha256') == digest(public.files['Windows/environment.json']),
            'Native environment is not bound to this build/run')
    public.add('Windows/windows-desktop.png', environment.get('screenshot_sha256'))
    public.read('Windows/audio-services3173.json')
    for name in ('download-source.log', 'download-playlist.log'):
        public.add(name)
    require(regression.get('schema') == 'pianino-native-regressions31710-v1' and regression.get('passed') is True
            and regression.get('version') == VERSION and regression.get('deterministic_build') is True
            and candidate.get('schema') == 'pianino-native-candidate31710-v1' and candidate.get('passed') is True
            and candidate.get('version') == VERSION and candidate.get('deterministic_build') is True
            and focused.get('passed') is True, 'Required native reports did not pass')
    full_records = named_records(regression.get('gates'), FULL_GATES, 'full native gates')
    require(named_records(candidate.get('gates'), FULL_GATES, 'candidate native gates') == full_records,
            'Candidate and regression summaries disagree')
    focused_records = named_records(focused.get('gates'), FOCUSED_GATES, 'focused native gates')
    for name, contract in {**FULL_GATES, **FOCUSED_GATES}.items():
        identity = verify_gate(public, name, contract, runtime_sha, frozen[APP])
        expected = {k: identity[k] for k in ('name', 'passed', 'checks', 'failures')} if name in FULL_GATES else identity
        require((full_records if name in FULL_GATES else focused_records)[name] == expected,
                'Native gate report differs from its original identity: ' + name)
    verify_integrations(public, candidate, source_sha, runtime_sha)
    verify_compact_runtime(public)
    inventory = public.freeze()
    return public, source, build, runtime, candidate, inventory


def verify_upgrade_acceptance(acceptance, identity, package):
    expected = {
        'schema': 'pianino-private-upgrade-acceptance31710-v1', 'version': VERSION, 'original_client_version': '3.17.9.0',
        'passed': True, 'status': 'PASS_PRIVATE_NATIVE_UPGRADE_AND_ROLLBACK', 'failure_stage': 'NONE',
        'private_artifacts_exported': False, 'private_key_exported': False, 'stable_feed_written': False, 'publication_ready': False,
        'baseline_full_sha256': BASELINE_SHA, 'baseline_full_bytes': BASELINE_BYTES,
        'baseline_application_sha256': BASELINE_APP_SHA, 'baseline_updater_sha256': BASELINE_UPDATER_SHA,
        'candidate_source_tree_sha256': identity['source_tree_sha256'],
        'candidate_native_report_sha256': identity['native_candidate_report_sha256'],
        'candidate_build_identity_sha256': identity['native_build_identity_sha256'],
        'application_sha256': identity['application_sha256'], 'package_sha256': package['sha256'], 'package_bytes': package['bytes'],
        'public_key_xml_sha256': PUBLIC_KEY_SHA, 'native_checks': 53, 'original_playlist_files_preserved': 128,
        **{name: True for name in UPGRADE_TRUE_FIELDS},
    }
    require(type(acceptance) is dict and set(acceptance) == set(expected) | {'feed_sha256', 'feed_bytes'},
            'Unexpected public upgrade acceptance schema or extra private fields')
    for name, value in expected.items():
        require(type(acceptance.get(name)) is type(value) and acceptance[name] == value,
                'Upgrade acceptance differs from this release: ' + name)
    require(valid_sha(acceptance['feed_sha256']) and type(acceptance['feed_bytes']) is int
            and 0 < acceptance['feed_bytes'] <= 1024 * 1024, 'Invalid accepted signed feed identity')


def zip_files(path, files):
    require(not path.exists(), 'Preserve an existing delivery: ' + str(path))
    require(len({n.casefold() for n in files}) == len(files), 'Case-colliding ZIP')
    with zipfile.ZipFile(path, 'x') as archive:
        for name, data in sorted(files.items()):
            info = zipfile.ZipInfo(safe(name), STAMP)
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    with zipfile.ZipFile(path) as archive:
        require(archive.testzip() is None, 'Output CRC mismatch')
        require(set(archive.namelist()) == set(files), 'Output inventory mismatch')
        require(all(archive.read(n) == data for n, data in files.items()), 'Output bytes changed')
    return {'file': path.name, 'bytes': path.stat().st_size, 'sha256': sha(path)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--baseline-full', required=True, type=Path)
    parser.add_argument('--native-artifacts', required=True, type=Path)
    parser.add_argument('--workflow-receipt', required=True, type=Path)
    parser.add_argument('--visual-review', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--phase', choices=('staged-update', 'complete'), default='staged-update')
    parser.add_argument('--upgrade-acceptance', type=Path)
    parser.add_argument('--release-folder-url')
    parser.add_argument('--release-report', type=Path)
    args = parser.parse_args()
    source = unlinked(args.source)
    artifacts = unlinked(args.native_artifacts)
    require(source.is_dir() and artifacts.is_dir(), 'Missing source or native artifacts')
    evidence = artifacts / 'Evidence'
    public, source_id, build, runtime_id, candidate, evidence_inventory = verify_native_evidence(evidence)
    workflow = read(args.workflow_receipt)
    visual = read(args.visual_review)
    require(workflow['commit'] == source_id['repository_commit'] and str(workflow['run_id']) == str(source_id['run_id'])
            and workflow['conclusion'] == 'success' and workflow['all_required_steps_passed'] is True,
            'Native Actions completion is not bound to this source')
    require(visual['passed'] is True and visual['application_sha256'] == runtime_id['files'][APP]
            and str(visual['run_id']) == str(source_id['run_id'])
            and type(visual.get('screenshots_sha256')) is dict and visual['screenshots_sha256'],
            'Visual review is not bound to this EXE or has no reviewed screenshots')
    for relative, expected in visual['screenshots_sha256'].items():
        require(safe(relative) in evidence_inventory and relative.endswith('.png')
                and evidence_inventory[relative] == expected, 'Reviewed image is not verified native evidence: ' + relative)
    inventory_helper = next((p for p in (Path(__file__).with_name('prepare_overlay31710.py'),
        Path(__file__).parents[1] / 'ci/Release31710/prepare_overlay31710.py') if p.is_file()), None)
    require(inventory_helper is not None, 'Exact source inventory helper is missing')
    spec = importlib.util.spec_from_file_location('source_inventory31710', inventory_helper)
    helper = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(helper)
    actual_source = helper.inventory(source)
    require(actual_source == source_id['source_files_sha256']
            and helper.tree_hash(actual_source) == source_id['candidate_tree_sha256'], 'Source changed after native build')
    runtime_zip = artifacts / 'Delivery' / (PREFIX + '_Native_Candidate_Runtime.zip')
    archive_id = read(artifacts / 'Delivery/runtime-archive-identity.json')
    require(sha(runtime_zip) == archive_id['sha256'] and runtime_zip.stat().st_size == archive_id['bytes']
            and archive_id['files'] == runtime_id['files'], 'Runtime archive changed')
    with zipfile.ZipFile(runtime_zip) as archive:
        require(archive.testzip() is None, 'Runtime archive CRC failed')
        require(set(archive.namelist()) == {'Runtime/' + n for n in runtime_id['files']}, 'Unexpected runtime file')
        runtime = {name: archive.read('Runtime/' + name) for name in runtime_id['files']}
    require({n: digest(data) for n, data in runtime.items()} == runtime_id['files'], 'Runtime bytes differ from tested EXE')
    require(sha(args.baseline_full) == BASELINE_SHA, 'Full baseline is not the exact public 3.17.9 archive')
    with zipfile.ZipFile(args.baseline_full) as archive:
        require(archive.testzip() is None, 'Full baseline CRC failed')
        prefix = 'Pianino_Studio_3.17.9/'
        require(all(n.startswith(prefix) for n in archive.namelist()), 'Unexpected baseline root')
        old = {n[len(prefix):]: archive.read(n) for n in archive.namelist() if not n.endswith('/')}
    channel = (source / 'Release/update-channel.json').read_bytes()
    require(digest(channel) == CHANNEL_SHA and channel == old['App/update-channel.json'], 'Trusted channel changed')
    production = {n: b for n, b in runtime.items() if not n.startswith('Pianino.RegressionTests.')}
    production['update-channel.json'] = channel
    baseline_production = {n[4:] for n in old if n.startswith('App/') and not n.startswith('App/playlist/') and n != 'App/portable.mode'}
    require(len(production) == 24 and set(production) == baseline_production, 'Unexpected production payload')
    files = [{'Path': n, 'Length': len(data), 'Sha256': digest(data)}
             for n, data in sorted(production.items(), key=lambda item: item[0].casefold())]
    manifest = {'SchemaVersion': 1, 'Product': 'PianinoStudio', 'Version': VERSION, 'EntryPoint': APP, 'Files': files}
    update = {'App/' + n: data for n, data in production.items()}
    update['update-manifest.json'] = encoded(manifest)
    require(public.freeze() == evidence_inventory, 'Native evidence changed before packaging')
    require(not args.output.exists(), 'Use a fresh output directory')
    args.output.mkdir(parents=True)
    outputs = [zip_files(args.output / (PREFIX + '_Update.zip'), update)]
    identity = {'schema': 'pianino-release-package31710-v1', 'version': VERSION,
                'source_tree_sha256': source_id['candidate_tree_sha256'], 'commit': source_id['repository_commit'],
                'native_run_id': source_id['run_id'], 'phase': args.phase,
                'native_build_identity_sha256': sha(evidence / 'Build/build-identity.json'),
                'native_candidate_report_sha256': sha(evidence / 'candidate-report.json'),
                'native_evidence_files_sha256': evidence_inventory,
                'visual_review_sha256': sha(args.visual_review), 'baseline_full_sha256': BASELINE_SHA,
                'application_sha256': digest(production[APP]), 'production_files': files,
                'package_sha256': outputs[0]['sha256'], 'package_bytes': outputs[0]['bytes'],
                'runtime_files_sha256': {n: digest(data) for n, data in production.items()},
                'real_game_test_performed': False, 'signed': False, 'published': False}
    if args.phase == 'complete':
        require(args.upgrade_acceptance is not None and args.release_report is not None
                and args.release_folder_url and args.release_folder_url.startswith('https://drive.google.com/drive/folders/'),
                'Complete release needs successful upgrade evidence, report and folder')
        acceptance = read(args.upgrade_acceptance)
        verify_upgrade_acceptance(acceptance, identity, outputs[0])
        identity['upgrade_acceptance_sha256'] = sha(args.upgrade_acceptance)
        extras = {n: b for n, b in old.items() if n.startswith(('App/playlist/', 'Licenses/'))
                  or n in ('Start_Portable.cmd', 'App/portable.mode')}
        require(sum(n.startswith('App/playlist/') for n in extras) == 128, 'Incomplete original playlist')
        require(extras['App/portable.mode'] == b'', 'Unexpected portable sentinel')
        full = {'App/' + n: data for n, data in production.items()}
        full.update(extras)
        for name in ('README_3.17.10_RU.md', 'CHANGELOG_3.17.10.md'):
            full[name] = (source / name).read_bytes()
        readme = old['README_RU.txt'].decode('utf-8-sig').replace('3.17.9', '3.17.10')
        readme = readme.replace('https://drive.google.com/drive/folders/1CWs0P0MEQKcKAVDR-_h_MrHaI8BX82jd', args.release_folder_url)
        readme += '\r\nНОВОЕ: F3 — пауза / продолжение, F4 — стоп. Ручной режим и HUD — на главной; «Играть самому» — в предпросмотре.\r\nПодробности: README_3.17.10_RU.md.\r\n'
        full['README_RU.txt'] = readme.encode('utf-8')
        full['Release_Report_3.17.10_RU.md'] = args.release_report.read_bytes()
        full['package-info.json'] = encoded(identity)
        outputs.append(zip_files(args.output / (PREFIX + '_Full.zip'), {PREFIX + '/' + n: b for n, b in full.items()}))
        sources = {}
        for name, expected in actual_source.items():
            data = regular(source / safe(name)).read_bytes()
            require(digest(data) == expected, 'Source changed during packaging: ' + name)
            sources['Source/' + name] = data
        sources['SOURCE_FILES_SHA256.txt'] = ''.join(h + '  ' + n + '\n' for n, h in sorted(actual_source.items())).encode('utf-8')
        sources['package-info.json'] = encoded(identity)
        outputs.append(zip_files(args.output / (PREFIX + '_Source.zip'), sources))
        require(public.freeze() == evidence_inventory, 'Native evidence changed before export')
        verified = {'Evidence/' + name: data for name, data in public.files.items()}
        verified['Release/visual-review.json'] = args.visual_review.read_bytes()
        verified['Release/upgrade-acceptance.json'] = args.upgrade_acceptance.read_bytes()
        verified['Release/workflow-completion.json'] = args.workflow_receipt.read_bytes()
        verified['Release/Release_Report_3.17.10_RU.md'] = args.release_report.read_bytes()
        verified['package-info.json'] = encoded(identity)
        outputs.append(zip_files(args.output / (PREFIX + '_Windows_Evidence.zip'), verified))
    identity['artifacts'] = outputs
    (args.output / (PREFIX + '_Package_Identity.json')).write_bytes(encoded(identity))
    (args.output / (PREFIX + '_SHA256SUMS.txt')).write_text(''.join(x['sha256'] + '  ' + x['file'] + '\n' for x in outputs), encoding='utf-8')
    print(json.dumps({'version': VERSION, 'phase': args.phase, 'artifacts': outputs}, indent=2))


if __name__ == '__main__':
    main()
