#!/usr/bin/env python3
"""Stage the exact accepted Windows runtime as a 3.17.9 updater ZIP, locally.

No build, signing, upload or stable-feed write occurs. An update ZIP remains a
validation candidate until the separate native upgrade and visual review pass.
"""
import argparse
import hashlib
import json
from pathlib import Path
import stat
import zipfile

from prepare_overlay3179 import inventory, require, safe_name, sha, tree_hash, write_new

VERSION = '3.17.9.0'
APP = 'Tower Unite Instrument Autoplayer.exe'
CHANNEL_SHA = '0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9'
PUBLIC_KEY_SHA = 'dd56b1f18b9f81edcf45b9b2268058f4ec5c64fb85bd9359499f4ec05a4b79de'
PRODUCTION_FILES = {
    'DarkUI.dll', 'DarkUI.pdb', 'Melanchall.DryWetMidi.dll',
    'Melanchall_DryWetMidi_Native32.dll', 'Melanchall_DryWetMidi_Native64.dll',
    'Microsoft.Web.WebView2.Core.dll', 'Microsoft.Web.WebView2.WinForms.dll',
    'Microsoft.Web.WebView2.Wpf.dll', 'System.Buffers.dll', 'System.Memory.dll',
    'System.Numerics.Vectors.dll', 'System.Resources.Extensions.dll',
    'System.Runtime.CompilerServices.Unsafe.dll', APP, APP + '.config',
    'Tower Unite Instrument Autoplayer.pdb', 'WindowsInput.dll',
    'runtimes/win-arm64/native/WebView2Loader.dll',
    'runtimes/win-x64/native/WebView2Loader.dll', 'runtimes/win-x86/native/WebView2Loader.dll',
    'Pianino.Updater.exe', 'Pianino.Updater.exe.config', 'Pianino.Updater.pdb', 'update-channel.json',
}
RUNNER_FILES = {'Pianino.RegressionTests.exe', 'Pianino.RegressionTests.exe.config', 'Pianino.RegressionTests.pdb'}
RUNTIME_FILES = (PRODUCTION_FILES - {'update-channel.json'}) | RUNNER_FILES
REQUIRED_GATES = {'queue-maintenance3175', 'recognition', 'full-ui-MetadataCollections39GuiRegressionTests', 'song-ui', 'sources-ui', 'runtime-maintenance3176', 'studio-layout-stability3124', 'full-ui-StudioResponsivenessGuiRegressionTests', 'visible-startup3150', 'playback-ui3175', 'core3161', 'full-ui-Workbench38GuiRegressionTests', 'full-ui-FullWorkflowRegressionTests', 'playlist-view', 'runtime-size3175', 'full-ui-StudioBackgroundHotkeyRegressionTests', 'core3162', 'full-ui-PlaybackUiRegressionTests', 'startup-ui', 'full-ui-CatalogAutomationGuiRegressionTests', 'recognition-storage3175', 'full-ui-StudioHotkeyRegressionTests', 'painting', 'core', 'full-ui-DraftHistoryGuiRegressionTests', 'queue-ui3175', 'full-ui-StudioDocumentTransitionGuiRegressionTests', 'diagnostics-ui', 'storage-core3174', 'preview-concurrency-repeat3172', 'usability', 'audio-core3173', 'full-ui-OnlineCatalogPreviewRegressionTests', 'full-ui-CollectionCatalog38GuiRegressionTests', 'sources-core', 'full-ui-InterfaceAuditRegressionTests', 'playback-fixes3175', 'tempo-ui', 'settings-preview', 'game-ui', 'diagnostics-ui3174', 'full-ui-CatalogBrowsing310GuiRegressionTests', 'audio-ui3173', 'full-ui-OnlineCatalogGuiRegressionTests', 'full-ui-StudioGuide39GuiRegressionTests', 'button-text3151', 'full-ui-NotationEditorGuiRegressionTests', 'full-ui-MusicWorkspaceGuiRegressionTests', 'full-ui-PlaylistGuiRegressionTests'}


def read(path):
    return json.loads(Path(path).read_text(encoding='utf-8-sig'))


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + '\n').encode('utf-8')


