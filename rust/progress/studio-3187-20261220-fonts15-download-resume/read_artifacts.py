"""Selectively read existing artifact ZIPs; do not run a PE or extract big payloads."""
from pathlib import Path, PurePosixPath
import argparse
import hashlib
import json
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parent
REPO = None
ARTIFACTS = None
COMMIT = '2de13d0edc3c20beffd75c981e30698bd74fbaa2'
sys.path.insert(0, str(ROOT / 'source/.github/scripts'))
import rust_setup_download_receipt as download
import rust_setup_resume_receipt as resume
setup, common, contract = download.setup, download.common, download.contract
exact, require, digest = common.exact, common.require, common.digest


def write(path, raw):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(raw)


def json_write(path, value):
    write(path, (json.dumps(value, ensure_ascii=False, indent=2) + '\n').encode())


def source_objects(names):
    raw = subprocess.check_output(['git', 'cat-file', '--batch'], cwd=REPO,
        input=''.join(COMMIT + ':' + name + '\n' for name in names).encode())
    result, cursor = {}, 0
    for name in names:
        end = raw.index(b'\n', cursor)
        fields = raw[cursor:end].split()
        require(len(fields) == 3 and fields[1] == b'blob', 'Exact source object missing')
        size = int(fields[2]); cursor = end + 1
        result[name] = (fields[0].decode(), raw[cursor:cursor + size]); cursor += size + 1
    exact(cursor, len(raw), 'Source stream bound')
    return result


def references(value):
    if isinstance(value, dict):
        if {'file', 'bytes', 'sha256'} <= value.keys():
            yield value
        for child in value.values():
            yield from references(child)
    elif isinstance(value, list):
        for child in value:
            yield from references(child)


