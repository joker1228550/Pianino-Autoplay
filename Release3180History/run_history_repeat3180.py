#!/usr/bin/env python3
"""Bounded investigation of the observed intermittent preparation-history failure.

The app, test executable, source and original gate helper stay byte-identical to
native08. Repetition does not establish that the unknown native08 cause is fixed.
Only SafeExport is intended for publication; owned fixture profiles stay private.
"""
import argparse
import datetime
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import stat
import threading
import ctypes
from ctypes import wintypes

HERE = Path(__file__).resolve().parent
CONFIG = json.loads((HERE / 'history-inputs3180.json').read_text(encoding='utf-8'))
APP = 'Tower Unite Instrument Autoplayer.exe'
RUNNER = 'Pianino.RegressionTests.exe'


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    path = Path(path)
    require(path.is_file() and not path.is_symlink(), 'Missing or linked input: ' + str(path))
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    return json.loads(Path(path).read_text(encoding='utf-8-sig'))


def write_new(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open('x', encoding='utf-8', newline='\n') as stream:
        stream.write(json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + '\n')


def inventory(path):
    result = {}
    for item in Path(path).rglob('*'):
        require(not item.is_symlink(), 'Linked checkout input is not accepted')
        if item.is_file():
            result[item.relative_to(path).as_posix()] = sha(item)
    return result


def tree_hash(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(',', ':'), ensure_ascii=False).encode()).hexdigest()


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def git_head(path):
    process = subprocess.run(['git', '-C', str(path), 'rev-parse', 'HEAD'], text=True,
                             capture_output=True, timeout=15)
    require(process.returncode == 0, 'Cannot bind the actual checkout HEAD')
    value = process.stdout.strip()
    require(re.fullmatch('[0-9a-f]{40}', value), 'Invalid checkout commit')
    return value


def context(args):
    require(os.name == 'nt' and sys.platform == 'win32', 'Native Windows execution is required')
    require(CONFIG['repetitions'] == 24 and CONFIG['exact_checks_per_process'] == 142
            and CONFIG['flags'] == ['--playback-ui3175']
            and CONFIG['process_timeout_seconds'] == 90
            and CONFIG['repeat_budget_seconds'] == 900, 'Unexpected repetition contract')
    pinned = args.pinned_checkout.resolve(strict=True)
    workflow = args.workflow_checkout.resolve(strict=True)
    require(pinned != workflow and not pinned.is_relative_to(workflow)
            and not workflow.is_relative_to(pinned), 'Use two separate sibling checkouts')
    require(git_head(pinned) == CONFIG['pinned_candidate_commit'], 'Pinned candidate checkout differs')
    support_commit = git_head(workflow)
    require(support_commit == os.environ.get('GITHUB_SHA'), 'Workflow checkout does not match actual workflow commit')
    require(os.environ.get('GITHUB_REPOSITORY') == CONFIG['repository']
            and os.environ.get('GITHUB_REF') == 'refs/heads/' + CONFIG['branch'], 'Wrong repository or branch')
    run_id, attempt = os.environ.get('GITHUB_RUN_ID', ''), os.environ.get('GITHUB_RUN_ATTEMPT', '')
    require(run_id.isdigit() and attempt.isdigit(), 'Missing actual workflow run binding')
    pinned_inputs = inventory(pinned / 'Release3180')
    require(len(pinned_inputs) == CONFIG['release_input_files']
            and tree_hash(pinned_inputs) == CONFIG['release_inputs_tree_sha256'], 'Pinned Release3180 input closure differs')
    support_inputs = inventory(workflow / 'Release3180')
    require(HERE == workflow / 'Release3180History', 'Execute the reviewed helper from the workflow checkout')
    workflow_file = workflow / '.github/workflows/pianino-history-repeat3180.yml'
    require(sha(workflow_file) == sha(HERE / 'pianino-history-repeat3180.yml'), 'Workflow and reviewed mirror differ')
    root = args.root.resolve()
    require(root == Path(os.environ['RUNNER_TEMP']).resolve() / 'pianino3180-history', 'Unexpected investigation workspace')
    return {'schema': 'pianino-history-input-binding3180-v1', 'workflow_commit': support_commit,
            'workflow_run_id': run_id, 'workflow_run_attempt': attempt,
            'pinned_candidate_commit': CONFIG['pinned_candidate_commit'],
            'original_candidate_run_id': CONFIG['original_candidate_run_id'],
            'candidate_source_tree_sha256': CONFIG['candidate_source_tree_sha256'],
            'release_inputs_tree_sha256': tree_hash(pinned_inputs),
            'release_inputs_files_sha256': pinned_inputs,
            'support_release_inputs_tree_sha256': tree_hash(support_inputs),
            'support_release_inputs_equal_to_pinned': support_inputs == pinned_inputs,
            'history_helper_files_sha256': inventory(HERE),
            'workflow_file_sha256': sha(workflow_file), 'created_utc': utc(),
            'github_sha_environment_overridden': False,
            'scope': 'Supplementary investigation of the unmodified failed native08 test; not release acceptance for any candidate.'}


