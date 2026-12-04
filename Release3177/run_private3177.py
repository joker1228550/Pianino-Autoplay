"""Run managed private-fixture checks locally; never upload private data to CI."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def run(args):
    runtime, source, private, output, mono = (p.resolve(strict=True) for p in
        (args.runtime, args.source, args.private_root, args.output.parent, args.mono_prefix))
    output = output / args.output.name
    if output.exists():
        raise ValueError('Use a new private evidence directory')
    output.mkdir()
    before = {p.relative_to(private).as_posix(): sha(p) for p in private.rglob('*') if p.is_file()}
    environment = os.environ.copy()
    environment.update(LD_LIBRARY_PATH=str(mono / 'usr/lib'), MONO_CFG_DIR=str(mono / 'etc'),
                       MONO_GAC_PREFIX=str(mono / 'usr'), PIANINO_OFFLINE_METADATA='1')
    for key, child in {'PIANINO_PROFILE_ROOT': 'root', 'PIANINO_SETTINGS_PROFILE': 'settings',
                       'PIANINO_PLAYLIST_PROFILE': 'playlist', 'PIANINO_BROWSER_PROFILE': 'browser',
                       'PIANINO_LOGS_PROFILE': 'logs', 'PIANINO_LEGACY_SONGS': 'empty-legacy'}.items():
        folder = output / 'profiles' / child
        folder.mkdir(parents=True)
        environment[key] = str(folder)
    launcher = [str(mono / 'usr/bin/mono-sgen'), '--config', str(mono / 'etc/mono/config')]
    compiler = launcher + [str(mono / 'usr/lib/mono/4.5/mcs.exe')]
    input_song = private / 'current-song.json'
    raw = input_song.read_text(encoding='utf-8-sig')
    corpus = output / 'corpus-input'; corpus.mkdir()
    song = corpus / 'saved-song.autoplay'
    song.write_text('Version: ' + json.loads(raw)['Format'] + '\n' + raw, encoding='utf-8')
    here = Path(__file__).resolve().parent
    steps = []

    def command(name, argv):
        with (output / (name + '.log')).open('w', encoding='utf-8') as log:
            process = subprocess.run([str(x) for x in argv], env=environment,
                                     stdout=log, stderr=subprocess.STDOUT, timeout=180)
        steps.append({'name': name, 'exit_code': process.returncode})
        if process.returncode:
            raise RuntimeError(name + ' failed; see private log')

    for helper in ('PrivateRecordingProbe3177', 'PrivateArrangementProbe3177'):
        probe = output / helper
        shutil.copytree(runtime, probe)
        # Only the test entry point uses Mono configuration. The production
        # application bytes and its Windows configuration remain unchanged.
        config = probe / 'Pianino.RegressionTests.exe.config'
        if config.exists():
            config.rename(probe / 'Pianino.RegressionTests.Windows.config')
        runner = probe / 'Pianino.RegressionTests.exe'
        command('compile-' + helper, compiler + [
            '-r:System.Web.Extensions', '-r:System.Drawing', '-r:System.Windows.Forms',
            '-r:System.IO.Compression', '-r:System.IO.Compression.FileSystem',
            '-r:' + str(probe / 'Tower Unite Instrument Autoplayer.exe'), '-r:' + str(probe / 'WindowsInput.dll'),
            '-out:' + str(runner), here / (helper + '.cs'), source / 'Tests/KeyboardCorpusRunner.cs'])
        if helper == 'PrivateRecordingProbe3177':
            command('corpus', launcher + [runner, 'corpus', corpus, output / 'corpus'])
            command('audio', launcher + [runner, 'audio', private / 'recordings', output / 'audio'])
        else:
            command('arrangement', launcher + [runner, song, output / 'arrangement'])
    after = {p.relative_to(private).as_posix(): sha(p) for p in private.rglob('*') if p.is_file()}
    if before != after:
        raise ValueError('Private source inventory changed')
    report = {'passed': True, 'native_windows': False, 'mono': True, 'application_sha256': sha(runtime / 'Tower Unite Instrument Autoplayer.exe'),
              'private_source_inventory_preserved': True, 'private_source_files': len(before),
              'song_diagnostic_sha256': sha(input_song), 'format_header_added_to_owned_copy_only': True,
              'steps': steps,
              'corpus': json.loads((output / 'corpus/keyboard_batch_report.json').read_text())['summary'],
              'arrangement': json.loads((output / 'arrangement/summary.json').read_text()),
              'audio': json.loads((output / 'audio/summary.json').read_text()),
              'fresh_inference': False, 'new_live_game_audio': False}
    (output / 'managed-private-summary.json').write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({'passed': True, 'application_sha256': report['application_sha256'],
                      'source_files_preserved': len(before), 'output': str(output)}))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('runtime', 'source', 'private-root', 'output', 'mono-prefix'):
        parser.add_argument('--' + name, type=Path, required=True)
    run(parser.parse_args())