def inspect_update(path, expected_version=VERSION, expected_app_sha=None):
    path = Path(path)
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= 64 * 1024 * 1024,
            'Expected a bounded, regular update ZIP')
    with zipfile.ZipFile(path) as archive:
        items = archive.infolist()
        expected = {'App/' + name for name in PRODUCTION_FILES} | {'update-manifest.json'}
        require(len(items) == len(expected) and {item.filename for item in items} == expected,
                'Update must contain exactly 24 production files and its manifest')
        require(all(not item.is_dir() and not item.flag_bits & 1 and not stat.S_ISLNK(item.external_attr >> 16)
                    and item.file_size <= 64 * 1024 * 1024 for item in items), 'Invalid update member')
        require(sum(item.file_size for item in items) <= 160 * 1024 * 1024 and archive.testzip() is None,
                'Update expansion bound or CRC differs')
        manifest = json.loads(archive.read('update-manifest.json'))
        require(manifest.get('SchemaVersion') == 1 and manifest.get('Product') == 'PianinoStudio'
                and manifest.get('Version') == expected_version and manifest.get('EntryPoint') == APP,
                'Update manifest identity differs')
        rows = manifest['Files']
        files = {row['Path']: row for row in rows}
        require(len(rows) == len(files) == 24 and set(files) == PRODUCTION_FILES, 'Manifest membership differs')
        for name, row in files.items():
            data = archive.read('App/' + safe_name(name))
            require(type(row['Length']) is int and len(data) == row['Length']
                    and hashlib.sha256(data).hexdigest() == row['Sha256'], 'Manifest file differs: ' + name)
        require(files['update-channel.json']['Sha256'] == CHANNEL_SHA, 'Official channel bytes changed')
        if expected_app_sha is not None:
            require(files[APP]['Sha256'] == expected_app_sha, 'Application bytes differ')
        return manifest