def validation_module(args):
    folder = args.pinned_checkout.resolve(strict=True) / 'Release3180'
    sys.path.insert(0, str(folder))
    spec = importlib.util.spec_from_file_location('pinned_native_validation3180', folder / 'native_validation3180.py')
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


def source_binding(root, binding):
    source = read(root / 'Evidence/source-identity.json')
    require(source['repository_commit'] == binding['workflow_commit']
            and str(source['run_id']) == binding['workflow_run_id'], 'Common receipt must retain actual support-workflow provenance')
    require(source['candidate_tree_sha256'] == CONFIG['candidate_source_tree_sha256']
            and source['candidate_file_count'] == CONFIG['candidate_source_files']
            and tree_hash(source['source_files_sha256']) == CONFIG['candidate_source_tree_sha256'], 'Candidate source differs from native08')
    require(source['overlay_manifest_sha256'] == CONFIG['overlay_manifest_sha256'], 'Candidate overlay differs from native08')
    return source


def prepare(args):
    binding = context(args)
    root = args.root.resolve()
    require(not root.exists(), 'Use a fresh workspace; do not overwrite a prior attempt')
    validation = validation_module(args)
    try:
        validation.prepare(root, args.pinned_checkout.resolve() / 'Release3180/Overlay')
        source_binding(root, binding)
        binding['prepared'] = True
        binding['source_identity_sha256'] = sha(root / 'Evidence/source-identity.json')
    except Exception as error:
        binding['prepared'] = False
        binding['error_type'] = type(error).__name__
        raise
    finally:
        write_new(root / 'Evidence/history-input-binding.json', binding)


def existing_binding(args):
    actual = context(args)
    binding = read(args.root / 'Evidence/history-input-binding.json')
    require(binding['prepared'] is True, 'Source preparation was incomplete')
    for key in ('workflow_commit', 'workflow_run_id', 'workflow_run_attempt', 'pinned_candidate_commit',
                'release_inputs_tree_sha256', 'history_helper_files_sha256', 'workflow_file_sha256'):
        require(actual[key] == binding[key], 'Investigation binding changed: ' + key)
    source_binding(args.root, binding)
    return binding


def runtime_binding(root):
    runtime = read(root / 'Evidence/Build/runtime-identity.json')
    require(runtime['version'] == '3.18.0.0' and runtime['files'] == CONFIG['runtime_files_sha256'],
            'Rebuilt runtime bytes differ from frozen native08, including app and diagnostic test executable')
    require(inventory(root / 'Runtime') == runtime['files'], 'Actual runtime changed')
    return runtime


