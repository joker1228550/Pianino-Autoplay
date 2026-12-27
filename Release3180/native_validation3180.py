#!/usr/bin/env python3
"""Exact baseline + reviewed overlay, deterministic Windows builds, bounded regressions.

Only the explicit Evidence and allowlisted runtime ZIP are intended for export.
Private fixture profiles and captured real-user audio are never exported here.
"""
import argparse
import base64
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import zipfile

from prepare_overlay3180 import inventory, require, safe_name, sha, tree_hash, write_new
from usability_coverage3180 import verify_usability_coverage
from pinned_source_cache import PinnedSourceCache
from runtime_cache_lock3180 import install as install_runtime_cache_lock

HERE = Path(__file__).resolve().parent
CONFIG = json.loads((HERE / 'inputs3180.json').read_text())
APP = 'Tower Unite Instrument Autoplayer.exe'
RUNNER = 'Pianino.RegressionTests.exe'
SOLUTION = 'Tower Unite Instrument Autoplayer.sln'
NEW_PNGS = tuple('game-audio-' + view + '3173-' + scale + '.png'
                 for view in ('options', 'report') for scale in ('100', '150'))
DIAGNOSTICS_PNGS = tuple(name.format(scale=scale)
                        for scale in ('100', '125') for name in (
                            'diagnostics-hub3174-{scale}-narrow.png',
                            'diagnostics-hub3174-{scale}-expanded.png',
                            'cache3174-{scale}-narrow.png',
                            'audio-options3174-{scale}-narrow.png',
                            'audio-result3174-{scale}-narrow.png'))


def read(path):
    return json.loads(Path(path).read_text(encoding='utf-8-sig'))


def command_log(command, path, *, cwd=None, env=None, timeout=600):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    started = time.monotonic()
    timed_out, cleanup = False, None
    with path.open('x', encoding='utf-8') as stream:
        process = subprocess.Popen([str(x) for x in command], cwd=cwd, env=env,
                                   stdout=stream, stderr=subprocess.STDOUT,
                                   creationflags=subprocess.CREATE_NEW_PROCESS_GROUP if os.name == 'nt' else 0)
        try:
            code = process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            if os.name == 'nt':
                retired = subprocess.run(['taskkill', '/PID', str(process.pid), '/T', '/F'],
                                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=15)
                cleanup = {'owned_pid': process.pid, 'taskkill_exit': retired.returncode}
            else:
                process.kill()
            try:
                code = process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                raise RuntimeError('Owned test process could not be retired; do not run more fixtures')
    return {'command': [str(x) for x in command], 'exit_code': code, 'timed_out': timed_out,
            'cleanup': cleanup, 'elapsed_seconds': round(time.monotonic() - started, 3),
            'log_sha256': sha(path)}


def verify_source(source, receipt):
    current = inventory(source)
    require(tree_hash(current) == receipt['candidate_tree_sha256']
            and len(current) == receipt['candidate_file_count'], 'Source input closure changed')
    return current


def modules(root):
    sys.path.insert(0, str(root / 'CandidateA/Release3170'))
    import release_common3170 as common
    import windows_runtime3170 as native
    install_runtime_cache_lock(common)
    return common, native


