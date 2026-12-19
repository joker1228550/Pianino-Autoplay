"""Retain verified block-I evidence; no PE execution or acceptance escalation."""
from pathlib import Path
import hashlib
import json
import shutil
import subprocess

from i_artifact_readback import (artifact_binding, checked_setup_pins,
    visual_reviews, workflow_metadata)

ROOT = Path('/workspace/scratch/a6f351180446')
REPO = ROOT / 'Pianino-Autoplay'
DEST = REPO / 'rust/progress/studio-3187-20261219-i'

def read(path):
    return json.loads(path.read_bytes())

def descriptor(path, root):
    raw = path.read_bytes()
    return dict(file=path.relative_to(root).as_posix(), bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())

def copy(source, relative):
    assert source.is_file() and not source.is_symlink()
    target = DEST / relative
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, target)
    assert source.read_bytes() == target.read_bytes()

def completed(prefix, commit, kind):
    return workflow_metadata(ROOT / (prefix + '-run.json'), commit, kind)


def reviewed_visuals(app, setup, native_root, setup_root, review_root):
    checked = [
        visual_reviews(app, native_root, {
            'root': review_root/'i-root-ui-review.json',
            'independent': review_root/'i-ui-review.json'}, 'application'),
        visual_reviews(setup, setup_root, {
            'root': review_root/'i-setup-root-ui-review.json',
            'independent': review_root/'i-setup-ui-review.json'}, 'setup'),
    ]
    return dict(application_pngs=checked[0]['captures'], setup_pngs=checked[1]['captures'],
        root_reviewed=sum(row['root_reviewed'] for row in checked),
        independently_reviewed=sum(row['independently_reviewed'] for row in checked),
        blocking_findings=sum(row['blocking_findings'] for row in checked),
        reviews=[dict(review, file='visual/'+review['file'], scope=scope['scope'], source_commit=scope['source_commit'])
            for scope in checked for review in scope['reviews']])