def build(args):
    binding = existing_binding(args)
    validation = validation_module(args)
    validation.build(args.root)
    runtime = runtime_binding(args.root)
    write_new(args.root / 'Evidence/history-runtime-binding.json', {
        'schema': 'pianino-history-runtime-binding3180-v1', 'passed': True,
        'workflow_commit': binding['workflow_commit'], 'workflow_run_id': binding['workflow_run_id'],
        'pinned_candidate_commit': binding['pinned_candidate_commit'],
        'original_candidate_run_id': CONFIG['original_candidate_run_id'],
        'original_runtime_identity_sha256': CONFIG['original_runtime_identity_sha256'],
        'source_identity_sha256': sha(args.root / 'Evidence/source-identity.json'),
        'build_identity_sha256': sha(args.root / 'Evidence/Build/build-identity.json'),
        'runtime_identity_sha256': sha(args.root / 'Evidence/Build/runtime-identity.json'),
        'all_runtime_files_identical_to_native08': True, 'files_sha256': runtime['files'],
        'application_sha256': runtime['files'][APP], 'tests_sha256': runtime['files'][RUNNER]})


def probe(args):
    binding = existing_binding(args)
    runtime_binding(args.root)
    validation = validation_module(args)
    _, native = validation.modules(args.root)
    host = native.environment_host(args.root / 'Evidence/Windows/environment.json')
    folder = args.root / 'ObserverProbe'
    folder.mkdir()
    evidence = args.root / 'Evidence/ObserverProbe'
    evidence.mkdir()
    source = HERE / 'NativeNumericGetterProbe3180.cs'
    require(sha(source) == CONFIG['numeric_getter_probe_sha256'], 'Optional probe source changed')
    compiler = Path(os.environ['SystemRoot']) / 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    executable = folder / 'NativeNumericGetterProbe3180.exe'
    record = {'schema': 'pianino-numeric-getter-probe-execution3180-v1', 'status': 'ERROR',
              'workflow_commit': binding['workflow_commit'], 'workflow_run_id': binding['workflow_run_id'],
              'source_sha256': sha(source), 'host': host,
              'scope': 'Separate newly created NumericUpDown only. No Pianino assembly loaded; not a history-cause or product-fix claim.'}
    try:
        record['compiler_sha256'] = sha(compiler)
        compiled = validation.command_log([compiler, '/nologo', '/target:exe', '/platform:x64',
            '/reference:System.Windows.Forms.dll', '/reference:System.Drawing.dll', '/reference:System.Core.dll',
            '/reference:System.Web.Extensions.dll', '/out:' + str(executable), source],
            evidence / 'compile.log', timeout=30)
        record['compile'] = compiled
        require(compiled['exit_code'] == 0 and not compiled['timed_out'], 'Optional probe did not compile')
        record['executable_sha256'] = sha(executable)
        execution = validation.command_log([executable], evidence / 'run.log', cwd=folder, timeout=15)
        record['process'] = execution
        require(not execution['timed_out'], 'Optional probe timed out')
        observed = read(evidence / 'run.log')
        require(observed.get('schema') == 'pianino-numeric-getter-probe3180-v1'
                and observed.get('status') in ('OBSERVED', 'UNAVAILABLE', 'ERROR'), 'Unknown optional probe result')
        record['observation'] = observed
        record['status'] = observed['status']
        require(execution['exit_code'] == {'OBSERVED': 0, 'UNAVAILABLE': 2, 'ERROR': 1}[record['status']], 'Optional probe exit/status mismatch')
    except Exception as error:
        record['status'] = 'ERROR'
        record['error_type'] = type(error).__name__
        record['error'] = str(error)[:2048]
    finally:
        runtime_binding(args.root)
        record['runtime_unchanged'] = True
        write_new(evidence / 'identity.json', record)
    require(record['status'] == 'OBSERVED', 'Optional probe unavailable; history processes remain independently runnable')


