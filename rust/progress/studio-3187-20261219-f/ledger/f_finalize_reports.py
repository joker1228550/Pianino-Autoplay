"""Bind the completed block F artifacts and actual visual reviews; never execute PE."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess

BASE = Path('/workspace/scratch/faf6ca846472')
REPO = BASE / 'Pianino-Autoplay'
PROGRESS = REPO / 'rust/progress'
DEST = PROGRESS / 'studio-3187-20261219-f'
APP = '68a1af1e2d9355ea6c19e3118acf8fdf899534a6'
BEFORE = '949499affad48dd0f4787e3f62496692baf347ea'


def read(path):
    return json.loads(path.read_bytes())


def sha(data):
    return hashlib.sha256(data).hexdigest()


def record(path, name=None):
    data = path.read_bytes()
    return dict(file=name or path.name, bytes=len(data), sha256=sha(data))


def write(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n')


def git(args):
    return subprocess.check_output(['git', *args], cwd=REPO).decode().strip()


def preserve(source, target=None):
    src = BASE / source
    dst = DEST / (target or source)
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)
    assert dst.read_bytes() == src.read_bytes()
    return record(dst, 'studio-3187-20261219-f/' + dst.relative_to(DEST).as_posix())


def artifact(api_name, inventory_name, target):
    api = read(BASE / api_name)
    inventory = read(BASE / inventory_name)
    assert inventory['api_matched'] is True
    assert inventory['archive']['bytes'] == api['size_in_bytes']
    assert 'sha256:' + inventory['archive']['sha256'] == api['digest']
    return dict(id=api['id'], name=api['name'], bytes=api['size_in_bytes'],
        sha256=inventory['archive']['sha256'], run_id=api['workflow_run']['id'],
        head_sha=api['workflow_run']['head_sha'], api_matched=True,
        extracted_files=len(inventory['members']), zip_crc_and_safe_paths=True,
        api=preserve(api_name, target + '-artifact-api.json'),
        inventory=preserve(inventory_name, target + '-inventory.json'))


def statuses(text):
    pairs = re.findall(r'^\| (T\d{2}) \| [^|]+ \| ([^|]+) \|', text, re.M)
    assert len(pairs) == len(dict(pairs)) == 43
    return {key: value.strip() for key, value in pairs}


def frame_name(row):
    return Path(row.get('file', row.get('filename', row.get('path', '')))).name


def was_viewed(row):
    return (row.get('actual_viewed') is True or row.get('personally_viewed') is True
        or row.get('root_reviewed') is True or row.get('root_view_image_inspected') is True
        or row.get('viewed_via') == 'tools.view_image')


def verify_visual_report(report, source_commit, run_id, artifact_id):
    assert report['source_commit'] == source_commit, 'visual review source mismatch'
    assert report['run_id'] == run_id, 'visual review run mismatch'
    reported_artifact = report.get('artifact_id', report.get('artifact', {}).get('id'))
    assert reported_artifact == artifact_id, 'visual review artifact mismatch'
    assert report['visual_review_complete'] is True, 'visual review incomplete'
    pass_keys = ('passed_for_stated_scope', 'visual_layout_passed', 'visual_layout_pass', 'readback_passed')
    outcomes = [report[key] for key in pass_keys if key in report]
    assert outcomes and all(value is True for value in outcomes), 'visual review did not pass'
    blocker_keys = ('blocking_visual_defects', 'concrete_visual_blockers', 'blockers')
    blockers = [report[key] for key in blocker_keys if key in report]
    if 'blocking_visual_defect_seen' in report:
        assert report['blocking_visual_defect_seen'] is False, 'blocking visual defect reported'
    else:
        assert blockers, 'explicit blocker disposition missing'
    assert all(value == [] for value in blockers), 'blocking visual defects remain'
    for frame in report['frames']:
        for key in blocker_keys:
            if key in frame:
                assert frame[key] == [], 'frame has a blocking visual defect'
        for key in ('visible_overlap_seen', 'visible_text_clipping_seen', 'visible_layout_defect_found'):
            if key in frame:
                assert frame[key] is False, 'frame has a visible layout defect'


def bind_frames(mechanical, artifact_root, root_report, independent_reports, source_commit, run_id, artifact_id):
    root = read(BASE / root_report)
    independent = [read(BASE / p) for p in independent_reports]
    for report in [root, *independent]:
        verify_visual_report(report, source_commit, run_id, artifact_id)
    roots = root['frames']
    other = [row for report in independent for row in report['frames']]
    expected = {frame_name(row) for row in mechanical}
    assert len(expected) == len(mechanical)
    assert {frame_name(row) for row in roots} == expected
    assert {frame_name(row) for row in other} == expected and len(other) == len(expected)
    bound = []
    for item in mechanical:
        name = frame_name(item)
        data = (BASE / artifact_root / item['file']).read_bytes()
        assert len(data) == item['bytes'] and sha(data) == item['sha256']
        r = next(row for row in roots if frame_name(row) == name)
        i = next(row for row in other if frame_name(row) == name)
        for row in (r, i):
            assert row['sha256'] == sha(data) and row['bytes'] == len(data)
            assert (row['width'], row['height']) == (item['width'], item['height'])
            assert was_viewed(row), name + ' was not actually viewed'
        preserve(artifact_root + '/' + item['file'], name)
        bound.append(dict(item, root_reviewed=True, independently_reviewed=True,
            published_file='studio-3187-20261219-f/' + name))
    return bound


def main(setup_commit):
    app = read(BASE / 'f-68a1-application-readback.json')
    setup = read(BASE / 'f-release-setup-root-readback.json')
    other_setup = read(BASE / 'f-release-setup-independent-readback.json')
    ci = read(BASE / 'f-68a1-ci-rust.json')
    numeric = read(BASE / 'f-68a1-ci-numeric-readback.json')
    runs = read(BASE / 'f-final-actions-api.json')
    assert app['passed'] and setup['passed'] and ci['passed'] and numeric['passed']
    assert app['source_commit'] == ci['source_commit'] == numeric['source_commit'] == APP
    assert setup['setup_commit'] == setup_commit and setup == other_setup
    assert app['portable']['checked_internal_sha256'] == 7
    assert app['portable']['rebuilt_identical_members'] == 8
    assert len(app['captures']) == 10 and len(setup['captures']) == 8
    for key, commit in [('rust', APP), ('native', APP), ('setup', setup_commit)]:
        assert runs[key]['head_sha'] == commit and runs[key]['conclusion'] == 'success'
        assert runs[key]['run_attempt'] == 1
    assert setup['application_pins']['B'] == dict(commit=APP,
        portable_sha256=app['portable']['sha256'], run_id=runs['native']['id'], run_attempt=1, sequence=8)
    crates_tree = git(['rev-parse', APP + ':rust/crates'])
    assert crates_tree == git(['rev-parse', setup_commit + ':rust/crates'])
    assert crates_tree == '23f72b90217210b4c39e62107b5d33647cbc6c31'
    matrix = statuses((PROGRESS / 'ACCEPTANCE_RU.md').read_text())
    assert matrix == statuses(git(['show', BEFORE + ':rust/progress/ACCEPTANCE_RU.md']))
    assert list(matrix.values()).count('Снят') == 1
    assert not any(value in ('Принят', 'Завершён', 'Полностью принят') for value in matrix.values())
    assert not DEST.exists(), 'Do not overwrite an existing finalized ledger'
    shutil.copytree(BASE / 'f-evidence-staging', DEST)
    native_artifact = artifact('f-68a1-native-metadata.json', 'f-68a1-native-inventory.json', 'native')
    setup_proof = artifact('f-release-setup-proof-metadata.json', 'f-release-setup-proof-inventory.json', 'setup-proof')
    setup_kit = artifact('f-release-setup-kit-metadata.json', 'f-release-setup-kit-inventory.json', 'setup-kit')
    assert native_artifact['run_id'] == runs['native']['id'] and native_artifact['head_sha'] == APP
    assert setup_proof['run_id'] == setup_kit['run_id'] == runs['setup']['id']
    assert setup_proof['head_sha'] == setup_kit['head_sha'] == setup_commit
    copies = {
        'f-68a1-application-readback.json': 'application-mechanical-readback.json',
        'f-release-setup-root-readback.json': 'setup-mechanical-readback.json',
        'f-release-setup-independent-readback.json': 'setup-independent-mechanical-readback.json',
        'f-app-root-visual.json': 'app-root-visual.json',
        'f-app-search-independent-visual.json': 'search-independent-visual.json',
        'f-app-text-independent-readback.json': 'text-independent-readback.json',
        'f-setup-root-visual.json': 'setup-root-visual.json',
        'f-release-setup-independent-visual.json': 'setup-independent-visual.json',
        'f-68a1-ci-rust.json': 'rust-ci.json',
        'f-68a1-root-ci-recount.json': 'root-ci-recount.json',
        'f-68a1-ci-numeric-readback.json': 'numeric-review.json',
        'f-68a1-ci-versions.json': 'versions-diagnostic.json',
        'f-final-actions-api.json': 'final-actions-api.json',
        'f-final-setup-pin-binding.json': 'setup-pin-binding.json',
        'f-setup-publication.json': 'setup-publication.json',
        'f-fix6-publication.json': 'application-publication.json',
        'f-68a1-native-jobs.json': 'native-jobs-api.json',
        'f-68a1-native-readback.json': 'native-ci-readback.json',
        'f-68a1-native.log': 'native.log',
        'f-68a1-ci-format.log': 'rust-format.log',
        'f-68a1-ci-windows.log': 'rust-windows.log',
        'f-68a1-ci-linux.log': 'rust-linux.log',
        'f-68a1-ci-numeric-review.log': 'rust-numeric.log',
        'f-release-setup-ci.json': 'setup-ci.json',
        'f-release-setup-jobs.json': 'setup-jobs-api.json',
        'f-release-setup-windows.log': 'setup-windows.log',
        'f-release-setup-linux.log': 'setup-linux.log',
        'f-68a1-native/window/settings-search/check.json': 'settings-search-receipt.json',
        'f-68a1-native/window/accessibility-text/check.json': 'accessibility-text-receipt.json',
        'f-release-setup-proof/proof/rust-setup-native.json': 'setup-native-receipt.json',
        'f-next-settings-gap-review.md': 'next-settings-gap-review.md',
    }
    refs = {target: preserve(source, target) for source, target in copies.items()}
    app_frames = bind_frames(app['captures'], 'f-68a1-native', 'f-app-root-visual.json',
        ['f-app-search-independent-visual.json', 'f-app-text-independent-readback.json'],
        APP, runs['native']['id'], native_artifact['id'])
    setup_frames = bind_frames(setup['captures'], 'f-release-setup-proof', 'f-setup-root-visual.json',
        ['f-release-setup-independent-visual.json'], setup_commit, runs['setup']['id'], setup_proof['id'])
    report = dict(schema='pianino.studio3187.block-f-readback.v1', status='passed_for_stated_scope',
        date='2026-12-19', timezone='Europe/Moscow', repository='joker1228550/Pianino-Autoplay',
        branch='implementation/neon-studio-20261207', base_commit=BEFORE,
        application=dict(commit=APP, source_tree=app['source_tree'], rust_crates_tree=crates_tree,
            rust_run=runs['rust'], native_run=runs['native'], artifact=native_artifact,
            portable=app['portable'], build=app['build'], native_sections=app['sections'],
            python_sources_checked_before_execution=len(app['python_sources_before_execution']),
            mechanical_readback=refs['application-mechanical-readback.json'],
            mechanical_stage_visual_review_complete=False, visual_review_complete=True, captures=app_frames),
        final_setup=dict(commit=setup_commit, source_tree=setup['source_tree'], rust_crates_tree=crates_tree,
            run=runs['setup'], proof_artifact=setup_proof, kit_artifact=setup_kit,
            application_pins=setup['application_pins'], summary=setup['summary'],
            source_files=setup['source_files'], ordinary_kit=setup['ordinary_kit'],
            python_sources_checked_before_execution=len(setup['python_sources_before_execution']),
            native_observations=setup['native_observations'], native_wizard_states=setup['native_wizard_states'],
            native_appearance_states=setup['native_appearance_states'],
            mechanical_readback=refs['setup-mechanical-readback.json'],
            independent_mechanical_readback_equal=True, mechanical_stage_visual_review_complete=False,
            visual_review_complete=True, captures=setup_frames),
        rust_ci=dict(report=refs['rust-ci.json'], run=runs['rust'], all_four_jobs_success=True,
            root_recount=refs['root-ci-recount.json'],
            workspace_profiles={j['key']: j['raw_log']['workspace_profiles'] for j in ci['jobs'] if 'workspace_profiles' in j['raw_log']},
            focused_tests_excluded_from_workspace_totals=True),
        numeric_review=dict(report=refs['numeric-review.json'], passed=True,
            promotes_musical_quality=False, release_accepted=False,
            historical_musicnet_2628_regression_open=True, historical_musicnet_2382_difference_open=True),
        visual_review=dict(completed=True, root_view_image_count=18, independent_view_image_count=18,
            application_pngs=10, setup_pngs=8, original_png_bytes_preserved=True,
            reports=[refs[key] for key in ('app-root-visual.json', 'search-independent-visual.json',
                'text-independent-readback.json', 'setup-root-visual.json', 'setup-independent-visual.json')],
            application_search_text_capture_dpi=96, setup_wizard_capture_dpi=96,
            setup_updated_application_capture_dpi_recorded=False,
            setup_test_font_scales=[100,125,150,200],
            all_mechanical_report_false_visual_flags_resolved_by_separate_reviews=True,
            known_chrome_residuals=['native_setup_status_scrollbar', 'system_confirmation_icon_patch', 'native_midi_combobox_arrow']),
        intermediate=dict(index=record(DEST/'intermediate/f-intermediate-index.json',
            'studio-3187-20261219-f/intermediate/f-intermediate-index.json'),
            failed_and_cancelled_runs_preserved=True, preliminary_setup_pair_only='0cc4b2b/6 -> 46f87ad/7',
            focused_results_are_diagnostic_only=True, legacy_managed_text_bridge_access_violation_open=True,
            bridge_failure_internal_cause_not_proven=True),
        readiness=dict(software_readiness_estimate_percent=93, previous_estimate_percent=92,
            estimate_meaning='Engineering estimate of implemented and checked software before one unified owner test; not accepted requirements, public release readiness or remaining time.',
            main_matrix_rows=43, active_routes=42, fully_accepted_routes=0,
            complete_acceptance_statuses_unchanged=True, main_matrix_statuses=matrix),
        limits=dict(public_release_accepted=False, ordinary_setup_channel_configured=False,
            publisher_trust_accepted=False, downloaded_windows_programs_executed_locally=False,
            new_full_user_corpus_test=False, user_playlist_65_plus_90_modified=False,
            historical_stock_gate_128_unchanged=True, physical_windows_10_11_owner_acceptance=False,
            physical_midi_audio_game_acceptance=False, actual_virtual_cable_acceptance=False,
            os_high_contrast_and_narrator_acceptance=False, physical_monitor_dpi_acceptance=False,
            full_neon_ui_acceptance=False, legacy_managed_text_bridge_compatibility_accepted=False,
            new_local_model_inference=False, intermediate_owner_test_requested=False),
        passed_for_stated_scope=True)
    journal = (PROGRESS/'Studio-3187-20261219-F.md').read_text()
    assert journal.count('### Первый Windows-прогон и исправления стенда') == 1
    history = journal.split('### Первый Windows-прогон и исправления стенда',1)[1].strip()
    text_summary = app['sections']['accessibility_text']['summary']
    fields = dict(APP_SHA=APP, APP_SHORT=APP[:7], SETUP_SHA=setup_commit, SETUP_SHORT=setup_commit[:7],
        TEXT_COMMANDS=text_summary['commands'], RUST_RUN=runs['rust']['id'], NATIVE_RUN=runs['native']['id'],
        SETUP_RUN=runs['setup']['id'], PY_SOURCES=len(app['python_sources_before_execution']),
        PORTABLE_BYTES=app['portable']['bytes'], PORTABLE_SHA=app['portable']['sha256'],
        EXE_SHA=next(x['sha256'] for x in app['portable']['files'] if x['file']=='Pianino_Studio.exe'),
        ART_ID=native_artifact['id'], ART_BYTES=native_artifact['bytes'], ART_MEMBERS=native_artifact['extracted_files'],
        ART_SHA=native_artifact['sha256'], SETUP_ART_ID=setup_proof['id'], SETUP_ART_BYTES=setup_proof['bytes'],
        SETUP_ART_SHA=setup_proof['sha256'], KIT_ART_ID=setup_kit['id'], KIT_ART_BYTES=setup_kit['bytes'],
        KIT_ART_SHA=setup_kit['sha256'], HISTORY=history, FINAL_HISTORY=(BASE/'f-final-history.md').read_text().strip())
    template = (BASE/'f-final-report.template.md').read_text()
    assert set(re.findall(r'@@([A-Z_]+)@@',template)) == set(fields)
    for key, value in fields.items():
        template = template.replace('@@'+key+'@@',str(value))
    assert '@@' not in template
    (PROGRESS/'Studio-3187-20261219-F.md').write_text(template)
    report['supporting_files']=[record(path,'studio-3187-20261219-f/'+path.relative_to(DEST).as_posix())
        for path in sorted(DEST.rglob('*')) if path.is_file()]
    out=PROGRESS/'Studio-3187-20261219-F-READBACK.json'
    write(out,report)
    print(json.dumps(dict(passed=True,application=APP,setup=setup_commit,
        support_files=len(report['supporting_files']),support_bytes=sum(x['bytes'] for x in report['supporting_files']),
        images=18,readback=record(out),journal=record(PROGRESS/'Studio-3187-20261219-F.md'))))


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('setup_commit')
    main(parser.parse_args().setup_commit)
