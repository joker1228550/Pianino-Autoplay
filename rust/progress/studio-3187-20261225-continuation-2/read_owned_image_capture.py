#!/usr/bin/env python3
"""Caller-pinned same-run raw-frame/RSDS readback; imports no T34 harness code.

This checks retained receipts and their raw CDB allocation rows. It does not
re-read process memory, resolve a symbol or establish allocation ownership.
Derived from the retained 1df independent reader; its old proof file remains unchanged.
The separate unchanged resource reader remains authoritative for its gate.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import uuid

PRODUCT = 'd780abf8f0649897f15066525c6dd5f758de0cf0'
EXE = '978f90deeaa5f9cf7d3628696d8f2b6c04d6e58d662d97ff2fe7ad5f849666de'
HEX = r'(?:0x)?[0-9a-fA-F`]+'


def sha(data):
    return hashlib.sha256(data).hexdigest()


def hexint(value):
    return int(value.replace('`', ''), 16)


def checked_file(root, name, maximum):
    path = Path(name)
    assert not path.is_absolute() and '..' not in path.parts
    item = root / path
    assert item.is_file() and not item.is_symlink()
    assert 0 < item.stat().st_size <= maximum
    return item.read_bytes()


def allocation_rows(raw, frame, nonce, pid):
    lines = [re.sub(r'^\s*\d+:[0-9a-fA-F]+>\s*', '', line, count=1).strip()
             for line in raw.decode('latin-1').splitlines()]
    stem = f'PN_HTRACE_{nonce}_{frame["ordinal"]:02d}_{frame["phase"]}'
    assert lines.count(stem + '_BEGIN') == lines.count(stem + '_END') == 1
    start, end = lines.index(stem + '_BEGIN'), lines.index(stem + '_END')
    assert start < end
    body = lines[start + 1:end]
    identities = [line[len(stem + '_PID '):] for line in body if line.startswith(stem + '_PID ')]
    assert len(identities) == 1 and hexint(identities[0]) == pid
    records, types, current, listing = [], {}, None, None
    for line in body:
        traced = re.fullmatch(r'(?:##\s*)?Handle\s*(?:=\s*)?(' + HEX + r')\s*-\s*(OPEN|CLOSE|BAD REFERENCE)\s*:?\s*', line)
        if traced:
            assert listing is None
            current = {'handle': hexint(traced[1]), 'operation': traced[2], 'stack': [], 'context': None}
            records.append(current)
            continue
        context = re.fullmatch(r'Thread ID\s*=\s*(' + HEX + r'),\s*Process ID\s*=\s*(' + HEX + r')', line)
        if context and current is not None:
            assert current['context'] is None
            current['context'] = {'thread_id': hexint(context[1]), 'process_id': hexint(context[2])}
            assert all(0 < v <= 0xffffffff for v in current['context'].values())
            continue
        handle = re.fullmatch(r'Handle\s+(' + HEX + r')', line)
        if handle:
            assert listing is None
            listing, current = hexint(handle[1]), None
            continue
        kind = re.fullmatch(r'Type\s+(.+)', line)
        if kind and listing is not None:
            assert str(listing) not in types
            types[str(listing)], listing = kind[1].strip(), None
            continue
        stack = re.fullmatch(r'(?:##\s*)?((?:0x)?[0-9a-fA-F`]{8,20})(?::|\s+)\s*(.+)', line)
        if stack and current is not None:
            current['stack'].append({'address': hexint(stack[1]), 'text': stack[2]})
    assert listing is None and types == frame['handle_types']
    assert [{k: row[k] for k in ('handle', 'operation', 'stack')} for row in records] == frame['records']
    return [row for row in records if row['operation'] == 'OPEN' and types.get(str(row['handle'])) == 'Event']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--capture', type=Path, required=True)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--proof-commit', required=True, help='Caller-pinned full Git commit, not inferred from capture')
    args = parser.parse_args()
    proof = args.proof_commit
    assert re.fullmatch(r'[0-9a-f]{40}', proof)
    assert subprocess.check_output(['git', '-C', str(args.source), 'cat-file', '-t', proof]).strip() == b'commit'
    result_raw = checked_file(args.capture, 'result.json', 8 * 1024 * 1024)
    result = json.loads(result_raw)
    assert result['schema'] == 'pianino.t34-module-capture.v1' and result['status'] == 'complete'
    assert result['product_commit'] == PRODUCT and result['proof_commit'] == proof
    assert result['strict_gate_unchanged'] is True and result['diagnostic_only'] is True
    assert result['root_cause_proven'] is False and result['full_T34_accepted'] is False
    assert result['build_performed'] is False and result['installation_performed'] is False
    manifest = result['harness_manifest']['files']
    assert len(manifest) == len({row['file'] for row in manifest}) == 26
    for row in manifest:
        data = subprocess.check_output(['git', '-C', str(args.source), 'show', proof + ':' + row['file']])
        assert len(data) == row['bytes'] and sha(data) == row['sha256']
    debugger = args.capture / 'reuse/diagnostic-export/debugger'
    frames_raw = checked_file(debugger, 'frames.json', 8 * 1024 * 1024)
    frames = json.loads(frames_raw)
    assert frames['image_sha256'] == EXE
    index_raw = checked_file(debugger, 'module-identities/index.json', 2 * 1024 * 1024)
    index = json.loads(index_raw)
    assert index['schema'] == 'pianino.t34-module-sidecars.v1' and index['detached'] is True
    assert index['pid'] == frames['pid'] and index['image_sha256'] == EXE and index['nonce'] == frames['nonce']
    assert len(index['entries']) == len(frames['frames']) == 12
    phases, total_bytes, unique = [], 0, {}
    for entry, frame in zip(index['entries'], frames['frames'], strict=True):
        assert entry['phase'] == frame['phase'] and entry['ordinal'] == frame['ordinal']
        assert entry['file'] == f'{frame["ordinal"]:02d}-{frame["phase"]}.json'
        raw = checked_file(debugger, frame['file'], 8 * 1024 * 1024)
        assert len(raw) == frame['bytes'] and sha(raw) == frame['sha256'] == entry['frame_sha256']
        side_raw = checked_file(debugger / 'module-identities', entry['file'], 2 * 1024 * 1024)
        assert len(side_raw) == entry['bytes'] and sha(side_raw) == entry['sha256']
        side = json.loads(side_raw)
        total_bytes += len(side_raw)
        assert side['frame'] == {k: frame[k] for k in ('ordinal', 'phase', 'file', 'bytes', 'sha256')}
        assert side['pid'] == frames['pid'] and side['image_sha256'] == EXE and side['nonce'] == frames['nonce']
        identity = side['identity']
        assert identity['module_list_stable'] is True and identity['origin'] == 'owned-paused-process-memory'
        assert all(identity[k] is False for k in ('symbols_loaded', 'image_files_saved', 'pdb_files_saved', 'memory_dump_saved', 'root_cause_proven', 'full_T34_accepted'))
        modules = identity['modules']
        assert len(modules) == identity['module_count'] and 0 < len(modules) <= 256
        assert all(type(m['base']) is int and type(m['size']) is int and m['base'] > 0 and m['size'] > 0 for m in modules)
        assert all(a['base'] + a['size'] <= b['base'] for a, b in zip(modules, modules[1:]))
        assert all(m['disk_file_sha256'] is None and m['disk_file_correspondence'] == 'not-proven' for m in modules)
        events = []
        for record in allocation_rows(raw, frame, frames['nonce'], frames['pid']):
            mapped = []
            context = record['context']
            owned = context is not None and context['process_id'] == frames['pid']
            if owned:
                for pc in record['stack']:
                    matches = [m for m in modules if m['base'] <= pc['address'] < m['base'] + m['size']]
                    row = {'pc': pc['address'], 'observed_label': pc['text'], 'status': 'unavailable'}
                    if len(matches) == 1:
                        module = matches[0]
                        cv = module.get('codeview', {})
                        row.update(module_path=module['path'], module_base=module['base'], rva=pc['address'] - module['base'])
                        if module['status'] == 'observed' and cv.get('status') == 'rsds':
                            assert cv['guid'] == str(uuid.UUID(cv['guid'])).upper() and uuid.UUID(cv['guid']).int != 0
                            assert type(cv['age']) is int and 1 <= cv['age'] <= 0xffffffff
                            assert re.fullmatch(r'[A-Za-z0-9_.-]+\.pdb', cv['pdb_name']) and '..' not in cv['pdb_name']
                            row.update(status='metadata-bound', pdb={k: cv[k] for k in ('guid', 'age', 'pdb_name')})
                            key = (module['path'], module['base'], cv['guid'], cv['age'], cv['pdb_name'], row['rva'])
                            unique[key] = row
                    mapped.append(row)
            events.append({'handle_slot': record['handle'], 'allocation_context': context,
                           'status': 'metadata-bound' if owned and mapped and all(p['status'] == 'metadata-bound' for p in mapped) else 'unavailable',
                           'stack': mapped, 'ownership_proven': False})
        phases.append({'phase': frame['phase'], 'module_count': len(modules), 'event_records': events})
    assert index['bytes'] == total_bytes
    expected_files = {'index.json'} | {e['file'] for e in index['entries']}
    assert {p.name for p in (debugger / 'module-identities').iterdir()} == expected_files
    settled = next(p for p in phases if p['phase'] == 'settled_50')
    available = bool(settled['event_records']) and all(r['status'] == 'metadata-bound' for r in settled['event_records'])
    summary = {'schema': 'pianino.t34-owned-image-capture-independent-readback.v1',
               'status': 'complete' if available else 'unavailable', 'proof_commit': proof, 'product_commit': PRODUCT,
               'source_files_matched_to_git': 26, 'sidecars': 12, 'sidecar_bytes': total_bytes,
               'result_sha256': sha(result_raw), 'frames_sha256': sha(frames_raw), 'index_sha256': sha(index_raw),
               'phases': phases, 'unique_module_rvas': list(unique.values()),
               'scope': 'Raw owned allocation PIDs and PCs independently compared with the captured metadata receipts.',
               'captured_metadata_reparsed_from_memory': False, 'symbols_resolved': False,
               'allocation_time_module_generation_proven': False, 'root_cause_proven': False,
               'full_T34_accepted': False, 'binaries_executed_in_readback': False}
    args.output.write_text(json.dumps(summary, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'status': summary['status'], 'sidecars': 12, 'settled_event_records': len(settled['event_records']), 'unique_module_rvas': len(unique)}))
    return 0 if available else 2


if __name__ == '__main__':
    raise SystemExit(main())