def shared_read_owned(path, limit):
    """Read one owned fixture file without preventing atomic replace/delete."""
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    kernel.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                                  wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    kernel.CreateFileW.restype = wintypes.HANDLE
    kernel.GetFileSizeEx.argtypes = [wintypes.HANDLE, ctypes.POINTER(ctypes.c_longlong)]
    kernel.GetFileSizeEx.restype = wintypes.BOOL
    kernel.GetFinalPathNameByHandleW.argtypes = [wintypes.HANDLE, wintypes.LPWSTR, wintypes.DWORD, wintypes.DWORD]
    kernel.GetFinalPathNameByHandleW.restype = wintypes.DWORD
    kernel.ReadFile.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD,
                               ctypes.POINTER(wintypes.DWORD), ctypes.c_void_p]
    kernel.ReadFile.restype = wintypes.BOOL
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel.CloseHandle.restype = wintypes.BOOL
    # GENERIC_READ, SHARE_READ|SHARE_WRITE|SHARE_DELETE, OPEN_EXISTING,
    # FILE_FLAG_OPEN_REPARSE_POINT: do not resolve a replaced link as data.
    handle = kernel.CreateFileW(str(path), 0x80000000, 0x1 | 0x2 | 0x4, None, 3, 0x00200000, None)
    if handle == ctypes.c_void_p(-1).value:
        raise OSError(ctypes.get_last_error(), 'Owned history file was replaced or unavailable')
    try:
        final = ctypes.create_unicode_buffer(32768)
        size = kernel.GetFinalPathNameByHandleW(handle, final, len(final), 0)
        require(0 < size < len(final), 'Cannot bind opened history handle')
        final_name = final.value
        if final_name[:4] == chr(92) * 2 + '?' + chr(92):
            final_name = final_name[4:]
        require(os.path.normcase(final_name) == os.path.normcase(str(path.absolute())), 'Opened history handle escaped its owned path')
        length = ctypes.c_longlong()
        if not kernel.GetFileSizeEx(handle, ctypes.byref(length)):
            raise OSError(ctypes.get_last_error(), 'Cannot read owned history size')
        require(0 < length.value <= limit, 'Owned fixture envelope exceeds bounded size')
        data = ctypes.create_string_buffer(length.value)
        count = wintypes.DWORD()
        if not kernel.ReadFile(handle, data, length.value, ctypes.byref(count), None):
            raise OSError(ctypes.get_last_error(), 'Owned history changed while reading')
        require(count.value == length.value, 'Owned history read was incomplete')
        return data.raw[:count.value]
    finally:
        kernel.CloseHandle(handle)


