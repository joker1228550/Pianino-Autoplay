"""Capture the reproduced compact-card defect in its exact earlier executable."""
import json
import os
from pathlib import Path
import shutil
import urllib.request

from native_validation3177 import APP, RUNNER, command_log, read, run_gate
from prepare_overlay3177 import inventory, require, sha, tree_hash, write_new

OLD_APP = '97e77ac6f52e58a6016957abd7f8ee215038937ae43ef46a9fd0752e018cb8a0'
OLD_THEME = '4491201b8983bf64f68afdecd7b76dd8dde3e6ac05f77fca69e4d6d7927fd2a2'
OLD_COMMIT = '2c180ce3d4899cabd23d5131b09c57385ad921b7'


def run(root):
    require(os.name == 'nt', 'Native Windows required')
    result = root / 'Evidence/VisualBefore3177'
    result.mkdir(parents=True)
    before = root / 'BeforeCard3177'
    source = before / 'CandidateA'
    shutil.copytree(root / 'CandidateA', source, ignore=shutil.ignore_patterns('bin', 'obj', '__pycache__'))
    theme = source / 'Tower Unite Instrument Autoplayer/GUI/StudioTheme.cs'
    url = ('https://raw.githubusercontent.com/joker1228550/Pianino-Autoplay/' + OLD_COMMIT
           + '/Release3177/Overlay/files/Tower%20Unite%20Instrument%20Autoplayer/GUI/StudioTheme.cs')
    with urllib.request.urlopen(url, timeout=60) as response:
        data = response.read(1000001)
    require(0 < len(data) <= 1000000, 'Unexpected old source size')
    theme.write_bytes(data)
    require(sha(theme) == OLD_THEME, 'Earlier visual source identity differs')
    # Later log-presentation corrections are independent of this visual
    # reproduction. Restore this originally unchanged baseline source too,
    # then require the exact already observed old production executable.
    issue = Path('Tower Unite Instrument Autoplayer/Core/UserFacingIssue3130.cs')
    shutil.copyfile(root / 'Baseline3176' / issue, source / issue)
    project = source / 'Tower Unite Instrument Autoplayer/Tower Unite Instrument Autoplayer.csproj'
    dotnet = shutil.which('dotnet')
    for label, command in (
        ('restore', [dotnet, 'restore', project, '--nologo', '--disable-parallel', '-m:1', '-nr:false']),
        ('build', [dotnet, 'build', project, '-c', 'Release', '--no-restore', '--nologo', '-m:1', '-nr:false',
                   '-p:UseSharedCompilation=false', '-p:Deterministic=true', '-p:ContinuousIntegrationBuild=true',
                   '-p:PathMap=' + str(source) + '=/src'])):
        completed = command_log(command, result / (label + '.log'), cwd=source, timeout=300)
        require(completed['exit_code'] == 0, 'Before-image ' + label + ' failed')
    old_output = project.parent / 'bin/Release/net48'
    require(sha(old_output / APP) == OLD_APP, 'Before-image executable differs from the already reproduced native build')
    runtime = before / 'Runtime'; shutil.copytree(root / 'Runtime', runtime)
    for name in (APP, 'Tower Unite Instrument Autoplayer.pdb'):
        shutil.copyfile(old_output / name, runtime / name)
    files = read(root / 'Evidence/Build/runtime-identity.json')['files']
    for name in files:
        files[name] = sha(runtime / name)
    write_new(before / 'Evidence/Build/runtime-identity.json', {
        'schema': 'pianino-visual-before-runtime3177-v1', 'files': files, 'application_sha256': OLD_APP,
        'test_runner': 'Current corrected test setup, including native failure-frame capture; earlier exact production EXE.'})
    source_files = inventory(source)
    write_new(before / 'Evidence/source-identity.json', {'schema': 'pianino-visual-before-source3177-v1',
        'source_files_sha256': source_files, 'tree_sha256': tree_hash(source_files), 'old_theme_sha256': OLD_THEME})
    shutil.copytree(root / 'Evidence/Windows', before / 'Evidence/Windows')
    gate = run_gate(before, 'before-card-usability', ('--usability3140', '{output}'), 1, gui=True)
    captured = list((before / 'Evidence/Gates/before-card-usability/artifacts').glob('*unsettled-native.png'))
    reproduced = (not gate['passed'] and gate['failures'] == 1 and len(captured) == 1
                  and any('compact continue-card native frame did not settle' in line for line in gate['failure_lines']))
    shutil.copytree(before / 'Evidence/Gates/before-card-usability', result / 'gate')
    report = {'reproduced': reproduced, 'native_windows': True, 'earlier_application_sha256': OLD_APP,
              'earlier_theme_sha256': OLD_THEME, 'earlier_commit': OLD_COMMIT,
              'current_application_sha256': sha(root / 'Runtime' / APP),
              'native_before_frames': {p.name: sha(p) for p in captured},
              'scope': 'Earlier exact product executable with the corrected current test harness; actual desktop frame, no forced resize or scroll during capture. The candidate must pass the same scenario separately.'}
    write_new(result / 'before.json', report)
    require(reproduced, 'The specific earlier visual defect did not reproduce as expected')
    return report