def prepare(root, overlay, *, source_only=False):
    require(type(source_only) is bool, 'Preparation scope must be explicit')
    require(not root.exists(), 'Use a fresh validation root; preserve previous attempts')
    root.mkdir(parents=True)
    evidence = root / 'Evidence'
    evidence.mkdir()
    # Optional CI cache contains only the already public, hash-pinned
    # legacy SOURCE archive. Never cache playlist, profiles or model output.
    cache = PinnedSourceCache.from_environment(CONFIG['source'])
    for role in (('source',) if source_only else ('source', 'playlist')):
        archive_path = root / (role + '.zip')
        log = evidence / ('download-' + role + '.log')
        if role == 'source' and cache is not None and cache.restore(archive_path):
            log.write_text(json.dumps({'input': role, 'status': 'PASS',
                                       'origin': 'verified-public-source-cache',
                                       'bytes': CONFIG['source']['bytes'],
                                       'actual_sha256': CONFIG['source']['sha256']}) + '\n', encoding='utf-8')
            continue
        received = command_log([sys.executable, HERE / 'download_exact_public3180.py', role, archive_path],
                               log, timeout=210)
        require(received['exit_code'] == 0 and not received['timed_out'], 'Failed exact public ' + role + ' input')
    input_scope = dict(
        schema='pianino.validation-input-scope.v1',
        mode='source-only' if source_only else 'source-and-pinned-playlist',
        source_archive_sha256=CONFIG['source']['sha256'],
        playlist=None if source_only else dict(
            origin='pinned-project-archive', sha256=CONFIG['playlist']['sha256'],
            bytes=(root / 'playlist.zip').stat().st_size),
        corpus_input_present=not source_only, corpus_validated=False,
        playlist_downloaded=not source_only)
    write_new(evidence / 'input-scope.json', input_scope)
    baseline = root / 'Baseline31710'
    baseline.mkdir()
    require(sha(root / 'source.zip') == CONFIG['source']['sha256'], 'Source archive identity differs')
    with zipfile.ZipFile(root / 'source.zip') as archive:
        seen, total = set(), 0
        for item in archive.infolist():
            if item.filename in ('SOURCE_FILES_SHA256.txt', 'package-info.json'):
                require(not item.is_dir() and item.file_size <= 2 * 1024 * 1024, 'Unexpected source archive metadata')
                continue
            require(item.filename.startswith('Source/'), 'Unexpected source ZIP root')
            if item.is_dir():
                continue
            relative = safe_name(item.filename[len('Source/'):])
            require(relative.casefold() not in seen and (item.external_attr >> 16) & 0o170000 != 0o120000,
                    'Duplicate or linked ZIP member')
            seen.add(relative.casefold())
            total += item.file_size
            require(total <= 200 * 1024 * 1024, 'Source input exceeds bounded extraction size')
            destination = baseline / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            with archive.open(item) as source, destination.open('xb') as target:
                shutil.copyfileobj(source, target)
    before = inventory(baseline)
    require(tree_hash(before) == CONFIG['source']['tree_sha256'] and len(before) == CONFIG['source']['file_count'],
            'The received baseline tree is not the exact Windows-tested 3.17.10 tree')
    # Only publish into the local cache after archive and extracted tree
    # have both been verified. A corrupt cached entry is a hard refusal.
    if cache is not None:
        cache.publish(root / 'source.zip')
    manifest = read(overlay / 'manifest.json')
    require(manifest['schema'] == 'pianino-source-overlay3180-v1'
            and manifest['baseline_archive_sha256'] == CONFIG['source']['sha256']
            and manifest['baseline_tree_sha256'] == tree_hash(before)
            and manifest['candidate_version'] == CONFIG['candidate_version']
            and manifest['recognition_worker_unchanged'] is True, 'Unexpected candidate overlay identity or scope')
    candidate = root / 'CandidateA'
    shutil.copytree(baseline, candidate)
    listed = set()
    for name, item in manifest['files'].items():
        safe_name(name)
        require(not name.startswith('SongRecognitionWorker/'), 'Model/recognition changes need expanded validation')
        require(item['before_sha256'] == before.get(name), 'Overlay baseline file identity differs: ' + name)
        patch = overlay / 'files' / name
        require(patch.is_file() and not patch.is_symlink() and sha(patch) == item['after_sha256'], 'Overlay bytes differ: ' + name)
        target = candidate / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(patch, target)
        listed.add(name)
    require(set(inventory(overlay / 'files')) == listed, 'Unlisted overlay source file')
    after = verify_source(candidate, manifest)
    # Pin SDK selection through the parent; source bytes remain unchanged.
    write_new(root / 'global.json', {'sdk': {'version': CONFIG['dotnet_sdk'], 'rollForward': 'disable', 'allowPrerelease': False}})
    shutil.copytree(candidate, root / 'CandidateB')
    receipt = {'schema': 'pianino-native-source3180-v1', 'candidate_version': CONFIG['candidate_version'],
               'source_archive_sha256': sha(root / 'source.zip'), 'baseline_tree_sha256': tree_hash(before),
               'candidate_tree_sha256': tree_hash(after), 'candidate_file_count': len(after),
               'overlay_manifest_sha256': sha(overlay / 'manifest.json'), 'changes': manifest['files'],
               'source_files_sha256': after, 'recognition_worker_unchanged': True,
               'validation_helpers_sha256': {p.name: sha(p) for p in HERE.iterdir() if p.is_file()},
               'repository_commit': os.environ.get('GITHUB_SHA'), 'run_id': os.environ.get('GITHUB_RUN_ID'),
               'validation_input_scope': input_scope,
               'scope': ('Exact reviewed source only; no playlist or corpus prepared.' if source_only else
                         'Exact reviewed source and offline corpus; no inference model changes or updater publication.')}
    write_new(evidence / 'source-identity.json', receipt)
    print(json.dumps({'prepared': True, 'source_files': len(after), 'changed_files': len(manifest['files'])}))


def package_graph(source):
    result = {}
    for path in source.rglob('project.assets.json'):
        for name, library in read(path).get('libraries', {}).items():
            if library.get('type') == 'package':
                key = name.lower()
                value = library.get('sha512')
                require(isinstance(value, str) and value, 'Missing NuGet package content hash')
                require(key not in result or result[key] == value, 'Package identity disagrees between projects')
                result[key] = value
    require(bool(result), 'No restored package identities were recorded')
    return result