class HistoryObserver:
    """Disk/stdout observer for one child, confined to its empty TEMP directory."""
    def __init__(self, private_temp, output, log, child_pid, process_started):
        self.private_temp, self.output, self.log = private_temp, output, log
        self.child_pid, self.process_started = child_pid, process_started
        self.stop_event = threading.Event()
        self.thread = threading.Thread(target=self.watch, name='owned-history-observer', daemon=True)
        self.snapshots, self.events, self.markers, self.last = {}, [], [], {}
        self.fixtures, self.errors = set(), {}
        self.total_bytes, self.log_offset, self.log_pending = 0, 0, b''
        self.unexpected_error = None
        self.started_utc = utc()
        self.output.mkdir(parents=True)

    def elapsed(self):
        return round(time.monotonic() - self.process_started, 6)

    def scan_markers(self):
        if not self.log.is_file():
            return
        with self.log.open('rb') as stream:
            stream.seek(self.log_offset)
            new = stream.read(1024 * 1024)
            self.log_offset += len(new)
        lines = (self.log_pending + new).split(b'\n')
        self.log_pending = lines.pop()
        require(len(self.log_pending) < 65536, 'Unexpected unbounded fixture output line')
        for raw in lines:
            line = raw.decode('utf-8-sig', errors='replace').strip()
            if (line.startswith(('PASS ', 'FAIL ')) and re.search(r'\b(?:3175|3178|3179)\b', line)) or line.startswith(('MAIN_PREPARATION_SCALE', 'SUSTAIN_APPLY3179', 'RESULT')):
                require(len(self.markers) < 500, 'Unexpected fixture marker count')
                self.markers.append({'observed_elapsed_seconds': self.elapsed(), 'line': line[:1024]})

    def scan_history(self):
        for fixture in self.private_temp.iterdir():
            if not re.fullmatch(r'pianino-arrangement-ui3175-[0-9a-f]{32}', fixture.name):
                continue
            info = fixture.stat()
            require(stat.S_ISDIR(info.st_mode) and not fixture.is_symlink()
                    and not (getattr(info, 'st_file_attributes', 0) & 0x400), 'Owned fixture cannot be a reparse point')
            self.fixtures.add(fixture.name)
            require(len(self.fixtures) == 1, 'One independent test process must own exactly one main fixture')
            for slot, suffix in (('primary', ''), ('backup', '.bak')):
                path = fixture / 'profile-2/draft' / ('previous-studio.json' + suffix)
                if not path.is_file():
                    continue
                for component in (fixture / 'profile-2', fixture / 'profile-2/draft', path):
                    require(not component.is_symlink() and not (getattr(component.stat(), 'st_file_attributes', 0) & 0x400),
                            'Reparse points are not accepted in owned fixture history')
                try:
                    data = shared_read_owned(path, 2 * 1024 * 1024)
                    digest = hashlib.sha256(data).hexdigest()
                    if self.last.get(slot) == digest:
                        continue
                    envelope = json.loads(data.decode('utf-8-sig'))
                    require(envelope.get('Version') == 1 and isinstance(envelope.get('Snapshot'), str)
                            and hashlib.sha256(envelope['Snapshot'].encode()).hexdigest() == envelope.get('Sha256'),
                            'Owned fixture envelope is incomplete or inconsistent')
                    draft = json.loads(envelope['Snapshot'])
                    require(isinstance(draft.get('Document'), dict) and isinstance(draft['Document'].get('TimedNotes'), list),
                            'Owned fixture envelope is not a studio document')
                    if digest not in self.snapshots:
                        require(len(self.snapshots) < 32 and self.total_bytes + len(data) <= 4 * 1024 * 1024,
                                'Owned fixture snapshots exceed the bounded capture')
                        relative = 'snapshots/' + digest + '.json'
                        target = self.output / relative
                        target.parent.mkdir(parents=True, exist_ok=True)
                        with target.open('xb') as stream:
                            stream.write(data)
                        self.total_bytes += len(data)
                        self.snapshots[digest] = {'file': relative, 'sha256': digest, 'bytes': len(data),
                                                  'envelope_snapshot_sha256': envelope['Sha256']}
                    self.last[slot] = digest
                    self.events.append({'observed_elapsed_seconds': self.elapsed(), 'slot': slot, 'file_sha256': digest,
                                        'last_stdout_marker': self.markers[-1] if self.markers else None})
                except (OSError, json.JSONDecodeError, UnicodeDecodeError) as error:
                    key = type(error).__name__ + ':' + str(getattr(error, 'winerror', None) or getattr(error, 'errno', None))
                    self.errors[key] = self.errors.get(key, 0) + 1

    def watch(self):
        try:
            while not self.stop_event.is_set():
                try:
                    self.scan_markers()
                    self.scan_history()
                except OSError as error:
                    key = type(error).__name__ + ':' + str(getattr(error, 'winerror', None) or getattr(error, 'errno', None))
                    self.errors[key] = self.errors.get(key, 0) + 1
                self.stop_event.wait(.01)
        except Exception as error:
            self.unexpected_error = type(error).__name__ + ': ' + str(error)[:1024]

    def start(self):
        self.thread.start()

    def finish(self):
        self.stop_event.set()
        self.thread.join(timeout=3)
        require(not self.thread.is_alive(), 'Owned disk observer did not retire')
        self.scan_markers()
        record = {'schema': 'pianino-owned-history-observation3180-v1', 'owned_child_pid': self.child_pid,
                  'started_utc': self.started_utc, 'completed_utc': utc(),
                  'temporary_namespace_was_empty_before_child': True,
                  'fixture_prefix': 'pianino-arrangement-ui3175-<32 lowercase hex>',
                  'allowed_slots': ['profile-2/draft/previous-studio.json', 'profile-2/draft/previous-studio.json.bak'],
                  'files_created_by_the_owned_child_only': True, 'fixture_count': len(self.fixtures),
                  'events': self.events, 'stdout_markers': self.markers,
                  'snapshots': list(self.snapshots.values()), 'snapshot_bytes': self.total_bytes,
                  'transient_read_races': self.errors, 'unexpected_error': self.unexpected_error,
                  'ui_or_model_getters_called': False, 'process_memory_read': False,
                  'share_flags': ['READ', 'WRITE', 'DELETE'],
                  'limitation': 'External disk/stdout polling can affect scheduling; it does not normalize or read application UI/model properties. Capture time is observation time, not exact write time.'}
        write_new(self.output / 'observation.json', record)
        return record



