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
paths_file = evidence / 'paths.json'
install_seconds = command([helper, root / 'PrivateProfiles/compact-dettato3175',
    root / 'CandidateA/SongRecognitionWorker', paths_file], 'install.log', 1000)
paths = json.loads(paths_file.read_text())
component = Path(paths['Directory']) / 'Lib/site-packages/torch'
assert not list((component / 'lib').glob('*.lib')), 'Link-time archives were unexpectedly installed'
assert (component / 'lib/torch_cpu.dll').is_file(), 'Runtime DLL was removed'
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
    'omitted_link_archives': 18, 'install_seconds': install_seconds, 'inference_seconds': inference_seconds,
    'ui_responsiveness': ui_report['phases'], 'host_process_to_ready_seconds': process_to_ready_seconds,
    'note_count': result['noteCount'], 'model_stages': result['modelStages'], 'backend': result['backend'],
    'fixture_sha256': hashlib.sha256(fixture.read_bytes()).hexdigest(),
    'limit': 'Synthetic fixture proves native import and full inference; it is not a live Majestic run or a complete quality benchmark.'}
(evidence / 'identity.json').write_text(json.dumps(receipt, indent=2))
print(json.dumps(receipt))
