#!/usr/bin/env python3
"""Retain the bounded block-H evidence already verified from GitHub Actions.

This does not launch applications, modify CI, or grant release acceptance.
The evidence pack is a documented subset; complete executable artifacts stay
in the identified Actions artifacts and are not duplicated into Git history.
"""
from pathlib import Path
import hashlib
import json
import shutil

ROOT = Path('/workspace/scratch/a6f351180446')
REPO = ROOT / 'Pianino-Autoplay'
DEST = REPO / 'rust/progress/studio-3187-20261219-h'
APP = 'bcb7f61cd9cde776f33062e0f567e02b490e537b'
SETUP = 'e2d43e445ff9bc0df8aa107e887cdee241d0b925'
RUST = '693e3546c1402e1c928e2e0689640e0c4c1b086a'


def read(path):
    return json.loads(path.read_bytes())


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def copy(src, rel):
    dst = DEST / rel
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)
    assert dst.read_bytes() == src.read_bytes(), str(dst)


def descriptor(path, relative_to):
    return {'file': path.relative_to(relative_to).as_posix(),
            'bytes': path.stat().st_size, 'sha256': digest(path)}


def run_summary(run_file, jobs_file, commit):
    run, jobs = read(ROOT / run_file), read(ROOT / jobs_file)
    assert run['head_sha'] == commit and run['status'] == 'completed'
    assert run['conclusion'] == 'success' and run['run_attempt'] == 1
    if isinstance(jobs, dict):
        jobs = jobs['jobs']
    assert jobs and all(j['status'] == 'completed' and j['conclusion'] == 'success' for j in jobs)
    return {'run_id': run['id'], 'source_commit': commit, 'attempt': 1,
            'url': run['html_url'], 'conclusion': 'success',
            'jobs': [{k: j[k] for k in ('id', 'name', 'status', 'conclusion')} for j in jobs]}


def artifact_summary(prefix, zip_name):
    meta = read(ROOT / (prefix + '-artifact.json'))
    archive = ROOT / zip_name
    assert archive.stat().st_size == meta['size_in_bytes']
    assert 'sha256:' + digest(archive) == meta['digest']
    return {k: meta[k] for k in ('id', 'name', 'size_in_bytes', 'digest', 'workflow_run', 'expires_at')}


