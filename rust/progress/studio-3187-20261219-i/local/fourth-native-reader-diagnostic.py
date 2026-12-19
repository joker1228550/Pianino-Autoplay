"""Read-only regression of the failed fourth native artifact; never acceptance."""
import ast
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from types import ModuleType

WORK = Path(__file__).resolve().parent.parent
REPO = WORK/'Pianino-Autoplay'
ARTIFACT = WORK/'i4-native'
ROOT = ARTIFACT/'window/catalog-transfer'
COMMIT = 'ef4bb52aff0e5ea9441c6d6eb7117bb0f3b1c903'
READER = 'rust/baseline/tools/catalog_transfer_receipt.py'
OUTPUT = WORK/'i-local/fourth-native-reader-diagnostic.json'
sys.path.insert(0, str(REPO/'rust/baseline/tools'))
import catalog_transfer_receipt as reader


def descriptor(path, relative):
    raw = path.read_bytes()
    return dict(file=relative, bytes=len(raw), sha256=sha256(raw).hexdigest())


def inventory():
    return [descriptor(path, path.relative_to(ARTIFACT).as_posix())
        for path in sorted(ROOT.rglob('*')) if path.is_file()]


def main():
    before = inventory()
    raw = (ROOT/'check.json').read_bytes()
    report = reader.parse_json(raw)
    assert report['schema'] == reader.SCHEMA and report['commit'] == COMMIT
    assert report['passed'] is False, 'original failed receipt must remain failed'
    assert report['failure']['error'] == 'ValueError: transfer native UIA pattern binding'
    assert [row['file'] for row in report['source_files']] == list(reader.SOURCE_FILES)
    current_changes = []
    for row in report['source_files']:
        pinned = subprocess.check_output(['git', 'show', COMMIT+':'+row['file']], cwd=REPO)
        assert row['sha256'] == sha256(pinned).hexdigest()
        if (REPO/row['file']).read_bytes() != pinned:
            current_changes.append(row['file'])
    assert set(current_changes) <= {READER, 'rust/baseline/tools/catalog_transfer_tests.py'}
    main_raw = (ARTIFACT/'window/window-check.json').read_bytes()
    main_receipt = reader.parse_json(main_raw)
    assert sha256(main_raw).hexdigest() == report['main_window_sha256']
    assert main_receipt['passed'] is True and main_receipt['closed_cleanly'] is True
    assert all(main_receipt[key] == report[key] for key in ('commit','exe_sha256','bank_sha256','midi_sha256'))

    processes = report['processes']
    assert [p['label'] for p in processes] == list(reader.PROCESS_LABELS)
    assert len({p['pid'] for p in processes}) == 4
    assert all(type(p['pid']) is int and p['pid'] > 0 and type(p['hwnd']) is int and p['hwnd'] > 0 for p in processes)
    assert report['clean_exits'] == 4 and report['client_exit'] == 0
    assert report['process_exits'] == [dict(label=p['label'],pid=p['pid'],code=0) for p in processes]
    owners = {p['label']:p for p in processes}
    observations = report['observations']
    assert [row['step'] for row in observations] == list(reader.STEPS)
    rows = {row['step']:row for row in observations}
    previous = -1
    for row in observations:
        step = row['step']
        label = ('midi' if step.startswith('midi_') else 'invalid_restart' if step == 'invalid_restart'
            else 'valid_restart' if step in ('valid_restart','invalid_saved') else 'ordinary')
        owner = owners[label]
        assert row['process'] == label and row['pid'] == owner['pid'] and row['hwnd'] == owner['hwnd']
        assert type(row['ms']) is int and previous <= row['ms'] < 240000
        previous = row['ms']
        reader.integer_map(row['values'], reader.PRACTICE, step)
        reader.integer_map(row['catalog'], reader.CATALOG_KEYS, step+' catalog')
        assert row['owner_enabled'] is True
        if step in reader.PREVIEWS:
            reader.panel_state(row, owner)
        else:
            assert row['panel'] is None
    assert [p['label'] for p in report['timing_panels']] == ['prepare_rules','stale_rules_edit']
    timing = {p['label']:p for p in report['timing_panels']}
    for panel in timing.values():
        assert type(panel['hwnd']) is int and panel['hwnd'] > 0
        assert panel['pid'] == owners['ordinary']['pid'] and panel['owner_hwnd'] == owners['ordinary']['hwnd']
        assert panel['class'] == 'Pianino.Neon.Legacy.Timing' and panel['client'] == [680,590]
        assert panel['dpi'] == 96 and panel['visible'] is True and panel['owner_enabled'] is False
    projects = reader.verify_files(ROOT, report['files'])
    reader.verify_states(rows, projects, report['midi_sha256'])

    # Reproduce the released reader's failure directly, without editing passed
    # or substituting any original receipt/transcript bytes.
    old_source = subprocess.check_output(['git','show',COMMIT+':'+READER],cwd=REPO)
    original = ModuleType('fourth_native_original_reader')
    original.__file__ = str(REPO/READER)
    exec(compile(old_source, original.__file__, 'exec'), original.__dict__)
    try:
        original.verify_transcript(ROOT, report, rows, owners, timing)
    except ValueError as error:
        original_failure = str(error)
    else:
        raise AssertionError('original reader failure was not reproduced')
    assert original_failure == 'transfer native UIA pattern binding'

    # The public verifier calls these exact subfunctions after its provenance
    # and acceptance gates. No patched report is passed to the public verifier.
    reader.verify_transcript(ROOT, report, rows, owners, timing)
    reader.verify_captures(ROOT, rows, report['captures'])
    old_ast = ast.parse(old_source)
    old_verify = next(n for n in old_ast.body if isinstance(n,ast.FunctionDef) and n.name=='verify')
    start = next(i for i,n in enumerate(old_verify.body) if isinstance(n,ast.Assign)
        and any(isinstance(t,ast.Name) and t.id=='captures' for t in n.targets))
    original_guards = old_verify.body[start+1:-1]
    new_ast = ast.parse((REPO/READER).read_bytes())
    new_guards = next(n.body for n in new_ast.body if isinstance(n,ast.FunctionDef) and n.name=='verify_captures')
    assert [ast.dump(n) for n in original_guards] == [ast.dump(n) for n in new_guards], 'PNG gates changed during extraction'

    replies = [reader.parse_json(line) for line in reader.checked(ROOT, report['transcript']).splitlines()]
    nodes = []
    for command in report['commands']:
        if command['request'].get('op') != 'node' or command['request'].get('id') not in ('1303','1305'):
            continue
        node = replies[command['ordinal']]['result']
        step = command['label'].rsplit('_',1)[0]
        ident = command['request']['id']
        nodes.append(dict(label=command['label'],ordinal=command['ordinal'],
            uia={key:node[key] for key in ('automation_id','framework','control_type','patterns','process_id','bounds','runtime_id','name')},
            native_child_hwnd=rows[step]['panel']['child_hwnds'][ident],
            native_child_text=rows[step]['panel']['labels'][ident],
            uia_value_fields_present=any(key in node for key in ('value','value_readonly'))))
    assert len(nodes) == 14 and inventory() == before, 'original artifact was changed'
    result = dict(schema='pianino.studio3187.block-i-failed-native-reader-diagnostic.v1',
        source_commit=COMMIT, source_run_id=50524906859, workflow_conclusion='failure',
        diagnostic_only=True, native_acceptance=False, production_acceptance=False, release_accepted=False,
        original_receipt_passed=report['passed'], original_failure=report['failure']['error'],
        reproduced_original_error=original_failure, corrected_reader_subchecks_passed=True,
        source_files=len(report['source_files']), current_reader_changes=current_changes,
        observations=len(observations), commands=len(report['commands']), native_actions=len(report['native_actions']),
        clean_exits=report['clean_exits'], retained_files=len(report['files']), saved_projects=len(projects),
        captures=len(report['captures']), native_uia_node_replies=nodes,
        checked_gates=['parent receipt identity','Git-bound original source manifest','four process exits',
            'observation identity/types/clock','native panel and timing dialog ownership',
            'all exact retained bytes and independent PNPROJ07/LRT1/PNTR decoding',
            'all editor/catalog/panel states','complete exact raw UIA transcript',
            'Document Scroll/Text and Button Invoke identity/PID/geometry',
            'opaque runtime ID validity/uniqueness','exact Win32 candidate text',
            'explicit legacy entry','actual MIDI catalog anchors and unavailable transfer',
            'all native action identities','all PNG provenance/dimensions/bytes/nonblank/uniqueness'],
        png_guard_extraction_ast_identical=True, artifact_bytes_unchanged=True,
        limitations=['No public verify/packaging acceptance; original failed receipt is untouched.',
            'No PE execution or CI dispatch; EXE digest retained from bound main receipt, not recomputed from an absent EXE.',
            'No UIA GetText or IsReadOnly call was made; exact text comes from owned Win32 GetWindowText.',
            'Only 1303 and 1305 have UIA node replies; the other six controls have Win32 observations and recorded actions.',
            'Runtime IDs are opaque; no HWND semantics inferred from their numeric components.'],
        reader=descriptor(REPO/READER,READER),
        original_reader_sha256=sha256(old_source).hexdigest(), retained_input_files=before)
    OUTPUT.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps({key:result[key] for key in ('source_commit','workflow_conclusion','diagnostic_only','native_acceptance',
        'corrected_reader_subchecks_passed','observations','commands','retained_files','saved_projects','captures','artifact_bytes_unchanged')},ensure_ascii=False))


if __name__ == '__main__':
    main()