def repeat(args):
    binding = existing_binding(args)
    runtime_binding(args.root)
    validation = validation_module(args)
    original_command_log = validation.command_log
    expected_runner = args.root / 'Runtime' / RUNNER
    observation_by_gate = {}
    repeat_started = time.monotonic()

    def bounded_command(command, path, **options):
        require([str(x) for x in command] == [str(expected_runner)] + CONFIG['flags'], 'Unexpected repetition subprocess')
        path = Path(path)
        gate_name = path.parent.name
        require(re.fullmatch(r'history-repeat-\d{2}', gate_name), 'Unexpected gate output path')
        environment = options['env'].copy()
        private_temp = args.root / 'PrivateProfiles' / gate_name / 'owned-temp'
        private_temp.mkdir()
        require(not list(private_temp.iterdir()), 'Owned child TEMP must start empty')
        environment['TEMP'] = environment['TMP'] = str(private_temp)
        remaining = CONFIG['repeat_budget_seconds'] - (time.monotonic() - repeat_started)
        require(remaining > 0, 'Total repetition execution budget exhausted')
        watchdog = min(CONFIG['process_timeout_seconds'], remaining)
        started = time.monotonic()
        path.parent.mkdir(parents=True, exist_ok=True)
        timed_out, cleanup = False, None
        with path.open('x', encoding='utf-8') as stream:
            child = subprocess.Popen([str(x) for x in command], cwd=options['cwd'], env=environment,
                                     stdout=stream, stderr=subprocess.STDOUT,
                                     creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
            observer = HistoryObserver(private_temp, args.root / 'Evidence/HistoryObservations' / gate_name,
                                       path, child.pid, started)
            observer.start()
            try:
                code = child.wait(timeout=watchdog)
            except subprocess.TimeoutExpired:
                timed_out = True
                retired = subprocess.run(['taskkill', '/PID', str(child.pid), '/T', '/F'],
                                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=15)
                cleanup = {'owned_pid': child.pid, 'taskkill_exit': retired.returncode}
                try:
                    code = child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    raise RuntimeError('Owned test process could not be retired; no later fixture may start')
            finally:
                observation_by_gate[gate_name] = observer.finish()
        return {'command': [str(x) for x in command], 'owned_pid': child.pid,
                'exit_code': code, 'timed_out': timed_out, 'cleanup': cleanup,
                'elapsed_seconds': round(time.monotonic() - started, 3), 'watchdog_seconds': round(watchdog, 3), 'log_sha256': sha(path)}

    # External launch/observation adapter only. The native08 test and run_gate
    # result parser stay byte-identical. No application UI/model property is read.
    validation.command_log = bounded_command
    records = []
    failure = None
    try:
        for number in range(1, CONFIG['repetitions'] + 1):
            require(time.monotonic() - repeat_started < CONFIG['repeat_budget_seconds'], 'Total repetition budget exhausted')
            validation.verify_source(args.root / 'CandidateA', source_binding(args.root, binding))
            runtime_binding(args.root)
            name = 'history-repeat-' + str(number).zfill(2)
            gate_dir = args.root / 'Evidence/Gates' / name
            record = {'schema': 'pianino-history-attempt3180-v1', 'attempt': number, 'gate': name,
                      'original_gate': 'focused-preparation-ui', 'flags': CONFIG['flags'],
                      'exact_expected_checks': CONFIG['exact_checks_per_process'],
                      'process_timeout_seconds': CONFIG['process_timeout_seconds'],
                      'started_utc': utc(), 'passed': False}
            write_new(args.root / 'Evidence/Attempts' / (str(number).zfill(2) + '-start.json'), record)
            try:
                result = validation.run_gate(args.root, name, tuple(CONFIG['flags']),
                                             CONFIG['exact_checks_per_process'], gui=True,
                                             required_pngs=tuple(CONFIG['required_pngs']))
                require(result['process']['command'] == [str(expected_runner)] + CONFIG['flags'], 'Gate command changed')
                observation = observation_by_gate.get(name)
                observation_available = observation is not None and observation['unexpected_error'] is None \
                    and observation['fixture_count'] == 1 and bool(observation['snapshots'])
                record.update({'gate_identity_sha256': sha(gate_dir / 'identity.json'),
                               'log_sha256': sha(gate_dir / 'run.log'), 'process': result['process'],
                               'checks': result['checks'], 'failures': result['failures'],
                               'failure_lines': result['failure_lines'], 'external_observation_available': observation_available,
                               'external_observation_sha256': sha(args.root / 'Evidence/HistoryObservations' / name / 'observation.json'),
                               'external_observation': observation,
                               'source_unchanged': result['source_unchanged'], 'runtime_unchanged': result['runtime_unchanged'],
                               'passed': result['passed'] and result['checks'] == CONFIG['exact_checks_per_process']
                                         and observation_available})
            except Exception as error:
                record['error_type'] = type(error).__name__
                record['error'] = str(error)[:2048]
                if (gate_dir / 'run.log').is_file():
                    record['log_sha256'] = sha(gate_dir / 'run.log')
            record['completed_utc'] = utc()
            write_new(args.root / 'Evidence/Attempts' / (str(number).zfill(2) + '.json'), record)
            records.append(record)
            print(json.dumps({'attempt': number, 'passed': record['passed'],
                              'checks': record.get('checks'), 'failures': record.get('failures')}), flush=True)
            if not record['passed']:
                failure = 'Observed failure preserved; later repetitions intentionally not started.'
                break
    except Exception as error:
        failure = type(error).__name__ + ': ' + str(error)[:2048]
    finally:
        validation.command_log = original_command_log
        passed = len(records) == CONFIG['repetitions'] and all(x['passed'] for x in records) and failure is None
        report = {'schema': 'pianino-history-repeat3180-v1', 'passed': passed,
                  'status': 'ALL_24_UNMODIFIED_NATIVE08_REPETITIONS_PASSED_CAUSE_STILL_UNPROVEN' if passed else 'FAILURE_OR_INCOMPLETE_REPETITIONS_PRESERVED',
                  'workflow_commit': binding['workflow_commit'], 'workflow_run_id': binding['workflow_run_id'],
                  'workflow_run_attempt': binding['workflow_run_attempt'],
                  'pinned_candidate_commit': CONFIG['pinned_candidate_commit'],
                  'original_candidate_run_id': CONFIG['original_candidate_run_id'],
                  'candidate_source_tree_sha256': CONFIG['candidate_source_tree_sha256'],
                  'runtime_identity_sha256': sha(args.root / 'Evidence/Build/runtime-identity.json'),
                  'application_sha256': CONFIG['runtime_files_sha256'][APP], 'tests_sha256': CONFIG['runtime_files_sha256'][RUNNER],
                  'requested_processes': CONFIG['repetitions'], 'attempted_processes': len(records),
                  'passed_processes': sum(x['passed'] for x in records),
                  'checks': sum(x.get('checks', 0) for x in records), 'records': records,
                  'elapsed_seconds': round(time.monotonic() - repeat_started, 3), 'failure': failure,
                  'launch_adapter': 'Owned per-child TEMP and external disk/stdout observer; existing600s watchdog narrowed to90s. Source/runtime/test bytes unchanged.',
                  'numeric_getter_probe_identity_sha256': sha(args.root / 'Evidence/ObserverProbe/identity.json')
                      if (args.root / 'Evidence/ObserverProbe/identity.json').is_file() else None,
                  'scope_limits': CONFIG['scope_limits'], 'release_ready': False,
                  'unknown_native08_cause_fixed_claimed': False, 'stable_channel_modified': False}
        write_new(args.root / 'Evidence/history-repeat-report.json', report)
    require(passed, 'Repetition failed or incomplete; preserved attempts must be reviewed')


def export(args):
    root = args.root.resolve()
    require(root == Path(os.environ['RUNNER_TEMP']).resolve() / 'pianino3180-history', 'Unexpected investigation workspace')
    target = root / 'SafeExport'
    require(not target.exists(), 'Preserve previous exported evidence')
    target.mkdir(parents=True)
    evidence = root / 'Evidence'
    selected = []
    for pattern in ('source-identity.json', 'history-*-binding.json', 'history-repeat-report.json',
                    'download-*.log', 'Build/*.json', 'Build/*.log', 'Windows/*.json', 'Windows/windows-desktop.png',
                    'Attempts/*.json', 'Gates/history-repeat-??/identity.json', 'Gates/history-repeat-??/run.log',
                    'HistoryObservations/history-repeat-??/observation.json', 'ObserverProbe/*.json', 'ObserverProbe/*.log'):
        selected.extend(evidence.glob(pattern))
    # Failed-run screenshots only. Passing-run identities retain their original
    # image hashes, but this diagnostic export makes no visual-review claim.
    for start_path in (evidence / 'Attempts').glob('??-start.json'):
        started = read(start_path)
        require(re.fullmatch(r'history-repeat-\d{2}', started['gate']), 'Unexpected attempted gate in export')
        completion = start_path.with_name(start_path.name.replace('-start', ''))
        attempt = read(completion) if completion.is_file() else started
        if not attempt['passed']:
            selected.extend((evidence / 'Gates' / started['gate'] / 'artifacts').glob('*.png'))
            selected.extend((evidence / 'HistoryObservations' / started['gate'] / 'snapshots').glob('*.json'))
    exported, total = {}, 0
    for path in sorted(set(selected)):
        require(path.is_file() and not path.is_symlink() and path.resolve().is_relative_to(evidence.resolve()), 'Unexpected export path')
        data = path.read_bytes()
        require(len(data) <= 8 * 1024 * 1024, 'Evidence file exceeds the export bound')
        total += len(data)
        require(total <= 64 * 1024 * 1024, 'Diagnostic export exceeds its total bound')
        relative = path.relative_to(evidence).as_posix()
        if path.suffix == '.png':
            require(data.startswith(b'\x89PNG\r\n\x1a\n'), 'Invalid evidence PNG')
        destination = target / 'Evidence' / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        with destination.open('xb') as stream:
            stream.write(data)
        exported['Evidence/' + relative] = hashlib.sha256(data).hexdigest()
    require(exported, 'No bounded investigation evidence is available')
    write_new(target / 'export-identity.json', {'schema': 'pianino-history-export3180-v1',
              'files_sha256': exported, 'files': len(exported), 'bytes': total,
              'private_profiles_exported': False, 'source_or_runtime_exported': False,
              'passing_run_screenshots_exported': False, 'passing_run_raw_history_envelopes_exported': False,
              'failed_run_owned_history_envelopes_exported': True, 'visual_acceptance_claimed': False,
              'created_utc': utc()})
    print(json.dumps({'exported_files': len(exported), 'bytes': total}), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('stage', choices=('prepare', 'build', 'probe', 'repeat', 'export'))
    parser.add_argument('--root', type=Path, required=True)
    parser.add_argument('--pinned-checkout', type=Path, required=True)
    parser.add_argument('--workflow-checkout', type=Path, required=True)
    args = parser.parse_args()
    args.root = args.root.resolve()
    {'prepare': prepare, 'build': build, 'probe': probe, 'repeat': repeat, 'export': export}[args.stage](args)


if __name__ == '__main__':
    main()