def main():
    app = read(ROOT / 'h2-application-readback.json')
    setup = read(ROOT / 'h-setup-readback.json')
    peer = read(ROOT / 'h-setup-ui-review.json')
    assert app['passed'] and app['visual_review_complete'] and app['source_commit'] == APP
    assert setup['passed'] and setup['setup_commit'] == SETUP
    assert peer['result'] == 'pass' and not peer['blocking_findings'] and peer['setup_commit'] == SETUP
    assert len(setup['captures']) == len(peer['images']) == 8
    peers = {x['file']: x for x in peer['images']}
    for capture in setup['captures']:
        image = ROOT / 'h-setup' / capture['file']
        observed = peers[image.name]
        assert digest(image) == capture['sha256'] == observed['sha256']
        assert image.stat().st_size == capture['bytes']
        assert (capture['width'], capture['height']) == (observed['width'], observed['height'])
        assert observed['result'] == 'pass'
        capture['root_reviewed'] = True
        capture['independently_reviewed'] = True
    root_review = {
        'schema': 'pianino.block-h.root-setup-visual-review.v1',
        'setup_commit': SETUP, 'run_id': 50514656995, 'passed': True,
        'method': 'Root personally inspected all eight actual native PNGs with view_image; independent reviewer inspected the same SHA-256-bound files.',
        'captures': [{**{k: c[k] for k in ('file', 'bytes', 'sha256', 'width', 'height')}, 'reviewed': True} for c in setup['captures']],
        'findings': [
            'Ordinary setup clearly states that the channel is unconfigured and disables installation and launch.',
            'Internal CI authority is explicitly labelled; compact plan uses a visible scroll area without overlapping controls.',
            'Explicit confirmation fits entirely and initially focuses No.',
            'Busy state explains readiness waiting and leaves Stop visible.',
            'Rollback displays A sequence 9 with high-water sequence 10; the updated library contains the preserved fixture item.',
        ],
        'non_blocking_observations': ['System Yes/No follows the English CI environment; Accepted remains an untranslated status name.'],
        'scope': 'Windows Server 2022 CI at actual 96 DPI. No physical Windows 10, monitor-DPI, game or audio acceptance.'
    }
    write(ROOT / 'h-setup-root-ui-review.json', root_review)
    setup['visual_review_complete'] = True
    setup['visual_reviews'] = [descriptor(ROOT / n, ROOT) for n in ('h-setup-root-ui-review.json', 'h-setup-ui-review.json')]
    setup['visual_non_blocking_observations'] = peer['observations']
    write(ROOT / 'h-setup-readback.json', setup)

    for raw_name, target in [('h-setup-native-log-raw.json', 'h-setup-native-job.log'),
                             ('h-setup-linux-log-raw.json', 'h-setup-linux-job.log')]:
        raw = read(ROOT / raw_name)['content']
        assert isinstance(raw, str) and raw
        (ROOT / target).write_bytes(raw.encode('utf-8'))

    runs = {
        'rust_workspace': run_summary('h-ci/rust-run.json', 'h-ci/rust-jobs.json', RUST),
        'native_portable': run_summary('h2-native-run.json', 'h2-native-jobs.json', APP),
        'setup': run_summary('h-setup-run.json', 'h-setup-jobs.json', SETUP),
    }
    artifacts = {
        'native_portable_proof': artifact_summary('h2-native', 'h2-native-proof.zip'),
        'setup_proof': artifact_summary('h-setup', 'h-setup.zip'),
        'ordinary_setup_kit': artifact_summary('h-setup-kit', 'h-setup-kit.zip'),
    }
    ancillary = read(ROOT / 'h-setup-ancillary/ancillary-ci-summary.json')
    assert ancillary['passed'] and ancillary['setup_commit'] == SETUP
    for desc in ancillary['retained_files']:
        p = ROOT / 'h-setup-ancillary' / desc['file']
        assert digest(p) == desc['sha256'] and p.stat().st_size == desc['bytes']
    for name, run in ancillary['runs'].items():
        assert run['head_sha'] == SETUP and run['conclusion'] == 'success'
        assert run['windows_and_ubuntu_readback_markers_equal']
        runs['setup_' + name] = {k: run[k] for k in ('run_id', 'run_attempt', 'url', 'head_sha', 'conclusion', 'jobs')}

    recount = read(ROOT / 'h-ci/rust-ci-recount.json')
    assert recount['passed'] and recount['source_commit'] == RUST
    for desc in recount['raw_logs'] + recount['raw_metadata']:
        p = ROOT / 'h-ci' / desc['file']
        assert digest(p) == desc['sha256'] and p.stat().st_size == desc['bytes']
    equivalence = read(ROOT / 'h2-code-equivalence.json')
    assert equivalence['passed'] and equivalence['rust_ci_source'] == RUST and equivalence['native_source'] == APP
    assert app['portable']['checked_internal_sha256'] == 7
    assert app['portable']['rebuilt_identical_members'] == 8
    assert setup['summary']['profile_files'] == 7 and setup['summary']['profile_snapshots'] == 8
    assert setup['summary']['legacy_timing_setting_preserved']

    for name, target in [
        ('h2-application-readback.json', 'application-readback.json'),
        ('h-setup-readback.json', 'setup-readback.json'),
        ('h2-code-equivalence.json', 'native-code-equivalence.json'),
        ('h2-root-ui-review.json', 'visual/application-root.json'),
        ('h2-ui-review.json', 'visual/application-independent.json'),
        ('h-setup-root-ui-review.json', 'visual/setup-root.json'),
        ('h-setup-ui-review.json', 'visual/setup-independent.json'),
        ('h2-native-run.json', 'ci/native-run.json'),
        ('h2-native-jobs.json', 'ci/native-jobs.json'),
        ('h2-native-artifact.json', 'ci/native-artifact.json'),
        ('h2-native-job.log', 'ci/native-job.log'),
        ('h1-native-job.log', 'ci/initial-native-failed.log'),
        ('h1-native-inventory.json', 'ci/initial-native-artifact-inventory.json'),
        ('h-setup-run.json', 'ci/setup-run.json'),
        ('h-setup-jobs.json', 'ci/setup-jobs.json'),
        ('h-setup-artifact.json', 'ci/setup-artifact.json'),
        ('h-setup-kit-artifact.json', 'ci/setup-kit-artifact.json'),
        ('h-setup-native-job.log', 'ci/setup-native-job.log'),
        ('h-setup-linux-job.log', 'ci/setup-linux-job.log'),
        ('h_artifact_readback.py', 'ledger/h_artifact_readback.py'),
        ('h_setup_readback.py', 'ledger/h_setup_readback.py'),
        ('h_finalize_evidence.py', 'ledger/h_finalize_evidence.py'),
    ]:
        copy(ROOT / name, target)
    for source_dir, target_dir in [('h-ci', 'ci/rust'), ('h-setup-ancillary', 'ci/ancillary')]:
        for p in sorted((ROOT / source_dir).iterdir()):
            assert p.is_file()
            copy(p, target_dir + '/' + p.name)
    native = ROOT / 'h2-native'
    for p in sorted((native / 'window/legacy-timing').rglob('*')):
        if p.is_file():
            copy(p, 'native/' + p.relative_to(native).as_posix())
    for name in ['legacy-timing-oracle.json', 'legacy-timing-native.tsv', 'legacy-timing-clr.tsv', 'legacy-timing-generated.cs']:
        copy(native / name, 'native/' + name)
    for name in ['build.json', 'README_RU.txt', 'SHA256SUMS.txt']:
        copy(ROOT / 'h2-native-portable-members' / name, 'native/portable-metadata/' + name)

    # Small receipts, states and all eight exact profile inventories are kept.
    # Runtime PEs, audio banks, payload ZIPs and duplicate Git sources stay in CI.
    proof = ROOT / 'h-setup/proof'
    allowed_subdirs = {'profiles', 'states', 'raw', 'logs', 'ui', 'signatures', 'retained-packages'}
    for p in sorted(proof.rglob('*')):
        if not p.is_file():
            continue
        rel = p.relative_to(proof)
        if len(rel.parts) == 1 or rel.parts[0] in allowed_subdirs:
            assert p.stat().st_size < 300000
            copy(p, 'setup/proof/' + rel.as_posix())
    for name in ['README_RU.md', 'build.json', 'SHA256SUMS.txt']:
        copy(ROOT / 'h-setup-kit' / name, 'setup/ordinary-kit-metadata/' + name)

    (DEST / '.gitattributes').write_text(
        '# Keep original evidence bytes, including CRLF, on every checkout.\n* -text\n',
        encoding='utf-8')
    (DEST / 'README.md').write_text('''# Доказательства блока H

Эта папка сохраняет выбранные исходные результаты завершённых CI-запусков,
их метаданные, повторное чтение и визуальный обзор. Полные executable-пакеты
остаются в Actions; этот каталог не является самостоятельным Portable или
полной копией CI-артефакта. Срок хранения и digest артефактов указаны в API JSON.

- `application-readback.json`: проверенный Portable, 7 внутренних SHA-256,
  8 совпавших членов перепаковки, новая нативная панель и 216 численных сравнений.
- `setup-readback.json`: фактическое A → B → A, 7 файлов в 8 снимках профиля,
  обычный UNCONFIGURED-комплект и восемь просмотренных кадров.
- `native-code-equivalence.json`: точная связь Rust CI `693e3546` и native
  `bcb7f61`; совпадают Rust-код, Cargo, baseline, scripts и Rust workflow.
- `ci/rust/`: четыре полных лога, metadata и воспроизводимый подсчёт workspace
  debug/release. Focused-повторы не добавлены к числам.
- `ci/ancillary/`: signed download/resume текущего setup, но на прежних
  неизменяемых пакетах C/D и D/E. Это отдельная транспортная регрессия.
- `ci/initial-native-failed.log`: сохранён неуспешный первый запуск — порядок
  создания proof-папки исправлен в native workflow; ошибка не скрыта.
- `native/window/legacy-timing/`: реальные маленькие исходники, сохранённые
  проекты, профили, transcript, квитанция и 6 PNG из Windows CI.
- `native/legacy-timing-*`: оригинальные TSV, сгенерированный CLR-исходник и
  квитанция. Два PE-oracle идентифицированы SHA-256 и остаются в полном артефакте.
- `setup/proof/`: native receipt, 8 PNG, UIA transcript, планы, записи состояния
  и 56 файлов восьми профильных снимков. Исходники и большие бинарные пакеты
  не дублируются: они доступны по точным commit/artifact identities.
- `visual/`: независимый и основной обзоры тех же SHA-256-связанных PNG.
- `ledger/`: использованные локальные скрипты чтения/сборки отчёта с явными
  путями рабочей среды; это вспомогательный журнал, не команды приложения.
- `next-gap-review.md`: подготовленная граница следующего блока I.

Raw logs сохранены побайтно, включая исходные CRLF и завершающие пробелы.
Локальный `.gitattributes` отключает нормализацию переносов только в этой
папке доказательств; настройки исходников приложения не изменяются.
Пути `file` в исходных receipt относятся к корню соответствующего полного
CI-артефакта. Сводный READBACK рядом с журналом содержит хеш каждого файла
этой папки. Повторная упаковка сверяет содержимое членов, не внешние ZIP-байты.

Физические звук/игра, Windows 10 пользователя, мониторный DPI, текущий
пользовательский плейлист и подпись публичного издателя этим блоком не приняты.
Формальная приёмка ТЗ остаётся открытой: 43 строки, 42 активных маршрута,
0 полностью принятых строк. Сопоставимая инженерная оценка — около 93%.
''', encoding='utf-8')

    profiles = {key: {k: value[k] for k in ('groups', 'passed', 'failed', 'ignored', 'measured', 'filtered_out')}
                for key, value in recount['workspace_profiles'].items()}
    report = {
        'schema': 'pianino.studio3187.block-h-readback.v1',
        'date': '2026-12-19', 'branch': 'implementation/neon-studio-20261207',
        'passed': True,
        'application_source': APP, 'setup_source': SETUP, 'rust_ci_source': RUST,
        'code_equivalence': equivalence,
        'workflow_runs': runs, 'artifacts': artifacts,
        'rust_workspace_profiles': profiles,
        'focused_test_summaries_added_to_workspace_totals': False,
        'portable': app['portable'],
        'legacy_timing': app['sections']['legacy_timing']['summary'],
        'legacy_timing_oracle': app['sections']['legacy_timing_oracle'],
        'setup': setup['summary'], 'setup_application_pins': setup['application_pins'],
        'setup_ordinary_kit': setup['ordinary_kit'],
        'setup_ancillary': {key: {'summary': value['final_readback'],
                                 'fixtures': value['fixture_applications'],
                                 'negative_controls': value['negative_controls']}
                            for key, value in ancillary['runs'].items()},
        'visual': {
            'application_pngs': 6, 'setup_pngs': 8,
            'root_reviewed': 14, 'independently_reviewed': 14,
            'blocking_findings': 0,
            'non_blocking_observations': [
                'Disabled selected row in the corrupt-settings dialog has reduced contrast; refusal and Cancel remain readable.',
                'Setup system confirmation uses English Yes/No in the CI environment; Accepted is an untranslated state.'
            ]
        },
        'historical_failed_run': {
            'run_id': 50511905267, 'source_commit': RUST, 'conclusion': 'failure',
            'reason': 'CLR oracle created proof before the existing exclusive reference renderer; native window and packaging were not reached.',
            'oracle_cases_passed': 216, 'fix_commit': APP,
            'fix': 'Move oracle after reference renderer, retain both gates and exclusive creation; no Rust application change.'
        },
        'scope': {
            'windows_ci': 'Windows Server 2022', 'linux_ci': 'Ubuntu 24.04',
            'physical_windows10_checked': False, 'physical_audio': False, 'physical_game': False,
            'user_playlist_used': False, 'full_corpus_replayed': False,
            'downloaded_pe_executed_locally': False, 'additional_local_inference': False,
            'ordinary_channel_configured': False, 'publisher_trust': False,
            'public_release': False, 'release_accepted': False,
            'rollback_profile_preserved': True,
            'old_application_can_read_new_PNPROJ07_08': False,
            'actual_monitor_dpi_changed': False,
            'engineering_estimate_percent': 93, 'formal_main_rows': 43,
            'formal_active_routes': 42, 'formally_accepted_rows': 0,
        },
        'next_block_review': 'studio-3187-20261219-h/next-gap-review.md',
        'retained_evidence': [descriptor(p, REPO / 'rust/progress') for p in sorted(DEST.rglob('*')) if p.is_file()],
    }
    target = REPO / 'rust/progress/Studio-3187-20261219-H-READBACK.json'
    write(target, report)
    print(json.dumps({'passed': True, 'report': str(target),
                      'evidence_files': len(report['retained_evidence']),
                      'evidence_bytes': sum(p['bytes'] for p in report['retained_evidence']),
                      'workflow_runs': {k: v['run_id'] for k, v in runs.items()},
                      'visual_pngs': 14}, ensure_ascii=False))


if __name__ == '__main__':
    main()