def write_summary(app, setup, runs, artifacts, visual):
    matches = [p for p in (ROOT/'i-ci').rglob('rust-ci-recount.json')
               if read(p).get('source_commit') == app['source_commit']]
    assert len(matches) == 1
    recount = read(matches[0])
    assert recount['passed'] and recount['source_commit'] == app['source_commit']
    for row in recount['raw_logs'] + recount['raw_metadata']:
        actual = descriptor(matches[0].parent/row['file'], matches[0].parent)
        assert all(actual[key] == row[key] for key in actual)
    focused = read(ROOT/'i-focused/focused-ci-summary.json')
    assert focused['passed'] and focused['diagnostic_only']
    changes = subprocess.check_output(['git','diff','--name-only',focused['source_commit'],app['source_commit']],cwd=REPO).decode().splitlines()
    assert all(name.startswith('rust/baseline/tools/catalog_transfer') or name.startswith('rust/progress/Studio-3187-20261219-I')
               or name == 'rust/crates/neon/src/win/catalog/transfer.rs' for name in changes)
    focus_equivalence = dict(focused_source=focused['source_commit'], native_source=app['source_commit'],
        changed_paths=changes, historical_diagnostics_only=True,
        application_and_focused_sources_unchanged=False,
        scope='Focused runs retain their original source identity and are historical diagnostics. The final source additionally fixes transfer dialog layout and its proof. The complete final native workflow independently reruns settings, text and versions before packaging; no whole-application equivalence is claimed.')
    failed_attempts = []
    for prefix in ('i1-native', 'i2-native', 'i4-native'):
        failed_run = read(ROOT / (prefix + '-run.json'))
        partial = read(ROOT / prefix / 'window/catalog-transfer/check.json')
        assert failed_run['status'] == 'completed' and failed_run['conclusion'] == 'failure'
        assert failed_run['head_sha'] == partial['commit'] and partial['passed'] is False
        failed_attempts.append(dict(run_id=failed_run['id'], source_commit=partial['commit'],
            attempt=failed_run['run_attempt'], url=failed_run['html_url'], conclusion='failure',
            failed_step=partial['failure']['step'], error=partial['failure']['error'],
            phase='receipt_readback' if prefix == 'i4-native' else 'producer',
            observations=len(partial['observations']), commands=len(partial['commands']),
            clean_exits=partial.get('clean_exits', 0), native_acceptance=False))
    superseded_run = read(ROOT/'i3-native-run.json')
    superseded_jobs = read(ROOT/'i3-native-jobs.json')['jobs']
    assert superseded_run['status'] == 'completed' and superseded_run['conclusion'] == 'cancelled'
    assert len(superseded_jobs) == 1 and superseded_jobs[0]['run_id'] == superseded_run['id']
    transfer_steps = [s for s in superseded_jobs[0]['steps']
                      if s['name'] == 'Check reviewed Virtual Piano transfer into the existing legacy editor']
    assert len(transfer_steps) == 1 and transfer_steps[0]['conclusion'] == 'skipped'
    superseded = dict(run_id=superseded_run['id'], source_commit=superseded_run['head_sha'],
        attempt=superseded_run['run_attempt'], url=superseded_run['html_url'], conclusion='cancelled',
        transfer_step_executed=False, native_acceptance=False,
        reason='Superseded after independent review found that final MIDI catalog observations must require Source closed.')
    profiles = {key:{k:value[k] for k in ('groups','passed','failed','ignored','measured','filtered_out')}
                for key,value in recount['workspace_profiles'].items()}
    runs['rust_workspace'] = dict(run_id=recount['source_run_id'], source_commit=recount['source_commit'],
        attempt=recount['source_run_attempt'], url=recount['source_run_url'], conclusion='success', jobs=recount['jobs'])
    (DEST/'README.md').write_text('''# Доказательства блока I

Сохранены проверенные результаты Windows CI, metadata, raw logs, строгий
readback Portable/setup, короткие исходники и проекты переноса, UIA transcript
и просмотренные PNG. Это выбранная часть доказательств: EXE, банк и payload
ZIP остаются в связанных Actions artifacts. Перепаковка сверяет семь
внутренних SHA-256 и восемь членов Portable; внешние ZIP могут различаться.

`native/window/catalog-transfer` содержит фактический маленький сценарий.
`setup/proof` хранит квитанцию, планы, UIA, кадры и восемь снимков семи файлов
профиля. Малые публичные fixture keys сохранены, доверие издателю не менялось.
`local` сохраняет ранние ошибки интеграции, исправленные проверки, независимые
reviews и границу следующего versioned .NET draft bridge. `ci/rust` отдельно
пересчитывает Debug/Release; focused diagnostic runs не входят в эти totals.

Пути в исходных receipt относятся к полным CI-артефактам. Локальный
.gitattributes сохраняет raw bytes, включая CRLF. Сводный READBACK рядом с
журналом содержит размер и SHA-256 каждого файла этой папки. Текущий полный
пользовательский плейлист, физические Windows 10/11, игра и звук не приняты.
Обычный setup остаётся UNCONFIGURED; приёмка всего ТЗ открыта.
''',encoding='utf-8')
    report = dict(schema='pianino.studio3187.block-i-readback.v1', date='2026-12-19',
        branch='implementation/neon-studio-20261207', passed=True,
        application_source=app['source_commit'], setup_source=setup['setup_commit'],
        rust_ci_source=recount['source_commit'], workflow_runs=runs, artifacts=artifacts,
        rust_workspace_profiles=profiles, focused_test_summaries_added_to_workspace_totals=False,
        focused_diagnostics=focused, focused_source_scope=focus_equivalence,
        prior_native_failures=failed_attempts, superseded_native_run=superseded, portable=app['portable'],
        catalog_transfer=app['sections']['catalog_transfer']['summary'],
        setup=setup['summary'], setup_application_pins=setup['application_pins'],
        setup_ordinary_kit=setup['ordinary_kit'],
        visual=visual,
        scope=dict(physical_windows10_checked=False, physical_audio=False, physical_game=False,
            user_playlist_used=False, downloaded_pe_executed_locally=False, ordinary_channel_configured=False,
            publisher_trust=False, public_release=False, release_accepted=False, engineering_estimate_percent=93,
            formal_main_rows=43, formal_active_routes=42, formally_accepted_rows=0),
        next_block_review='studio-3187-20261219-i/local/next-gap-review.md',
        retained_evidence=[descriptor(p,REPO/'rust/progress') for p in sorted(DEST.rglob('*')) if p.is_file()])
    target = REPO/'rust/progress/Studio-3187-20261219-I-READBACK.json'
    target.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(dict(report=str(target),files=len(report['retained_evidence']),
        bytes=sum(row['bytes'] for row in report['retained_evidence'])),ensure_ascii=False))