def verify_evidence(source, evidence):
    source_receipt = read(evidence / 'source-identity.json')
    current = inventory(source)
    require(source_receipt.get('schema') == 'pianino-native-source3179-v1'
            and source_receipt.get('candidate_version') == VERSION
            and source_receipt.get('source_files_sha256') == current
            and source_receipt.get('candidate_tree_sha256') == tree_hash(current),
            'Source differs from the exact native-tested tree')
    build = read(evidence / 'Build/build-identity.json')
    require(build.get('schema') == 'pianino-native-build3179-v1' and build.get('passed') is True
            and build.get('candidate_version') == VERSION and build.get('deterministic_outputs_identical') is True
            and build.get('source_identity_sha256') == sha(evidence / 'source-identity.json')
            and build.get('candidate_tree_sha256') == tree_hash(current), 'Native build identity is invalid')
    builds = build.get('builds', [])
    require(len(builds) == 2 and all(item['restore']['exit_code'] == item['build']['exit_code'] == 0
            and not item['restore']['timed_out'] and not item['build']['timed_out'] for item in builds)
            and builds[0]['outputs_sha256'] == builds[1]['outputs_sha256']
            and builds[0]['packages_sha512'] == builds[1]['packages_sha512'], 'Independent builds disagree')
    runtime = read(evidence / 'Build/runtime-identity.json')
    expected = {}
    for prefix in ('Tests/bin/Release/net48/', 'Updater/bin/Release/net48/'):
        for name, value in builds[0]['outputs_sha256'].items():
            if name.startswith(prefix):
                relative = name[len(prefix):]
                require(relative not in expected or expected[relative] == value, 'Build runtime collision')
                expected[relative] = value
    require(runtime.get('version') == VERSION and set(expected) == RUNTIME_FILES
            and runtime.get('files') == expected
            and runtime.get('build_identity_sha256') == sha(evidence / 'Build/build-identity.json'),
            'Frozen runtime is not the accepted deterministic build')
    candidate = read(evidence / 'candidate-report.json')
    require(candidate.get('schema') == 'pianino-native-candidate3179-v1' and candidate.get('passed') is True
            and candidate.get('version') == VERSION and candidate.get('deterministic_build') is True,
            'Native regression/integration acceptance is missing')
    gates = candidate.get('gates', [])
    require(len(gates) == len(REQUIRED_GATES) and {g['name'] for g in gates} == REQUIRED_GATES
            and all(g.get('passed') is True and g.get('failures') == 0 and g.get('checks', 0) > 0 for g in gates),
            'A mandatory native gate is missing or failed')
    integrations = {item['name']: item for item in candidate['integrations']}
    require(set(integrations) == {'model3173', 'capture3173'}
            and integrations['model3173'].get('status') == 'PASS'
            and integrations['capture3173'].get('status') in ('PASS', 'UNAVAILABLE'),
            'Model or native capture capability validation failed')
    for name, report_name, schema in (
            ('model3173', 'model-evidence3173.json', 'pianino-game-audio-model3173-v1'),
            ('capture3173', 'audio-capture-native3173.json', 'pianino-game-audio-native-smoke3173-v1')):
        folder = evidence / 'Integrations' / name
        item = read(folder / 'identity.json')
        detail = read(folder / 'artifacts' / report_name)
        require(item == integrations[name] and item.get('schema') == 'pianino-native-integration3179-v1'
                and item.get('runtime_identity_sha256') == sha(evidence / 'Build/runtime-identity.json')
                and item.get('source_identity_sha256') == sha(evidence / 'source-identity.json')
                and item.get('report_sha256') == sha(folder / 'artifacts' / report_name)
                and item['process']['log_sha256'] == sha(folder / 'run.log')
                and item['process']['timed_out'] is False
                and detail.get('schema', detail.get('Schema')) == schema,
                'Integration evidence differs or belongs to another build: ' + name)
        if name == 'model3173':
            require(item['passed'] is True and item['process']['exit_code'] == 0
                    and detail.get('passed') is True and detail.get('fixture_synthesized') is True
                    and detail.get('real_production_model') is True
                    and detail.get('game_confirmed') is False and detail.get('environment_restored') is True
                    and len(detail.get('checks', [])) >= 10
                    and all(check.get('passed') is True for check in detail['checks']), 'Model execution was not verified')
            for filename, digest in (('synthetic-piano3173.wav', detail['fixture']['wav']['sha256']),
                                     ('recognized3173.mid', detail['recognition']['midi']['sha256'])):
                require(sha(folder / 'artifacts' / filename) == digest, 'Synthetic model evidence changed')
        else:
            require(detail.get('SyntheticAudioOnly') is True and detail.get('Scope') == 'ProcessTree'
                    and ((item['passed'] is True and item['status'] == 'PASS' and item['process']['exit_code'] == 0)
                         or (item['unavailable'] is True and item['status'] == 'UNAVAILABLE'
                             and item['process']['exit_code'] == 2 and detail.get('Unavailable') is True)),
                    'Capture capability evidence is inconsistent')
    for name in REQUIRED_GATES:
        gate = read(evidence / 'Gates' / name / 'identity.json')
        require(gate.get('schema') == 'pianino-native-gate3179-v1' and gate.get('name') == name
                and gate.get('passed') is True and gate.get('native_windows') is True
                and gate.get('source_unchanged') is True and gate.get('runtime_unchanged') is True
                and gate.get('required_screenshots_complete') is True and gate.get('failures') == 0
                and gate.get('runtime_identity_sha256') == sha(evidence / 'Build/runtime-identity.json')
                and gate['process']['exit_code'] == 0 and gate['process']['timed_out'] is False
                and gate['process']['log_sha256'] == sha(evidence / 'Gates' / name / 'run.log'),
                'Native gate receipt failed or belongs to other bytes: ' + name)
        summary = next(item for item in gates if item['name'] == name)
        require(gate.get('failure_lines') == [] and gate.get('checks') == summary['checks']
                and gate['checks'] >= max(1, gate.get('minimum_checks', 1),
                    {'playback-fixes3175': 75, 'recognition-storage3175': 31, 'playback-ui3175': 39}.get(name, 1)),
                'Native regression count or failure lines differ: ' + name)
        if name == 'playback-ui3175':
            require({'keyboard-arrangement3175-100-narrow.png', 'keyboard-arrangement3175-125-narrow.png'}
                    <= set(gate['screenshots_sha256']), 'Keyboard arrangement screenshots are missing')
        require(all(sha(evidence / 'Gates' / name / 'artifacts' / safe_name(image)) == value
                    for image, value in gate['screenshots_sha256'].items()), 'Native screenshot changed: ' + name)
    compact = read(evidence / 'Integrations/dettato-runtime3175/identity.json')
    cleanup = read(evidence / 'Integrations/dettato-runtime3175/installed-cleanup3176.json')
    require(compact.get('passed') is True and compact.get('native_windows') is True
            and compact.get('installed_cleanup_verified') is True
            and compact.get('model_stages') == ['transcriber', 'evidence', 'grouper', 'drums']
            and cleanup.get('passed') is True and cleanup.get('native_windows') is True
            and cleanup.get('production_cleanup_used') is True
            and cleanup.get('files_removed') == 18 and cleanup.get('bytes_freed') == 803227378
            and cleanup.get('retained_files_byte_identical') is True and cleanup.get('idempotent') is True,
            'Installed runtime cleanup or subsequent full-model inference was not verified')
    focused = read(evidence / 'focused-report.json')
    require(focused.get('passed') is True and {g['name'] for g in focused['gates']} == {'focused-playback', 'focused-preparation-ui', 'focused-tempo-consent',
            'focused-compact-startup', 'focused-usability', 'focused-preview-volume'}
            and all(g['passed'] and g['failures'] == 0 for g in focused['gates']), 'Focused playback/UI acceptance is missing')
    for gate in focused['gates']:
        folder = evidence / 'Gates' / gate['name']
        require(read(folder / 'identity.json') == gate and gate.get('native_windows') is True
                and gate.get('runtime_unchanged') is True and gate.get('source_unchanged') is True
                and gate.get('runtime_identity_sha256') == sha(evidence / 'Build/runtime-identity.json')
                and gate.get('required_screenshots_complete') is True and gate['process']['exit_code'] == 0
                and gate['process']['log_sha256'] == sha(folder / 'run.log')
                and all(sha(folder / 'artifacts' / safe_name(name)) == digest for name, digest in gate['screenshots_sha256'].items()),
                'Focused acceptance is incomplete or belongs to different bytes: ' + gate['name'])
    arrangement = read(evidence / 'Gates/playback-ui3175/identity.json')
    require({'keyboard-overload3179-100-narrow.png', 'keyboard-overload3179-125-narrow.png',
             'keyboard-sustain3179-100-narrow.png', 'keyboard-sustain3179-125-narrow.png'}
            <= set(arrangement['screenshots_sha256']), 'New preparation/sustain screenshots are missing')
    return runtime['files'], candidate


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--evidence', type=Path, required=True)
    parser.add_argument('--runtime-zip', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    source, evidence = args.source.resolve(strict=True), args.evidence.resolve(strict=True)
    output = args.output.resolve()
    require(not output.exists() and not output.is_relative_to(source) and not output.is_relative_to(evidence),
            'Choose a fresh output directory outside the source and evidence')
    expected, candidate = verify_evidence(source, evidence)
    runtime = {}
    with zipfile.ZipFile(args.runtime_zip) as archive:
        items = archive.infolist()
        require(len(items) == len(expected) and {i.filename for i in items} == {'Runtime/' + n for n in expected},
                'Runtime archive membership differs')
        require(all(not i.is_dir() and not i.flag_bits & 1 and not stat.S_ISLNK(i.external_attr >> 16)
                    and i.file_size <= 64 * 1024 * 1024 for i in items)
                and sum(i.file_size for i in items) <= 160 * 1024 * 1024 and archive.testzip() is None,
                'Invalid runtime archive')
        for name, digest in expected.items():
            data = archive.read('Runtime/' + name)
            require(hashlib.sha256(data).hexdigest() == digest, 'Frozen runtime bytes differ: ' + name)
            if name not in RUNNER_FILES:
                runtime[name] = data
    channel = (source / 'Release/update-channel.json').read_bytes()
    require(hashlib.sha256(channel).hexdigest() == CHANNEL_SHA, 'Official trust anchor changed')
    runtime['update-channel.json'] = channel
    require(set(runtime) == PRODUCTION_FILES, 'Update includes non-production state or misses a dependency')
    manifest = {'SchemaVersion': 1, 'Product': 'PianinoStudio', 'Version': VERSION, 'EntryPoint': APP,
                'Files': [{'Path': name, 'Length': len(data), 'Sha256': hashlib.sha256(data).hexdigest()}
                          for name, data in sorted(runtime.items())]}
    payload = {'App/' + name: data for name, data in runtime.items()}
    payload['update-manifest.json'] = json_bytes(manifest)
    output.mkdir(parents=True)
    package = output / 'Pianino_Studio_3.17.9_Update.zip'
    with zipfile.ZipFile(package, 'x', compression=zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for name, data in sorted(payload.items()):
            info = zipfile.ZipInfo(safe_name(name), (1980, 1, 1, 0, 0, 0))
            info.create_system, info.external_attr, info.compress_type = 3, 0o100644 << 16, zipfile.ZIP_DEFLATED
            archive.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    inspect_update(package, expected_app_sha=expected[APP])
    require(inventory(source) == read(evidence / 'source-identity.json')['source_files_sha256'],
            'Source changed during packaging')
    summary = {'schema': 'pianino-update-stage3179-v1', 'version': VERSION,
               'package': package.name, 'package_sha256': sha(package), 'package_bytes': package.stat().st_size,
               'application_sha256': expected[APP], 'runtime_files_sha256': {n: hashlib.sha256(v).hexdigest() for n, v in runtime.items()},
               'native_candidate_report_sha256': sha(evidence / 'candidate-report.json'),
               'source_identity_sha256': sha(evidence / 'source-identity.json'),
               'source_tree_sha256': tree_hash(inventory(source)),
               'capture_status': next(i['status'] for i in candidate['integrations'] if i['name'] == 'capture3173'),
               'native_upgrade_verified': False, 'visual_review_complete': False,
               'signed': False, 'published': False, 'publication_ready': False}
    write_new(output / 'package-identity3179.json', summary)
    print(json.dumps(summary, ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()

