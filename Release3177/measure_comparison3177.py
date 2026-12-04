"""Same-machine before/after measurements using immutable baseline and candidate binaries."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from native_validation3177 import APP, RUNNER, SOLUTION, command_log, modules, read
from prepare_overlay3177 import sha, require, write_new


def run(root):
    require(os.name == 'nt', 'Native Windows required')
    evidence = root / 'Evidence/Comparison3177'
    evidence.mkdir(parents=True)
    common, _ = modules(root)
    from run_gate3170 import prepare_core_corpus
    interaction_corpus = prepare_core_corpus(root / 'playlist.zip', root / 'ComparisonCorpus')
    source = root / 'Baseline3176'
    dotnet = shutil.which('dotnet')
    for label, command in (
        ('restore', [dotnet, 'restore', SOLUTION, '--nologo', '--disable-parallel', '-m:1', '-nr:false']),
        ('build', [dotnet, 'build', SOLUTION, '-c', 'Release', '--no-restore', '--nologo', '-m:1', '-nr:false',
                   '-p:UseSharedCompilation=false', '-p:Deterministic=true', '-p:ContinuousIntegrationBuild=true',
                   '-p:PathMap=' + str(source) + '=/src'])):
        result = command_log(command, evidence / ('baseline-' + label + '.log'), cwd=source, timeout=360)
        require(result['exit_code'] == 0, 'Baseline ' + label + ' failed')
    baseline_outputs = common.output_inventories(source)
    baseline_files = common.frozen_files(baseline_outputs)
    baseline = root / 'ComparisonRuntime/baseline'
    baseline.mkdir(parents=True)
    for name in baseline_files:
        original = source / ('Updater' if name.startswith('Pianino.Updater.') else 'Tests') / 'bin/Release/net48' / name
        target = baseline / name; target.parent.mkdir(parents=True, exist_ok=True); shutil.copyfile(original, target)
    require(sha(baseline / APP) == 'a11a03aa4a6ea306da7592d63e98f95d497dc9db951ed0c4f832076434559697',
            'Rebuilt baseline is not the previously released EXE')
    candidate = root / 'ComparisonRuntime/candidate'; candidate.mkdir(parents=True)
    for name, digest in read(root / 'Evidence/Build/runtime-identity.json')['files'].items():
        require(sha(root / 'Runtime' / name) == digest, 'Candidate runtime changed')
        target = candidate / name; target.parent.mkdir(parents=True, exist_ok=True); shutil.copyfile(root / 'Runtime' / name, target)

    here = Path(__file__).resolve().parent
    csc = Path(os.environ['WINDIR']) / 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    tools = root / 'ComparisonTools'; tools.mkdir()
    helper = tools / 'MeasureBaseline3177.exe'
    result = command_log([csc, '/nologo', '/codepage:65001', '/target:exe', '/reference:System.Web.Extensions.dll', '/out:' + str(helper),
                          here / 'MeasureBaseline3177.cs'], evidence / 'compile.log', timeout=60)
    require(result['exit_code'] == 0, 'Measurement helper compilation failed')
    shutil.copyfile(candidate / (APP + '.config'), str(helper) + '.config')
    summary = {'same_machine': True, 'baseline_sha256': sha(baseline / APP), 'candidate_sha256': sha(candidate / APP)}
    for name, runtime in (('baseline', baseline), ('candidate', candidate)):
        for mode in ('playlist', 'startup'):
            output = evidence / name / mode
            measured = command_log([helper, mode, runtime, output], evidence / (name + '-' + mode + '.log'), timeout=600)
            require(measured['exit_code'] == 0, name + ' ' + mode + ' measurement failed')
            summary[name + '_' + mode] = read(output / (mode + '.json'))
        profile = root / 'PrivateProfiles' / ('interaction-' + name)
        environment = os.environ.copy()
        for key, child in {'PIANINO_PROFILE_ROOT':'root', 'PIANINO_SETTINGS_PROFILE':'settings', 'PIANINO_PLAYLIST_PROFILE':'playlist',
                           'PIANINO_BROWSER_PROFILE':'browser', 'PIANINO_LOGS_PROFILE':'logs', 'PIANINO_LEGACY_SONGS':'empty-legacy'}.items():
            folder = profile / child; folder.mkdir(parents=True); environment[key] = str(folder)
        updates = profile / 'settings/updates'; updates.mkdir()
        (updates / 'channel.json').write_text('{"SchemaVersion":1,"Mode":2,"ChannelOrigin":"official"}\n')
        environment['PIANINO_OFFLINE_METADATA'] = '1'
        output = evidence / name / 'interaction'
        measured = command_log([runtime / RUNNER, '--studio-interaction', output, interaction_corpus['directory'], '10'], evidence / (name + '-interaction.log'),
                               env=environment, cwd=runtime, timeout=300)
        require(measured['exit_code'] == 0, name + ' interaction measurement failed')
        summary[name + '_interaction_report'] = str(output / 'studio-interaction.json')

        # Demonstrate the cancellation interleaving against the old and new exact app.
        probe = root / 'CancellationProbe' / name; shutil.copytree(runtime, probe)
        stub = probe / 'Entry.cs'
        stub.write_text('using System; class Entry { static int Main() { int failures=0; '
                        'RecognitionCancellation3177RegressionTests.Run((ok,message)=>{ Console.WriteLine((ok?"PASS ":"FAIL ")+message); if(!ok) failures++; }); '
                        'return failures==0?0:1; } }')
        result = command_log([csc, '/nologo', '/codepage:65001', '/target:exe', '/reference:' + str(probe / APP), '/out:' + str(probe / RUNNER),
                              stub, root / 'CandidateA/Tests/RecognitionCancellation3177RegressionTests.cs'],
                             evidence / (name + '-cancellation-compile.log'), timeout=60)
        require(result['exit_code'] == 0, 'Cancellation probe compilation failed')
        result = command_log([probe / RUNNER], evidence / (name + '-cancellation.log'), cwd=probe, timeout=30)
        require(result['exit_code'] == (1 if name == 'baseline' else 0), 'Cancellation regression did not reproduce/fix as expected')
        summary[name + '_cancellation_exit_code'] = result['exit_code']
    require(summary['baseline_playlist']['actual_index_write_calls'] == 400
            and summary['candidate_playlist']['actual_index_write_calls'] == 0, 'Unexpected no-op persistence counts')
    summary['passed'] = True
    write_new(evidence / 'comparison.json', summary)

    # Reuse the already verified full runtime in its owned profile. No user data is sent to CI.
    growth = root / 'GrowthProbe'; shutil.copytree(candidate, growth)
    result = command_log([csc, '/nologo', '/codepage:65001', '/target:exe', '/reference:System.Web.Extensions.dll', '/reference:' + str(growth / APP),
                          '/out:' + str(growth / RUNNER), here / 'MeasureRecognitionGrowth3177.cs'],
                         evidence / 'growth-compile.log', timeout=60)
    require(result['exit_code'] == 0, 'Recognition growth probe compilation failed')
    result = command_log([growth / RUNNER, root / 'PrivateProfiles/compact-dettato3175',
                          root / 'Evidence/Integrations/dettato-runtime3175/synthetic-piano.wav', evidence / 'growth'],
                         evidence / 'growth.log', cwd=growth, timeout=1800)
    require(result['exit_code'] == 0, 'Production recognition growth or preservation failed')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, required=True)
    run(parser.parse_args().root.resolve())
