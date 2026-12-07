"""Prepared native gate. Installs only in a new disposable Actions profile."""
import argparse
import array
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import time
import wave
import urllib.request
import zipfile

parser = argparse.ArgumentParser()
parser.add_argument('--root', type=Path, required=True)
args = parser.parse_args()
if os.name != 'nt':
    raise SystemExit('Native Windows required; a Linux run cannot satisfy this gate.')
root = args.root.resolve()
evidence = root / 'Evidence/Integrations/dettato-runtime3175'
evidence.mkdir(parents=True, exist_ok=False)
runtime = root / 'Runtime'
helper = runtime / 'InstallDettatoRuntime3175.exe'
csc = Path(os.environ['WINDIR']) / 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'


def command(argv, log, timeout):
    with (evidence / log).open('w', encoding='utf-8') as stream:
        started = time.monotonic()
        subprocess.run([str(x) for x in argv], stdout=stream, stderr=subprocess.STDOUT, timeout=timeout, check=True)
    return time.monotonic() - started


command([csc, '/nologo', '/target:exe', '/reference:System.Web.Extensions.dll', '/out:' + str(helper),
    Path(__file__).with_name('InstallDettatoRuntime3175.cs')], 'compile.log', 60)
# The reflected production runtime uses extended-length Windows paths. Run the
# helper under the same .NET 4.8 and modern path settings as the application.
shutil.copyfile(runtime / 'Tower Unite Instrument Autoplayer.exe.config', str(helper) + '.config')
profile = root / 'PrivateProfiles/compact-dettato3175'
paths_file = evidence / 'paths.json'
install_seconds = command([helper, profile / 'workspace/song-recognition',
    root / 'CandidateA/SongRecognitionWorker', paths_file], 'install.log', 1000)
paths = json.loads(paths_file.read_text())
component = Path(paths['Directory']) / 'Lib/site-packages/torch'
assert not list((component / 'lib').glob('*.lib')), 'Link-time archives were unexpectedly installed'
assert (component / 'lib/torch_cpu.dll').is_file(), 'Runtime DLL was removed'
# Recreate the exact older installed footprint, then invoke the production
# maintenance implementation before importing any model. Every retained file
# (including all four models and all DLL/PYD files) is checked byte for byte.
runtime_directory = Path(paths['Directory'])
def inventory(folder):
    return {p.relative_to(folder).as_posix(): hashlib.file_digest(p.open('rb'), 'sha256').hexdigest()
            for p in folder.rglob('*') if p.is_file()}
retained_before = inventory(runtime_directory)
manifest = json.loads((root / 'CandidateA/SongRecognitionWorker/advanced-runtime.lock.json').read_text())
pin = next(p for p in manifest['packages'] if p['id'] == 'torch-2.5.1-cpu')
wheel = evidence / 'pinned-torch.whl'
with urllib.request.urlopen(pin['url'], timeout=90) as response, wheel.open('wb') as output:
    shutil.copyfileobj(response, output)
assert wheel.stat().st_size == pin['bytes']
with wheel.open('rb') as stream:
    assert hashlib.file_digest(stream, 'sha256').hexdigest() == pin['sha256']
restored = {}
with zipfile.ZipFile(wheel) as archive:
    for member in archive.infolist():
        if member.filename.startswith('torch/lib/') and member.filename.endswith('.lib'):
            data = archive.read(member)
            destination = runtime_directory / 'Lib/site-packages' / member.filename
            assert not destination.exists()
            destination.write_bytes(data)
            restored[member.filename] = len(data)
assert len(restored) == 18 and sum(restored.values()) == 803227378
cleanup_helper = runtime / 'CleanupRuntime3176.exe'
command([csc, '/nologo', '/target:exe', '/reference:System.Web.Extensions.dll', '/out:' + str(cleanup_helper),
    Path(__file__).with_name('CleanupRuntime3176.cs')], 'cleanup-compile.log', 60)
shutil.copyfile(runtime / 'Tower Unite Instrument Autoplayer.exe.config', str(cleanup_helper) + '.config')
cleanup_seconds = command([cleanup_helper, profile, evidence / 'cleanup3176.json'], 'cleanup.log', 180)
cleanup = json.loads((evidence / 'cleanup3176.json').read_text())
assert cleanup['Files'] == 18 and cleanup['Bytes'] == 803227378 and cleanup['Skipped'] == cleanup['InUse'] == 0
assert inventory(runtime_directory) == retained_before, 'Installed compaction changed a retained file'
command([cleanup_helper, profile, evidence / 'cleanup-repeat3176.json'], 'cleanup-repeat.log', 180)
repeat = json.loads((evidence / 'cleanup-repeat3176.json').read_text())
assert repeat['Files'] == repeat['Bytes'] == 0
assert inventory(runtime_directory) == retained_before
(evidence / 'installed-cleanup3176.json').write_text(json.dumps({
    'passed': True, 'native_windows': True, 'existing_full_footprint_recreated': True,
    'production_cleanup_used': True, 'files_removed': cleanup['Files'], 'bytes_freed': cleanup['Bytes'],
    'retained_file_count': len(retained_before), 'retained_files_byte_identical': True,
    'idempotent': True, 'seconds': cleanup_seconds,
    'retained_inventory_sha256': hashlib.sha256(json.dumps(retained_before, sort_keys=True).encode()).hexdigest()
}, indent=2))
wheel.unlink()
worker = root / 'CandidateA/SongRecognitionWorker/dettato_worker.py'
command([paths['Python'], worker, '--probe', '--model', paths['Model'], '--ffmpeg', paths['Ffmpeg']], 'probe.log', 180)

