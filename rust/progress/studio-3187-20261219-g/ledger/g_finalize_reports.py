"""Finalize block G from exact CI, package and actually viewed image evidence; no PE execution."""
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
DEST = PROGRESS / 'studio-3187-20261219-g'
BEFORE = 'ee65df0d8e07eca5c6657f8d32139db3942214fb'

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
    return record(dst, 'studio-3187-20261219-g/' + dst.relative_to(DEST).as_posix())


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
            published_file='studio-3187-20261219-g/' + name))
    return bound


def main(context_path):
    context = read(context_path)
    app = read(BASE / context['application_report'])
    setup = read(BASE / context['setup_report'])
    independent_setup = read(BASE / context['setup_independent_report'])
    ci = read(BASE / context['rust_report'])
    numeric = read(BASE / context['numeric_report'])
    recount = read(BASE / context['recount_report'])
    runs = read(BASE / context['actions'])
    app_sha, setup_sha = app['source_commit'], setup['setup_commit']
    assert all(r['passed'] is True for r in (app, setup, ci, numeric, recount))
    assert app_sha == ci['source_commit'] == numeric['source_commit'] == recount['source_commit']
    assert setup == independent_setup
    assert app['portable']['rebuilt_identical_members'] == 8
    assert app['portable']['checked_internal_sha256'] == 7
    assert len(app['captures']) == 6 and len(setup['captures']) == 8
    assert setup['summary']['profile_files'] == 6 and setup['summary']['playback_setting_preserved'] is True
    assert setup['summary']['profile_snapshots'] == 8
    for key, commit in [('rust', app_sha), ('native', app_sha), ('setup', setup_sha)]:
        assert runs[key]['head_sha'] == commit and runs[key]['conclusion'] == 'success'
        assert runs[key]['status'] == 'completed' and runs[key]['run_attempt'] == 1
    assert setup['application_pins']['B'] == dict(commit=app_sha,
        portable_sha256=app['portable']['sha256'], run_id=runs['native']['id'], run_attempt=1, sequence=9)
    assert setup['application_pins']['A']['commit'] == '68a1af1e2d9355ea6c19e3118acf8fdf899534a6'
    assert setup['application_pins']['A']['sequence'] == 8
    crates_tree = git(['rev-parse', app_sha + ':rust/crates'])
    assert crates_tree == git(['rev-parse', setup_sha + ':rust/crates'])
    assert crates_tree == git(['rev-parse', 'HEAD:rust/crates'])
    matrix = statuses((PROGRESS / 'ACCEPTANCE_RU.md').read_text())
    assert matrix == statuses(git(['show', BEFORE + ':rust/progress/ACCEPTANCE_RU.md']))
    assert list(matrix.values()).count('Снят') == 1
    assert not any(v in ('Принят', 'Завершён', 'Полностью принят') for v in matrix.values())
    assert not DEST.exists(), 'Do not overwrite a finalized ledger'
    DEST.mkdir()
    # Retained evidence must stay byte-for-byte identical in the Git index.
    (DEST / ".gitattributes").write_text("* -text whitespace=cr-at-eol\n*.log -whitespace\n*.txt -whitespace\n")
    native = artifact(context['native_metadata'], context['native_inventory'], 'native')
    proof = artifact(context['setup_metadata'], context['setup_inventory'], 'setup-proof')
    kit = artifact(context['kit_metadata'], context['kit_inventory'], 'setup-kit')
    assert native['run_id'] == runs['native']['id'] and native['head_sha'] == app_sha
    assert proof['run_id'] == kit['run_id'] == runs['setup']['id']
    assert proof['head_sha'] == kit['head_sha'] == setup_sha
    copies = {
        context['application_report']: 'application-mechanical-readback.json',
        context['setup_report']: 'setup-mechanical-readback.json',
        context['setup_independent_report']: 'setup-independent-mechanical-readback.json',
        context['rust_report']: 'rust-ci.json', context['numeric_report']: 'numeric-review.json',
        context['recount_report']: 'root-ci-recount.json', context['actions']: 'final-actions-api.json',
        context['app_root_visual']: 'app-root-visual.json',
        context['app_independent_visual']: 'app-independent-readback.json',
        context['setup_root_visual']: 'setup-root-visual.json',
        context['setup_independent_visual']: 'setup-independent-visual.json',
        'g-next-pause-gap-review.md': 'next-pause-gap-review.md',
        context['native_root'] + '/window/playback-repeat/check.json': 'playback-repeat-receipt.json',
        context['setup_root'] + '/proof/rust-setup-native.json': 'setup-native-receipt.json',
        **context['extra_copies'],
    }
    refs = {target: preserve(source, target) for source, target in copies.items()}
    app_frames = bind_frames(app['captures'], context['native_root'], context['app_root_visual'],
        [context['app_independent_visual']], app_sha, runs['native']['id'], native['id'])
    setup_frames = bind_frames(setup['captures'], context['setup_root'], context['setup_root_visual'],
        [context['setup_independent_visual']], setup_sha, runs['setup']['id'], proof['id'])
    profiles = {j['key']: j['raw_log']['workspace_profiles'] for j in ci['jobs']
        if 'workspace_profiles' in j['raw_log']}
    for os_name in ('linux', 'windows'):
        for mode in ('debug', 'release'):
            expected = recount['workspace_profiles'][os_name + '_' + mode]
            assert all(profiles[os_name][mode][k] == expected[k] for k in ('groups', 'passed', 'failed', 'ignored'))
    report = dict(schema='pianino.studio3187.block-g-readback.v1', status='passed_for_stated_scope',
        date='2026-12-19', timezone='Europe/Moscow', repository='joker1228550/Pianino-Autoplay',
        branch='implementation/neon-studio-20261207', base_commit=BEFORE,
        application=dict(commit=app_sha, source_tree=app['source_tree'], rust_crates_tree=crates_tree,
            rust_run=runs['rust'], native_run=runs['native'], artifact=native,
            portable=app['portable'], build=app['build'], native_sections=app['sections'],
            python_sources_checked_before_execution=len(app['python_sources_before_execution']),
            mechanical_readback=refs['application-mechanical-readback.json'],
            mechanical_stage_visual_review_complete=False, visual_review_complete=True, captures=app_frames),
        final_setup=dict(commit=setup_sha, source_tree=setup['source_tree'], rust_crates_tree=crates_tree,
            run=runs['setup'], proof_artifact=proof, kit_artifact=kit,
            application_pins=setup['application_pins'], summary=setup['summary'],
            source_files=setup['source_files'], ordinary_kit=setup['ordinary_kit'],
            python_sources_checked_before_execution=len(setup['python_sources_before_execution']),
            native_observations=setup['native_observations'], native_wizard_states=setup['native_wizard_states'],
            native_appearance_states=setup['native_appearance_states'],
            mechanical_readback=refs['setup-mechanical-readback.json'],
            independent_mechanical_readback_equal=True, mechanical_stage_visual_review_complete=False,
            playback_setting_exact_bytes_retained_in_eight_snapshots=True,
            setting_applied_by_setup_claim=False, visual_review_complete=True, captures=setup_frames),
        rust_ci=dict(report=refs['rust-ci.json'], run=runs['rust'], all_four_jobs_success=True,
            root_recount=refs['root-ci-recount.json'], workspace_profiles=profiles,
            focused_tests_excluded_from_workspace_totals=True),
        numeric_review=dict(report=refs['numeric-review.json'], passed=True,
            promotes_musical_quality=False, release_accepted=False,
            historical_musicnet_2628_regression_open=True, historical_musicnet_2382_difference_open=True),
        visual_review=dict(completed=True, root_view_image_count=14, independent_view_image_count=14,
            application_pngs=6, setup_pngs=8, original_png_bytes_preserved=True,
            reports=[refs[k] for k in ('app-root-visual.json', 'app-independent-readback.json',
                'setup-root-visual.json', 'setup-independent-visual.json')],
            application_capture_dpi=96, setup_wizard_capture_dpi=96,
            setup_updated_application_capture_dpi_recorded=False,
            setup_test_font_scales=[100,125,150,200],
            all_mechanical_report_false_visual_flags_resolved_by_separate_reviews=True),
        intermediate=context.get('intermediate', dict(failed_runs=[], diagnostic_only=True)),
        readiness=dict(software_readiness_estimate_percent=93, previous_estimate_percent=93,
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
            p09_or_game_repeat_accepted_by_this_block=False, all_source_audition_routes_native_accepted=False,
            main_background_focus_policy_changed=False, forced_finish_used_for_repeat=False,
            queued_worker_uia_modal_race_experiment=False,
            new_local_model_inference=False, intermediate_owner_test_requested=False),
        passed_for_stated_scope=True)
    report['supporting_files'] = [record(p, 'studio-3187-20261219-g/' + p.relative_to(DEST).as_posix())
        for p in sorted(DEST.rglob('*')) if p.is_file()]
    out = PROGRESS / 'Studio-3187-20261219-G-READBACK.json'
    write(out, report)
    print(json.dumps(dict(passed=True, application=app_sha, setup=setup_sha,
        support_files=len(report['supporting_files']), support_bytes=sum(r['bytes'] for r in report['supporting_files']),
        images=14, readback=record(out))))


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('context', type=Path)
    main(parser.parse_args().context)