def read_kind(kind, proof, objects):
    folder, archive_path = ROOT / kind, ARTIFACTS / (kind + '-2de13d0.zip')
    meta = json.loads((folder / 'api-provenance.json').read_text())
    artifact = meta['artifacts'][0]
    run = meta['run']
    exact((run['head_sha'], run['run_attempt'], run['status'], run['conclusion']),
          (COMMIT, 1, 'completed', 'success'), 'Exact completed source run')
    require(len(meta['jobs']) == 2 and all(j['status'] == 'completed' and j['conclusion'] == 'success'
            for j in meta['jobs']), 'Both native and Linux jobs must succeed')
    hasher = hashlib.sha256()
    with archive_path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b''): hasher.update(chunk)
    exact((archive_path.stat().st_size, 'sha256:' + hasher.hexdigest()),
          (artifact['size_in_bytes'], artifact['digest']), 'Whole artifact bytes')
    dest = folder / 'retained'
    with zipfile.ZipFile(archive_path) as archive:
        members = archive.infolist()
        require(0 < len(members) < 1000, 'Bounded artifact inventory')
        exact(len({r.filename for r in members}), len(members), 'Duplicate artifact member')

        def read(name, limit=1 << 20):
            path = PurePosixPath(name)
            require(not path.is_absolute() and '..' not in path.parts and '\\' not in name, 'Safe selected path')
            entry = archive.getinfo('proof/' + name)
            require(not entry.is_dir() and 0 <= entry.file_size <= limit, 'Selected member bound')
            return archive.read(entry)

        def referenced(row, retain=True):
            require(type(row['bytes']) is int and 0 <= row['bytes'] <= 128 << 20, 'Bounded referenced file')
            name = row['file']
            path = PurePosixPath(name)
            require(not path.is_absolute() and '..' not in path.parts and '\\' not in name, 'Safe reference')
            entry = archive.getinfo('proof/' + name)
            exact(entry.file_size, row['bytes'], 'Reference length ' + name)
            h = hashlib.sha256()
            with archive.open(entry) as stream:
                for chunk in iter(lambda: stream.read(1 << 20), b''): h.update(chunk)
            exact(h.hexdigest(), row['sha256'], 'Reference bytes ' + name)
            if retain and entry.file_size <= 512 << 10 and not name.startswith('source/') \
                    and path.suffix.lower() not in ('.exe', '.dll', '.ttf', '.zip'):
                write(dest / name, archive.read(entry))

        receipt_name = 'rust-setup-' + kind + '-native.json'
        raw = read(receipt_name)
        value = common.parse_json(raw)
        proof.flags(value)
        exact(value['setup_commit'], COMMIT, 'Actual receipt source')
        write(dest / receipt_name, raw)
        bindings = {}
        for row in references(value):
            if row['file'] in bindings:
                exact((row['bytes'], row['sha256']), bindings[row['file']], 'Repeated reference differs')
            else:
                referenced(row)
                bindings[row['file']] = (row['bytes'], row['sha256'])
        exact([r['path'] for r in value['source_manifest']], list(proof.SOURCE_FILES), 'Exact source closure')
        source_rows = []
        for row in value['source_manifest']:
            exact(row['file'], 'source/' + row['path'], 'Frozen source path')
            oid, source = objects[row['path']]
            exact(read(row['file'], 16 << 20), source, 'Frozen git bytes ' + row['path'])
            source_rows.append(dict(path=row['path'], git_object=oid, bytes=len(source), sha256=digest(source)))
        json_write(folder / 'source-closure-readback.json', source_rows)
        for entry in members:
            name = entry.filename.removeprefix('proof/')
            if name.startswith('fixtures/') and not name.endswith('.zip'):
                write(dest / name, read(name))
        info = common.parse_json(read('fixtures/fixture.json'))
        proof.artifact(common.parse_json(read('fixtures/artifact.json')))
        exact(info['upstream'], proof.UPSTREAM, 'Original Setup artifact identity')
        pins_document = common.parse_json(read('fixtures/pins.json'))
        exact(pins_document, dict(schema='pianino.rust-setup.inputs.v1', slots=proof.PINS), 'Exact original AB pins')
        prior = read('fixtures/upstream-proof.json')
        exact((len(prior), digest(prior)), (proof.PRIOR_PROOF['bytes'], proof.PRIOR_PROOF['sha256']), 'Original Setup proof')
        setup.flags(common.parse_json(prior))
        packages = {slot: contract.inspect_portable(read('fixtures/portable-' + slot + '.zip', contract.MAX_ZIP),
            pin['portable_sha256'], pin['commit']) for slot, pin in proof.PINS.items()}
        signed = setup.signatures(dest / 'fixtures/signatures', pins_document, packages, proof.UPSTREAM['commit'])
        exact(signed['public']['sha256'], proof.FIXTURE_ANCHOR, 'Unchanged original signing key')
        target = packages['B']
        exact((target.schema, len(target.files)), (contract.CURRENT_SCHEMA, 15), 'Actual fonts15 B')
        exact(target.inventory_sha256, common.inventory(target.files, target.schema), 'Independent PNFILES3 inventory')
        payloads = value['retained']['files']
        exact([r['path'] for r in payloads], sorted(common.payload_order(target.files, target.schema)), 'All fifteen retained payloads')
        for row in payloads:
            exact(read(row['file'], 128 << 20), target.files[row['path']], 'Retained original payload ' + row['path'])
        expected_profile = common.fixture_files()
        label = 'download-B' if kind == 'download' else 'resume-E'
        exact([r['stage'] for r in value['profile_inventories']], ['initial', label, 'final'], 'Three actual profile stages')
        for row in value['profile_inventories']:
            exact({r['path']: read(r['file']) for r in row['files']}, expected_profile, 'Exact protected profile')
        profile_inventory = {name: dict(bytes=len(data), sha256=digest(data)) for name, data in expected_profile.items()}
        outcomes = {row['case']: row for row in value['outcomes']}
        exact(list(outcomes), list(proof.CASES), 'Complete actual native cases')
        for row in outcomes.values():
            exact(row['profile_before'], profile_inventory, 'Profile before case')
            exact(row['profile_after'], profile_inventory, 'Profile after case')
            exact(row['stage_after'], [], 'Owned stage cleared')
        requests = common.parse_json(read(value['http_log']['file']))
        if kind == 'download':
            grouped = proof.requests(requests, packages, signed, dest, value['fixture_port'])
            ui = {row['label']: row for row in value['ui']}
            for name in ('cancel', 'deadline'):
                row = outcomes[name]
                proof.worker_evidence(row['worker'], name, row['elapsed_ms'], read(ui[name]['body']['file']).decode())
        else:
            grouped = proof.requests(requests, outcomes, packages, signed, dest, value['fixture_port'])
            for row in outcomes.values():
                for name in ('first_worker', 'second_worker'):
                    if name in row: proof.worker(row[name])
            exact([r['operation'] for r in outcomes['owner']['owner_guard']], ['write-open', 'replace', 'delete'], 'Actual file guards')
            require(all(r['denied'] is True and r['winerror'] in (5, 32, 33)
                        for r in outcomes['owner']['owner_guard']), 'File guard denial')
        for row in value['outcomes']: exact(row['requests'], len(grouped[row['case']]), 'Observed request count')
        exact(len(value['trials']), 1, 'One actual launched B')
        trial = value['trials'][0]
        exact((trial['label'], trial['slot'], trial['mode'], trial['terminal']), (label, 'B', 'first', 'Accepted'), 'Actual target route')
        exact((trial['child_exit_code'], trial['helper_exit_code']), (0, 0), 'Actual application/helper exit')
        exact(trial['image_sha256'], digest(target.files['Pianino_Studio.exe']), 'Actual launched image')
        states, raw_states = {}, {}
        exact([r['stage'] for r in value['states']], [label + '-' + s for s in ('waiting', 'ready', 'finished')], 'Three exact durable states')
        for row in value['states']:
            files = {r['path']: read(r['file']) for r in row['files']}
            states[row['stage']] = setup.replay(files, proof.PINS, packages); raw_states[row['stage']] = files
        waiting, ready, finished = [states[label + '-' + s] for s in ('waiting', 'ready', 'finished')]
        exact((waiting['active'], ready['active'], finished['active'], finished['events'], finished['floor']),
              (None, None, 'B', [('Initialize', 'B')], 17), 'Ready and actual close before initialization')
        require('launch.pending' not in raw_states[label + '-finished'], 'Actual journal cleared')
        attempt = waiting['trials']['B'][-1]
        frame = read(trial['ready']['file'])
        common.ready_frame(frame, target.sha256, trial['pid'], attempt[2])
        exact(ready['trials']['B'][-1][1:], (trial['pid'], attempt[2], 'Ready'), 'Same live Ready identity')
        expected_log = [f"PNSETUP-COMMAND1 first {trial['helper_pid']}",
            f"VERIFIED 17 {target.source_commit} {target.sha256}", f"STARTED {trial['pid']}",
            frame.decode().rstrip('\n'), 'ACCEPTED', 'EXIT 0']
        exact(read(trial['log']['file']).decode().splitlines(), expected_log, 'Actual command and PNREADY transcript')
        require(len(value['wizard_captures']) == 2, 'Two actual native PNGs')
        for row in value['wizard_captures']:
            image = read(row['file'])
            result = setup.native_png(image, row['width'], row['height'])
            exact({k: row[k] for k in result}, result, 'Independent actual PNG raster')
        windows = json.loads((folder / 'windows-results.json').read_text())
        linux = json.loads((folder / 'linux-results.json').read_text())
        windows_result = [r for r in windows if r.get('setup_commit') == COMMIT][-1]
        linux_result = [r for r in linux if r.get('setup_commit') == COMMIT][-1]
        exact(windows_result, linux_result, 'Actual Windows and independent Linux reader agree')
        exact(linux_result['actual_http_requests'], len(requests), 'CI HTTP count matches raw log')
        report = dict(schema='pianino.fonts15-acquisition.selective-readback.v1', kind=kind,
            setup_commit=COMMIT, run_id=run['id'], run_attempt=1, all_jobs_success=True,
            artifact=dict(id=artifact['id'], bytes=artifact['size_in_bytes'], sha256=hasher.hexdigest(), whole_zip_verified=True),
            referenced_files_verified=len(bindings), source_files_verified=len(source_rows),
            pins=pins_document, original_signatures_verified=True, signature_anchor=signed['public']['sha256'],
            package=dict(target.binding(), file_count=15, inventory_header=contract.inventory_header(target.schema),
                font_asset_count=len([n for n in target.files if n.startswith('fonts/')]),
                payloads=[dict(path=r['path'], bytes=r['bytes'], sha256=r['sha256']) for r in payloads]),
            native_cases=len(outcomes), actual_http_requests=len(requests),
            profile_files=len(expected_profile), profile_stages=3, profile_exact_byte_checks=len(expected_profile)*3,
            trial=trial, final_active='B', final_sequence=17, journal_cleared=True,
            pngs=[{k: row[k] for k in ('file','bytes','sha256','label','pid','width','height')} for row in value['wizard_captures']],
            linux_ci_reader=linux_result, full_ci_reader_rerun_locally=False,
            new_native_execution=False, publisher_signature_verified=False,
            production_download_channel=False, full_owner_handoff=False, release_accepted=False)
        json_write(folder / 'independent-readback.json', report)
        return {k:report[k] for k in ('kind','run_id','referenced_files_verified','source_files_verified',
            'native_cases','actual_http_requests','profile_files','profile_stages','profile_exact_byte_checks','journal_cleared')}


def main():
    global REPO, ARTIFACTS
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', required=True, type=Path,
                        help='Git checkout containing the exact 2de13d0 source objects')
    parser.add_argument('--artifacts', required=True, type=Path,
                        help='Directory containing the two original outer artifact ZIPs')
    args = parser.parse_args()
    REPO, ARTIFACTS = args.repo.resolve(), args.artifacts.resolve()
    require(REPO.is_dir() and ARTIFACTS.is_dir(), 'Explicit existing input directories')
    names = tuple(dict.fromkeys((*download.SOURCE_FILES, *resume.SOURCE_FILES)))
    objects = source_objects(names)
    for kind, proof in (('download', download), ('resume', resume)):
        print(json.dumps(read_kind(kind, proof, objects), ensure_ascii=False), flush=True)


if __name__ == '__main__':
    main()