def build(root):
    require(os.name == 'nt', 'Build receipt requires native Windows')
    common, native = modules(root)
    host = native.environment_host(root / 'Evidence/Windows/environment.json')
    receipt = read(root / 'Evidence/source-identity.json')
    dotnet = shutil.which('dotnet')
    require(dotnet is not None, 'dotnet SDK not installed')
    sdk = subprocess.run([dotnet, '--version'], cwd=root, text=True, capture_output=True, timeout=30)
    require(sdk.returncode == 0 and sdk.stdout.strip() == CONFIG['dotnet_sdk'], 'Exact pinned SDK is required')
    records, output_sets, graphs = [], [], []
    for name in ('CandidateA', 'CandidateB'):
        source = root / name
        verify_source(source, receipt)
        restore = command_log([dotnet, 'restore', SOLUTION, '--nologo', '--disable-parallel', '-m:1', '-nr:false'],
                              root / ('Evidence/Build/' + name + '-restore.log'), cwd=source, timeout=300)
        require(restore['exit_code'] == 0 and not restore['timed_out'], 'NuGet restore failed: ' + name)
        command = [dotnet, 'build', SOLUTION, '--configuration', 'Release', '--no-restore', '--nologo',
                   '-m:1', '-nr:false', '-p:UseSharedCompilation=false', '-p:Deterministic=true',
                   '-p:ContinuousIntegrationBuild=true', '-p:PathMap=' + str(source) + '=/src']
        compiled = command_log(command, root / ('Evidence/Build/' + name + '-build.log'), cwd=source, timeout=360)
        require(compiled['exit_code'] == 0 and not compiled['timed_out'], 'Native solution build failed: ' + name)
        verify_source(source, receipt)
        outputs = common.output_inventories(source)
        graph = package_graph(source)
        output_sets.append(outputs)
        graphs.append(graph)
        records.append({'name': name, 'restore': restore, 'build': compiled,
                        'outputs_sha256': outputs, 'packages_sha512': graph})
    identical = output_sets[0] == output_sets[1] and graphs[0] == graphs[1]
    identity = {'schema': 'pianino-native-build3180-v1', 'passed': identical,
                'candidate_version': CONFIG['candidate_version'], 'deterministic_outputs_identical': identical,
                'candidate_tree_sha256': receipt['candidate_tree_sha256'], 'source_identity_sha256': sha(root / 'Evidence/source-identity.json'),
                'sdk_version': sdk.stdout.strip(), 'dotnet_executable_sha256': sha(dotnet), 'host': host, 'builds': records}
    write_new(root / 'Evidence/Build/build-identity.json', identity)
    require(identical, 'Independent builds produced different outputs or package identities')
    runtime = root / 'Runtime'
    runtime.mkdir()
    expected = common.frozen_files(output_sets[0])
    for name in expected:
        group = 'Updater' if name.startswith('Pianino.Updater.') else 'Tests'
        original = root / 'CandidateA' / group / 'bin/Release/net48' / name
        target = runtime / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(original, target)
    common.runtime_inventory(runtime, expected)
    escaped = str(runtime / APP).replace("'", "''")
    probe = "[Console]::WriteLine([Reflection.AssemblyName]::GetAssemblyName('" + escaped + "').Version.ToString())"
    version = subprocess.run(['powershell', '-NoLogo', '-NoProfile', '-NonInteractive', '-EncodedCommand',
                              base64.b64encode(probe.encode('utf-16-le')).decode()], capture_output=True, text=True, timeout=30)
    require(version.returncode == 0 and version.stdout.strip() == CONFIG['candidate_version'], 'Built application version differs')
    write_new(root / 'Evidence/Build/runtime-identity.json', {'files': expected, 'build_identity_sha256': sha(root / 'Evidence/Build/build-identity.json'),
                                                            'version': version.stdout.strip(), 'scope': 'Unsigned native candidate, not an updater package.'})
    delivery = root / 'Delivery'
    delivery.mkdir()
    archive_path = delivery / 'Pianino_Studio_3.18.0_Native_Candidate_Runtime.zip'
    with zipfile.ZipFile(archive_path, 'x', compression=zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for name in sorted(expected):
            info = zipfile.ZipInfo('Runtime/' + name, (2026, 11, 30, 0, 0, 0))
            info.compress_type, info.external_attr = zipfile.ZIP_DEFLATED, 0o100644 << 16
            archive.writestr(info, (runtime / name).read_bytes())
    write_new(delivery / 'runtime-archive-identity.json', {'sha256': sha(archive_path), 'bytes': archive_path.stat().st_size,
                                                        'files': expected, 'publication_ready': False})
    print(json.dumps({'built': True, 'deterministic': True, 'runtime_files': len(expected)}))


def run_gate(root, name, flags, minimum, *, gui=False, required_pngs=()):
    common, native = modules(root)
    host = native.environment_host(root / 'Evidence/Windows/environment.json')
    runtime = root / 'Runtime'
    expected = read(root / 'Evidence/Build/runtime-identity.json')['files']
    runtime_markers_before = common.runtime_inventory(runtime, expected)
    gate = root / 'Evidence/Gates' / name
    artifacts = gate / 'artifacts'
    artifacts.mkdir(parents=True)
    profile = root / 'PrivateProfiles' / name
    environment = os.environ.copy()
    for key, folder in {'PIANINO_PROFILE_ROOT': 'root', 'PIANINO_SETTINGS_PROFILE': 'settings',
                        'PIANINO_PLAYLIST_PROFILE': 'playlist', 'PIANINO_LOGS_PROFILE': 'logs',
                        'PIANINO_BROWSER_PROFILE': 'browser', 'PIANINO_LEGACY_SONGS': 'empty-legacy',
                        'XDG_CONFIG_HOME': 'config', 'XDG_DATA_HOME': 'data'}.items():
        directory = profile / folder
        directory.mkdir(parents=True)
        environment[key] = str(directory)
    environment['PIANINO_OFFLINE_METADATA'] = '1'
    environment['PIANINO_SONG_UI_EVIDENCE'] = str(artifacts)
    environment['PIANINO_AUDIO3173_SCREENSHOTS'] = str(artifacts)
    environment['PIANINO_DIAGNOSTICS3174_SCREENSHOTS'] = str(artifacts)
    environment['PIANINO_PLAYBACK3175_SCREENSHOTS'] = str(artifacts)
    environment['PIANINO_CATALOG39_EVIDENCE'] = str(artifacts)
    environment['PIANINO_CATALOG_HEADER_EVIDENCE'] = str(artifacts)
    environment['PIANINO_MANUAL31710_SCREENSHOTS'] = str(artifacts)
    environment['PIANINO_OVERLAY31710_SCREENSHOTS'] = str(artifacts)
    environment['PIANINO_NEON3180_SCREENSHOTS'] = str(artifacts)
    corpus = None
    if name in ('core', 'early-core'):
        from run_gate3170 import prepare_core_corpus
        corpus = prepare_core_corpus(root / 'playlist.zip', profile / 'legacy-corpus')
        environment['PIANINO_LEGACY_SONGS'] = corpus['directory']
        environment.pop('PIANINO_LOGS_PROFILE', None)
    settings = Path(environment['PIANINO_SETTINGS_PROFILE'])
    (settings / 'updates').mkdir()
    (settings / 'updates/channel.json').write_text('{"SchemaVersion":1,"Mode":2,"ChannelOrigin":"official"}\n')
    (settings / 'workspace').mkdir()
    (settings / 'workspace/interface.json').write_text('{"TextScalePercent":100,"Compact":false,"MusicalOverview":true,"GuideDismissed":false}\n')
    working = profile / 'working'
    working.mkdir()
    flags = [v.replace('{output}', str(artifacts)) for v in flags]
    process = command_log([runtime / RUNNER] + flags, gate / 'run.log', cwd=working, env=environment, timeout=600)
    log = (gate / 'run.log').read_text(encoding='utf-8-sig', errors='replace')
    summary_text = log
    if name == 'playlist-view':
        summary_text += (artifacts / 'playlist-view311-results.txt').read_text(encoding='utf-8-sig')
    matches = re.findall(r'RESULT(?: settings311)?:\s*(\d+)\s+(?:native visible layout )?checks[,;]\s*(\d+)\s+failures', summary_text)
    checks, failures = map(int, matches[-1]) if matches else (0, -1)
    failure_lines = [line for line in log.splitlines() if line.startswith(('FAIL', 'UI ERROR', 'SKIP', 'NOT_RUN')) or ' TEST ERROR' in line]
    images = {}
    for path in artifacts.glob('*.png'):
        require(path.read_bytes().startswith(b'\x89PNG\r\n\x1a\n'), 'Invalid screenshot')
        images[path.name] = sha(path)
    images_complete = all(name in images for name in required_pngs)
    stable = inventory(root / 'CandidateA') == read(root / 'Evidence/source-identity.json')['source_files_sha256']
    runtime_markers_after = common.runtime_inventory(runtime, expected)
    require(native.environment_host(root / 'Evidence/Windows/environment.json') == host, 'Native desktop or Framework changed during tests')
    if corpus:
        require(common.inventory(Path(corpus['directory'])) == corpus['files_sha256'], 'Test corpus changed')
    coverage, coverage_report_sha = None, None
    if name in ('focused-usability', 'usability'):
        coverage_path = artifacts / 'usability3140.json'
        coverage = (verify_usability_coverage(read(coverage_path), expected[APP]) if coverage_path.is_file()
                    else {'passed': False, 'reason': 'required_usability_report_missing'})
        coverage_report_sha = sha(coverage_path) if coverage_path.is_file() else None
    passed = (process['exit_code'] == 0 and not process['timed_out'] and checks >= minimum and failures == 0
              and not failure_lines and images_complete and stable
              and (coverage is None or coverage['passed']))
    identity = {'schema': 'pianino-native-gate3180-v1', 'name': name, 'passed': passed, 'native_windows': True,
                'process': process, 'checks': checks, 'failures': failures, 'minimum_checks': minimum,
                'failure_lines': failure_lines, 'source_unchanged': stable, 'runtime_unchanged': True,
                'empty_runtime_cache_markers_before': runtime_markers_before,
                'empty_runtime_cache_markers_after': runtime_markers_after,
                'gui': gui, 'screenshots_sha256': images, 'required_screenshots_complete': images_complete,
                'runtime_identity_sha256': sha(root / 'Evidence/Build/runtime-identity.json'),
                'required_scenario_coverage': coverage, 'coverage_report_sha256': coverage_report_sha}
    write_new(gate / 'identity.json', identity)
    print(json.dumps({'gate': name, 'passed': passed, 'checks': checks, 'failures': failures, 'screenshots': len(images)}), flush=True)
    return identity


def run_integration(root, name, flag, report_name, schema, allow_unavailable=False):
    common, native = modules(root)
    host = native.environment_host(root / 'Evidence/Windows/environment.json')
    expected = read(root / 'Evidence/Build/runtime-identity.json')['files']
    common.runtime_inventory(root / 'Runtime', expected)
    gate = root / 'Evidence/Integrations' / name
    gate.mkdir(parents=True)
    output = gate / 'artifacts'
    profile = root / 'PrivateProfiles' / name
    environment = os.environ.copy()
    for key, folder in {'PIANINO_PROFILE_ROOT': 'root', 'PIANINO_SETTINGS_PROFILE': 'settings',
                        'PIANINO_PLAYLIST_PROFILE': 'playlist', 'PIANINO_BROWSER_PROFILE': 'browser',
                        'PIANINO_LOGS_PROFILE': 'logs'}.items():
        directory = profile / folder
        directory.mkdir(parents=True)
        environment[key] = str(directory)
    environment['PIANINO_OFFLINE_METADATA'] = '1'
    working = profile / 'working'
    working.mkdir()
    process = command_log([root / 'Runtime' / RUNNER, flag, output], gate / 'run.log', cwd=working,
                          env=environment, timeout=600 if name == 'model3173' else 90)
    report_path = output / report_name
    report = read(report_path) if report_path.is_file() else {}
    observed_schema = report.get('schema', report.get('Schema'))
    status = str(report.get('status', report.get('Status', 'fail'))).lower()
    passed_value = report.get('passed', report.get('Passed'))
    unavailable = (allow_unavailable and status == 'unavailable' and report.get('Unavailable') is True
                   and passed_value is False and process['exit_code'] == 2)
    passed = (status == 'pass' and passed_value is True and process['exit_code'] == 0)
    valid = observed_schema == schema and not process['timed_out'] and (passed or unavailable)
    if name == 'model3173':
        valid = (valid and passed and report.get('fixture_synthesized') is True
                 and report.get('real_production_model') is True and report.get('game_confirmed') is False
                 and report.get('real_game') is False and report.get('real_audio_device') is False
                 and report.get('real_keyboard_input') is False and report.get('environment_restored') is True)
        checks = report.get('checks', [])
        valid = valid and len(checks) >= 10 and all(item.get('passed') is True for item in checks)
        for file_name, identity in (("synthetic-piano3173.wav", report.get('fixture', {}).get('wav', {})),
                                    ("recognized3173.mid", report.get('recognition', {}).get('midi', {}))):
            path = output / file_name
            valid = valid and path.is_file() and sha(path) == identity.get('sha256')
    else:
        valid = valid and report.get('SyntheticAudioOnly') is True and report.get('Scope') == 'ProcessTree'
        if passed:
            capture = report.get('Capture', {})
            valid = (valid and report.get('ActivationPassed') is True and capture.get('Scope') == 'ProcessTree'
                     and capture.get('TargetProcessId') == report.get('TargetProcessId')
                     and capture.get('PacketCount', 0) > 0 and capture.get('HasSignal') is True)
    common.runtime_inventory(root / 'Runtime', expected)
    verify_source(root / 'CandidateA', read(root / 'Evidence/source-identity.json'))
    require(native.environment_host(root / 'Evidence/Windows/environment.json') == host, 'Native integration environment changed')
    identity = {'schema': 'pianino-native-integration3180-v1', 'name': name,
                'status': 'UNAVAILABLE' if valid and unavailable else 'PASS' if valid else 'FAIL',
                'passed': bool(valid and passed), 'unavailable': bool(valid and unavailable),
                'process': process, 'report_sha256': sha(report_path) if report_path.is_file() else None,
                'runtime_identity_sha256': sha(root / 'Evidence/Build/runtime-identity.json'),
                'source_identity_sha256': sha(root / 'Evidence/source-identity.json'),
                'activation_passed': report.get('ActivationPassed'), 'real_game_verified': False,
                'scope': 'Synthetic fixture only. No real game receipt or note sound is claimed.'}
    write_new(gate / 'identity.json', identity)
    print(json.dumps({'integration': name, 'status': identity['status'], 'activation_passed': identity['activation_passed']}), flush=True)
    return identity


def test(root):
    require(os.name == 'nt', 'Native Windows tests are required')
    common, native = modules(root)
    source = root / 'CandidateA'
    receipt = read(root / 'Evidence/source-identity.json')
    verify_source(source, receipt)
    program = (source / 'Tests/Program.cs').read_text(encoding='utf-8-sig')
    for flag in ('--audio-core3173', '--audio-ui3173', '--storage-core3174', '--diagnostics-ui3174', '--playback-fixes3175', '--playback-ui3175', '--recognition-storage3175'):
        require('"' + flag + '"' in program, 'New required regression entry point is missing: ' + flag)
    gates = [
        ('core', (), 2494, False, ()),
        ('queue-maintenance3175', ('--queue-maintenance3175',), 48, False, ()),
        ('runtime-size3175', ('--runtime-size3175',), 11, False, ()),
        ('runtime-maintenance3176', ('--runtime-maintenance3176',), 39, False, ()),
        ('queue-ui3175', ('--queue-ui3175',), 25, True, ()),
        ('storage-core3174', ('--storage-core3174',), 42, False, ()),
        ('playback-fixes3175', ('--playback-fixes3175',), 95, False, ()),
        ('recognition-storage3175', ('--recognition-storage3175',), 31, False, ()),
        ('playback-ui3175', ('--playback-ui3175',), 100, True,
         ('keyboard-arrangement3175-100-narrow.png', 'keyboard-arrangement3175-110-narrow.png', 'keyboard-arrangement3175-125-narrow.png',
          'studio-prepare3175-100-narrow.png', 'studio-prepare3175-110-narrow.png', 'studio-prepare3175-125-narrow.png',
          'keyboard-overload3179-100-narrow.png', 'keyboard-overload3179-125-narrow.png',
          'keyboard-sustain3179-100-narrow.png', 'keyboard-sustain3179-125-narrow.png')),
        ('audio-core3173', ('--audio-core3173',), 1, False, ()),
        ('core3162', ('--core3162',), 1, False, ()),
        ('core3161', ('--core3161',), 1, False, ()),
        ('recognition', ('--recognition3170',), 188, False, ()),
        ('audio-ui3173', ('--audio-ui3173',), 1, True, NEW_PNGS),
        ('diagnostics-ui3174', ('--diagnostics-ui3174',), 20, True, DIAGNOSTICS_PNGS),
        ('song-ui', ('--song-ui3170',), 106, True,
         ('song-recognition3172-analysis-studio-100.png', 'song-recognition3172-analysis-result-125.png',
          'song-recognition3172-transport-pending-125.png', 'song-recognition3172-after-stop-125.png')),
        # A previous identical-source run observed four intermittent geometry
        # failures. Repeat this affected fixture in a fresh process/profile.
        ('preview-concurrency-repeat3172', ('--song-ui3170',), 106, True,
         ('song-recognition3172-analysis-studio-100.png', 'song-recognition3172-analysis-result-125.png',
          'song-recognition3172-transport-pending-125.png', 'song-recognition3172-after-stop-125.png')),
        ('studio-layout-stability3124', ('--studio-playback-layout3124', '{output}'), 100, True, ()),
        ('tempo-ui', ('--tempo-ui3162',), 45, True, ()),
        ('game-ui', ('--game-ui3161',), 1, True, ()),
        ('startup-ui', ('--ui-suite3163', 'GuiRegressionTests', '{output}'), 1, True, ()),
        ('diagnostics-ui', ('--ui-suite3163', 'AudioDiagnostics39GuiRegressionTests', '{output}'), 1, True, ()),
        ('button-text3151', ('--button-text3151', '{output}'), 161, True, ()),
        ('visible-startup3150', ('--visual3150', '--output', '{output}'), 1, True, ()),
    ]
    # Exercise every existing isolated UI suite required by the functional inventory.
    legacy_suites = (
        'OnlineCatalogGuiRegressionTests', 'PlaybackUiRegressionTests', 'InterfaceAuditRegressionTests',
        'FullWorkflowRegressionTests', 'OnlineCatalogPreviewRegressionTests', 'CatalogAutomationGuiRegressionTests',
        'CatalogBrowsing310GuiRegressionTests', 'StudioHotkeyRegressionTests', 'StudioBackgroundHotkeyRegressionTests',
        'PlaylistGuiRegressionTests', 'StudioResponsivenessGuiRegressionTests', 'DraftHistoryGuiRegressionTests',
        'NotationEditorGuiRegressionTests', 'StudioDocumentTransitionGuiRegressionTests', 'MusicWorkspaceGuiRegressionTests',
        'CollectionCatalog38GuiRegressionTests', 'Workbench38GuiRegressionTests',
        'MetadataCollections39GuiRegressionTests', 'StudioGuide39GuiRegressionTests')
    gates.extend(('full-ui-' + suite, ('--ui-suite3163', suite, '{output}'), 1, True, ())
                 for suite in legacy_suites)
    gates.extend([
        ('sources-ui', ('--sources-ui3170',), 1, True, ()),
        ('sources-core', ('--sources3170',), 1, False, ()),
        ('painting', ('--painting3163',), 1, True, ()),
        ('settings-preview', ('--settings-preview311', '{output}'), 53, True, ()),
        ('playlist-view', ('--playlist-view311', '{output}'), 1, True, ()),
        ('usability', ('--usability3140', '{output}'), 1, True, ()),
    ])
    results = [run_gate(root, name, flags, minimum, gui=gui, required_pngs=pngs)
               for name, flags, minimum, gui, pngs in gates]
    passed = all(item['passed'] for item in results)
    report = {'schema': 'pianino-native-regressions3180-v1', 'passed': passed,
              'status': 'PASS_AUTOMATED_CANDIDATE' if passed else 'FAIL_CANDIDATE',
              'accepted_release': False, 'publication_ready': False, 'version': CONFIG['candidate_version'],
              'deterministic_build': read(root / 'Evidence/Build/build-identity.json')['deterministic_outputs_identical'],
              'gates': [{k: g[k] for k in ('name', 'passed', 'checks', 'failures')} for g in results],
              'recognition_worker_unchanged': receipt['recognition_worker_unchanged'],
              'real_majestic_rp_audio_verified': False, 'visual_review_complete': False,
              'scope': 'Native Windows regression fixtures for explicit keyboard arrangement, bounded input transitions, cancellation causes, measured recognition storage, conservative cleanup, full diagnostics and captured UI. All data is synthetic or the exact public corpus; actual game reception/audio is not measured by this job.'}
    write_new(root / 'Evidence/regression-report.json', report)
    require(passed, 'One or more native candidate gates failed; inspect original evidence')


def focused(root):
    require(os.name == 'nt', 'Native Windows focused regressions are required')
    results = [
        run_gate(root, 'focused-pause31710', ('--pause31710',), 1),
        run_gate(root, 'focused-pause-ui31710', ('--pause-ui31710',), 1, gui=True, required_pngs=('main-pause31710.png',)),
        run_gate(root, 'focused-manual31710', ('--manual31710',), 1),
        run_gate(root, 'focused-overlay31710', ('--overlay31710',), 1),
        run_gate(root, 'focused-manual-ui31710', ('--manual-ui31710',), 1, gui=True),
        run_gate(root, 'focused-overlay-ui31710', ('--overlay-ui31710',), 53, gui=True),
        run_gate(root, 'focused-playback', ('--playback-fixes3175',), 95),
        run_gate(root, 'focused-tempo-consent', ('--tempo-ui3162',), 51, gui=True),
        run_gate(root, 'focused-preparation-ui', ('--playback-ui3175',), 100, gui=True,
                 required_pngs=('keyboard-overload3179-100-narrow.png', 'keyboard-overload3179-125-narrow.png',
                                'keyboard-sustain3179-100-narrow.png', 'keyboard-sustain3179-125-narrow.png')),
        run_gate(root, 'focused-compact-startup', ('--visual3150', '--output', '{output}'), 34, gui=True),
        # Required named scenario coverage is verified from the original JSON.
        # The approved compact UI has fewer repeated visible-control records.
        run_gate(root, 'focused-usability', ('--usability3140', '{output}'), 1, gui=True),
        run_gate(root, 'focused-preview-volume', ('--studio-convenience3130', '{output}'), 100, gui=True),
    ]
    write_new(root / 'Evidence/focused-report.json', {'passed': all(r['passed'] for r in results),
        'scope': 'Native F3 pause/resume, physical manual piano input, external non-injected HUD layout/focus/visibility, plus prior playback, compact layout and volume regressions; complete suite remains mandatory.',
        'gates': results})
    require(all(r['passed'] for r in results), 'Focused playback/preparation regressions failed')




def neon(root):
    require(os.name == 'nt', 'Neon acceptance requires native Windows')
    results = [
        run_gate(root, 'neon-ui3180', ('--neon-ui3180',), 84, gui=True,
                 required_pngs=('main3180-1920.png', 'main3180-1366.png', 'main3180-1366-125.png',
                                'main3180-1024-100.png', 'main3180-1024-125.png', 'manual3180-1366-125-scrolled.png',
                                'manual3180-1024-100-scrolled.png', 'manual3180-1024-125-scrolled.png',
                                'composition-menu3180.png', 'collection-menu3180.png', 'settings3180.png', 'preview3180.png',
                                'main3180-1024-125-update-notice.png')),
        run_gate(root, 'neon-overlay3180', ('--neon-overlay3180',), 42, gui=True,
                 required_pngs=('neon-real-partial-chord.png',)),
        run_gate(root, 'neon-catalog3180', ('--neon-catalog3180',), 27, gui=True,
                 required_pngs=('catalog3180.png', 'catalog3180-scrolled-end.png', 'catalog3180-playing-from-main.png',
                                'catalog3180-menu.png', 'catalog3180-details.png', 'catalog3180-compact-1366.png',
                                'catalog3180-history-menu.png', 'catalog3180-tiny-scroll.png')),
    ]
    report = {'schema': 'pianino-neon-production3180-v1', 'passed': all(item['passed'] for item in results),
              'version': CONFIG['candidate_version'], 'gates': results,
              'scope': 'Actual production GUI, native overlay and owned playback fixtures; no standalone design form or real game claim.'}
    write_new(root / 'Evidence/neon-report.json', report)
    return report


def early(root):
    """Fast feedback on the actual production assembly, never a release gate."""
    require(os.name == 'nt', 'Early acceptance requires native Windows')
    results = [
        neon(root),
        run_gate(root, 'early-core', (), 2494),
        run_gate(root, 'early-pause31710', ('--pause31710',), 1),
        run_gate(root, 'early-manual31710', ('--manual31710',), 1),
        run_gate(root, 'early-overlay31710', ('--overlay31710',), 1),
    ]
    passed = all(item['passed'] for item in results)
    write_new(root / 'Evidence/early-report.json', {
        'schema': 'pianino-early-integration3180-v1', 'passed': passed,
        'status': 'PASS_EARLY_NATIVE_FEEDBACK' if passed else 'FAIL_EARLY_NATIVE_FEEDBACK',
        'version': CONFIG['candidate_version'], 'gates': results,
        'accepted_release': False, 'publication_ready': False,
        'scope': 'Production assembly, core/manual/pause/overlay regressions and native UI captures; full regression and upgrade acceptance remain mandatory.'})
    require(passed, 'Early production integration gates failed; preserve the original evidence')


def integrations(root):
    require(os.name == 'nt', 'Native Windows integrations are required')
    source = root / 'CandidateA'
    program = (source / 'Tests/Program.cs').read_text(encoding='utf-8-sig')
    for flag in ('--audio-model3173', '--audio-capture-native3173'):
        require('"' + flag + '"' in program, 'Required native integration entry point is missing: ' + flag)
    model = run_integration(root, 'model3173', '--audio-model3173', 'model-evidence3173.json',
                            'pianino-game-audio-model3173-v1')
    capture = run_integration(root, 'capture3173', '--audio-capture-native3173', 'audio-capture-native3173.json',
                              'pianino-game-audio-native-smoke3173-v1', allow_unavailable=True)
    regression_path = root / 'Evidence/regression-report.json'
    regression = read(regression_path) if regression_path.is_file() else {
        'passed': False, 'accepted_release': False, 'publication_ready': False,
        'real_majestic_rp_audio_verified': False, 'visual_review_complete': False,
        'error': 'Required regression report is missing; independent native integrations still executed.'}
    passed = regression['passed'] and model['passed'] and capture['status'] != 'FAIL'
    report = dict(regression)
    report.update({'schema': 'pianino-native-candidate3180-v1', 'passed': passed,
                   'status': ('PASS_TESTS_WITH_AUDIO_ENDPOINT_UNAVAILABLE' if capture['unavailable'] else 'PASS_AUTOMATED_CANDIDATE')
                             if passed else 'FAIL_CANDIDATE',
                   'integrations': [model, capture], 'native_capture_verified': capture['passed'],
                   'native_capture_unavailable': capture['unavailable'], 'production_model_fixture_verified': model['passed'],
                   'scope': 'Native Windows regressions, UI screenshots, synthetic offline piano through production CPU model, and explicit capture capability result. No real game verification.'})
    write_new(root / 'Evidence/candidate-report.json', report)
    require(passed, 'Native model/capture integration failed; inspect original reports')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('stage', choices=('prepare', 'build', 'neon', 'early', 'focused', 'test', 'integrations'))
    parser.add_argument('--root', type=Path, required=True)
    parser.add_argument('--overlay', type=Path)
    args = parser.parse_args()
    root = args.root.resolve()
    if args.stage == 'prepare':
        require(args.overlay is not None, 'Prepare requires a frozen overlay directory')
        prepare(root, args.overlay.resolve(strict=True))
    elif args.stage == 'build':
        build(root)
    elif args.stage == 'test':
        test(root)
    elif args.stage == 'focused':
        focused(root)
    elif args.stage == 'early':
        early(root)
    elif args.stage == 'neon':
        require(neon(root)['passed'], 'Integrated neon GUI acceptance failed')
    else:
        integrations(root)


if __name__ == '__main__':
    main()

