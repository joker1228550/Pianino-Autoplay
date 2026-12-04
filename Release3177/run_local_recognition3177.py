"""Compare unchanged full production workers on an immutable private recording locally."""
import argparse
import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import time


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def inventory(root):
    return {p.relative_to(root).as_posix(): sha(p) for p in root.rglob('*')
            if p.is_file() and '__pycache__' not in p.parts}


def run(args):
    private = args.private_root.resolve(strict=True)
    recording = args.recording.resolve(strict=True)
    assert recording.is_relative_to(private)
    assert not args.output.exists()
    args.output.mkdir(parents=True)
    before = inventory(private)
    workers = {name: (source / 'SongRecognitionWorker').resolve(strict=True)
               for name, source in [('baseline', args.baseline), ('candidate', args.candidate)]}
    sources = {name: inventory(source) for name, source in workers.items()}
    assert sources['baseline'] == sources['candidate'], 'Worker code or model definitions changed'
    ffmpeg = Path(shutil.which('ffmpeg')).resolve(strict=True)
    results = {}
    for name, worker in workers.items():
        output = args.output.resolve() / name
        output.mkdir()
        request = {'schemaVersion': 1, 'inputPath': str(recording),
                   'outputMidiPath': str(output / 'recognized.mid'),
                   'outputStudioMidiPath': str(output / 'studio.mid'),
                   'resultJsonPath': str(output / 'recognition.json'),
                   'modelPath': str(args.models.resolve(strict=True)), 'ffmpegPath': str(ffmpeg),
                   'options': {'threads': 2}}
        request_path = output / 'request.json'
        request_path.write_text(json.dumps(request) + '\n')
        environment = os.environ.copy()
        environment.update(PYTHONDONTWRITEBYTECODE='1', HF_HUB_OFFLINE='1', HF_DATASETS_OFFLINE='1',
                           TRANSFORMERS_OFFLINE='1', OMP_NUM_THREADS='2', MKL_NUM_THREADS='2')
        for variable in ('TMPDIR', 'XDG_CACHE_HOME', 'TORCH_HOME', 'HF_HOME', 'MPLCONFIGDIR', 'NUMBA_CACHE_DIR'):
            owned = output / 'worker-environment' / variable.lower()
            owned.mkdir(parents=True)
            environment[variable] = str(owned)
        started = time.monotonic()
        with (output / 'run.log').open('w', encoding='utf-8') as log:
            process = subprocess.run([sys.executable, worker / 'dettato_worker.py', '--request', request_path],
                                     env=environment, stdout=log, stderr=subprocess.STDOUT, timeout=1200)
        assert process.returncode == 0, name + ' worker failed; inspect the private log'
        result = json.loads((output / 'recognition.json').read_text(encoding='utf-8-sig'))
        assert result['status'] == 'completed' and result['noteCount'] > 0
        projection = output / 'studio.mid'
        assert projection.is_file() == bool(result['usesPianoProjection'])
        results[name] = {'seconds': time.monotonic() - started, 'note_count': result['noteCount'],
                         'midi_sha256': sha(output / 'recognized.mid'), 'studio_midi_sha256': sha(projection) if projection.is_file() else None,
                         'recognition_json_sha256': sha(output / 'recognition.json'),
                         'result': result}
    after = inventory(private)
    assert before == after, 'A protected input changed'
    equal = (results['baseline']['midi_sha256'] == results['candidate']['midi_sha256']
             and results['baseline']['studio_midi_sha256'] == results['candidate']['studio_midi_sha256'])
    report = {'passed': equal, 'fresh_inference': True, 'native_windows': False, 'platform': platform.platform(),
              'python': platform.python_version(), 'torch': importlib.metadata.version('torch'),
              'dettato': importlib.metadata.version('dettato'), 'ffmpeg_sha256': sha(ffmpeg),
              'same_worker_source': True, 'worker_source_files': sources['candidate'], 'results': results,
              'midi_and_optional_projection_identical': equal, 'protected_input_files': len(before),
              'private_inputs_unchanged': True, 'recording_sha256': sha(recording),
              'new_live_game_audio': False,
              'scope': 'Independent local Linux execution of both full production workers with all four locked models, same historical private recording and two CPU threads. It does not measure Windows UI, new live game sound, or correctness against a human-annotated note reference.'}
    (args.output / 'comparison.json').write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({k: report[k] for k in ('passed', 'fresh_inference', 'midi_and_optional_projection_identical',
                                          'protected_input_files', 'private_inputs_unchanged')}))
    assert equal, 'Fresh recognition outputs differ'


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('baseline', 'candidate', 'private-root', 'recording', 'models', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    run(parser.parse_args())