def main():
    app, setup = read(ROOT/'i-application-readback.json'), read(ROOT/'i-setup-readback.json')
    assert not DEST.exists()
    for report in (app, setup):
        assert report['passed'] and report['visual_review_complete']
        assert all(c['root_reviewed'] and c['independently_reviewed'] for c in report['captures'])
    assert app['portable']['checked_internal_sha256'] == 7 and app['portable']['rebuilt_identical_members'] == 8
    assert setup['summary']['profile_files'] == 7 and setup['summary']['profile_snapshots'] == 8
    runs = dict(native_portable=completed('i-native',app['source_commit'],'native'),
        setup=completed('i-setup',setup['setup_commit'],'setup'))
    checked_setup_pins(setup['application_pins'], app, runs['native_portable'])
    visual = reviewed_visuals(app, setup, ROOT/'i-native', ROOT/'i-setup', ROOT)
    artifacts = {}
    artifact_specs = [('i-native','i-native-proof.zip','native','native_portable'),
        ('i-setup','i-setup.zip','setup','setup'),
        ('i-setup-kit','i-setup-kit.zip','setup-kit','setup')]
    for prefix, archive, kind, run_key in artifact_specs:
        meta = read(ROOT/(prefix+'-artifact.json'))
        artifacts[prefix] = artifact_binding(meta, runs[run_key], kind)
        actual = descriptor(ROOT/archive,ROOT)
        assert actual['bytes'] == meta['size_in_bytes'] and 'sha256:'+actual['sha256'] == meta['digest']
    DEST.mkdir(parents=True)
    (DEST/'.gitattributes').write_text('# Preserve exact evidence bytes, including CRLF.\n* -text\n')
    (DEST/'.gitignore').write_text('# Retained small public fixture keys only.\n!*.bin\n!**/*.bin\n')
    for prefix, _, _, _ in artifact_specs:
        for suffix in ('artifact.json','inventory.json'): copy(ROOT/(prefix+'-'+suffix),'ci/'+prefix+'-'+suffix)
    for name in ('i-application-readback.json','i-setup-readback.json','i-native-run.json','i-native-jobs.json',
                 'i-native-job.log','i-setup-run.json','i-setup-jobs.json','i-setup-native-job.log','i-setup-linux-job.log'):
        copy(ROOT/name,('ci/' if '-run.' in name or '-jobs.' in name or name.endswith('.log') else '')+name)
    for name in ('i-root-ui-review.json','i-ui-review.json','i-setup-root-ui-review.json','i-setup-ui-review.json'):
        copy(ROOT/name,'visual/'+name)
    for directory,target in [('i-local','local'),('i-ci','ci/rust'),('i-focused','ci/focused')]:
        for source in sorted((ROOT/directory).rglob('*')):
            if source.is_file() and '__pycache__' not in source.parts and source.suffix in ('.json','.log','.md','.py'):
                copy(source,target+'/'+source.relative_to(ROOT/directory).as_posix())
    for prefix, target in (('i1-native', 'initial-failure'), ('i2-native', 'second-failure'),
                           ('i4-native', 'fourth-run-failure')):
        for suffix in ('job.log','run.json','jobs.json','artifact.json','inventory.json'):
            name = prefix + '-' + suffix
            copy(ROOT/name,'ci/'+target+'/'+name)
        for source in sorted((ROOT/prefix/'window/catalog-transfer').iterdir()):
            if source.is_file(): copy(source,'ci/'+target+'/catalog-transfer/'+source.name)
    for suffix in ('job.log','run.json','jobs.json','artifact.json','inventory.json'):
        name = 'i3-native-' + suffix
        copy(ROOT/name, 'ci/superseded/'+name)
    for name in ('i_artifact_readback.py','i_setup_readback.py','i_prepare_setup.py','i_finalize_evidence.py','i_update_documents.py','download_verified_artifact.py'):
        copy(ROOT/name,'ledger/'+name)
    for source in sorted((ROOT/'i-native/window/catalog-transfer').rglob('*')):
        if source.is_file():
            assert source.stat().st_size < 3_000_000 and source.suffix not in ('.exe','.dll','.zip')
            copy(source,'native/window/catalog-transfer/'+source.relative_to(ROOT/'i-native/window/catalog-transfer').as_posix())
    for name in ('README_RU.txt','build.json','SHA256SUMS.txt'):
        copy(ROOT/'i-native-portable-members'/name,'native/portable-metadata/'+name)
    proof = ROOT/'i-setup/proof'
    for source in sorted(proof.rglob('*')):
        if source.is_file():
            relative = source.relative_to(proof)
            if len(relative.parts) == 1 or relative.parts[0] in {'profiles','states','raw','logs','ui','signatures','retained-packages'}:
                assert source.stat().st_size < 300000
                copy(source,'setup/proof/'+relative.as_posix())
    for name in ('README_RU.md','build.json','SHA256SUMS.txt'):
        copy(ROOT/'i-setup-kit'/name,'setup/ordinary-kit-metadata/'+name)
    retained_visual = reviewed_visuals(app, setup, DEST/'native', DEST/'setup', DEST/'visual')
    assert retained_visual == visual, 'retained visual review evidence differs from preflight'
    # The final summary is appended only after exact CI/review contracts are available.
    write_summary(app, setup, runs, artifacts, retained_visual)

if __name__ == '__main__':
    main()