fixture = evidence / 'synthetic-piano.wav'
rate, seconds = 44100, 8
pcm = [0.0] * (rate * seconds)
for index, pitch in enumerate((60, 64, 67, 72, 69, 65, 62, 67, 71, 74, 67, 60)):
    onset = int((.5 + .52 * index) * rate)
    frequency = 440 * 2 ** ((pitch - 69) / 12)
    for frame in range(int(.48 * rate)):
        t = frame / rate
        sample = sum(math.sin(2 * math.pi * frequency * harmonic * t) / harmonic ** 1.6 for harmonic in range(1, 7))
        pcm[onset + frame] += .18 * min(1.0, t / .008) * math.exp(-5 * t) * sample
with wave.open(str(fixture), 'wb') as output:
    output.setparams((1, 2, rate, 0, 'NONE', 'not compressed'))
    output.writeframes(array.array('h', (round(max(-1, min(1, value)) * 32767) for value in pcm)).tobytes())
request = {'schemaVersion': 1, 'inputPath': str(fixture), 'outputMidiPath': str(evidence / 'recognized.mid'),
    'outputStudioMidiPath': str(evidence / 'studio.mid'), 'resultJsonPath': str(evidence / 'recognition.json'),
    'modelPath': paths['Model'], 'ffmpegPath': paths['Ffmpeg'], 'options': {'threads': 2}}
request_path = evidence / 'request.json'
request_path.write_text(json.dumps(request))
ui_helper = runtime / 'MeasureUiResponsiveness3175.exe'
command([csc, '/nologo', '/target:exe', '/reference:System.Web.Extensions.dll',
    '/reference:System.Windows.Forms.dll', '/reference:System.Drawing.dll', '/out:' + str(ui_helper),
    Path(__file__).with_name('MeasureUiResponsiveness3175.cs')], 'ui-compile.log', 60)
shutil.copyfile(runtime / 'Tower Unite Instrument Autoplayer.exe.config', str(ui_helper) + '.config')
ui_output = evidence / 'ui-response'
analysis_marker, stop_marker = evidence / 'analysis.started', evidence / 'ui.stop'
with (evidence / 'ui-response.log').open('w', encoding='utf-8') as stream:
    launched = time.monotonic()
    ui_process = subprocess.Popen([str(ui_helper), str(ui_output),
        str(root / 'PrivateProfiles/analysis-responsiveness3175'), str(analysis_marker), str(stop_marker)],
        stdout=stream, stderr=subprocess.STDOUT)
    try:
        deadline = launched + 45
        while not (ui_output / 'ready.json').is_file():
            if ui_process.poll() is not None or time.monotonic() > deadline:
                raise RuntimeError('Owned application UI did not become ready; inspect ui-response.log')
            time.sleep(.05)
        process_to_ready_seconds = time.monotonic() - launched
        time.sleep(2)
        analysis_marker.write_text('The production Dettato worker starts now.\n')
        inference_seconds = command([paths['Python'], worker, '--request', request_path], 'inference.log', 420)
    finally:
        stop_marker.write_text('Close only the owned isolated measurement window.\n')
        try:
            ui_exit = ui_process.wait(timeout=30)
        except subprocess.TimeoutExpired:
            subprocess.run(['taskkill', '/PID', str(ui_process.pid), '/T', '/F'], check=True, timeout=15,
                stdout=stream, stderr=subprocess.STDOUT)
            raise RuntimeError('Owned application UI did not close normally')
ui_report = json.loads((ui_output / 'responsiveness.json').read_text(encoding='utf-8-sig'))
assert ui_exit == 0 and ui_report['passed'] is True
ui_report['host_process_to_ready_seconds'] = process_to_ready_seconds
(evidence / 'ui-responsiveness.json').write_text(json.dumps(ui_report, indent=2))
result = json.loads((evidence / 'recognition.json').read_text(encoding='utf-8-sig'))
assert result['status'] == 'completed' and result['noteCount'] > 0
assert result['modelStages'] == ['transcriber', 'evidence', 'grouper', 'drums']
assert result['backend']['dettatoVersion'] == '2.0.1' and result['backend']['device'] == 'CPU'
receipt = {'native_windows': True, 'passed': True, 'isolated_fresh_runtime': True,
    'component_bytes': sum(p.stat().st_size for p in component.rglob('*') if p.is_file()),
    'omitted_link_archives': 18, 'installed_cleanup_verified': True, 'installed_bytes_freed': 803227378, 'install_seconds': install_seconds, 'inference_seconds': inference_seconds,
    'ui_responsiveness': ui_report['phases'], 'host_process_to_ready_seconds': process_to_ready_seconds,
    'note_count': result['noteCount'], 'model_stages': result['modelStages'], 'backend': result['backend'],
    'fixture_sha256': hashlib.sha256(fixture.read_bytes()).hexdigest(),
    'limit': 'Synthetic fixture proves native import and full inference; it is not a live Majestic run or a complete quality benchmark.'}
(evidence / 'identity.json').write_text(json.dumps(receipt, indent=2))
print(json.dumps(receipt))

