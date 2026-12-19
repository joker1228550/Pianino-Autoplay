"""Update four block-G entrypoints only after its final, bound readback passes.

Prepared while CI is running. Do not run until the final G report and its
supporting files exist. This script does not run tests, applications, GitHub
jobs, package readers, git stage, commit, or push. All four edits are rendered
and checked before the first document is written. The app SHA is deliberately
read from the report, so a verified CI fix can supersede the first 53c5105.
"""
from hashlib import sha256
import json
from pathlib import Path
import re


REPO = Path('/workspace/scratch/faf6ca846472/Pianino-Autoplay')
PROGRESS = REPO / 'rust/progress'
REPORT = PROGRESS / 'Studio-3187-20261219-G-READBACK.json'
LEDGER = 'studio-3187-20261219-g'
LINK = 'Studio-3187-20261219-G.md'
READBACK = 'Studio-3187-20261219-G-READBACK.json'
NEXT = LEDGER + '/next-pause-gap-review.md'
GITHUB = 'https://github.com/joker1228550/Pianino-Autoplay'
TARGETS = ('RUST_PROGRESS_RU.md', 'PIANINO_GOAL_RU.md', 'rust/README.md',
           'rust/progress/ACCEPTANCE_RU.md')
MATRIX = re.compile(r'^\| (T\d{2}) \| [^|]+ \| ([^|]+) \|', re.M)


def require(value, message):
    if not value:
        raise ValueError(message)


def identity(value, length, message):
    require(isinstance(value, str) and re.fullmatch(r'[0-9a-f]{' + str(length) + '}', value), message)
    return value


def positive(value, message):
    require(type(value) is int and value > 0, message)
    return value


def exact_replace(text, old, new, label):
    require(text.count(old) == 1, 'Expected one unchanged anchor: ' + label)
    return text.replace(old, new, 1)


def matrix_statuses(text):
    pairs = [(key, status.strip()) for key, status in MATRIX.findall(text)]
    require(len(pairs) == len(dict(pairs)) == 43, 'Main acceptance matrix must contain exactly 43 unique rows')
    return dict(pairs)


def retained(row):
    name = row['file']
    require(isinstance(name, str) and name.startswith(LEDGER + '/') and '\\' not in name,
            'Supporting evidence must be inside the finalized G ledger')
    relative = Path(name)
    require(not relative.is_absolute() and all(part not in ('.', '..') for part in relative.parts),
            'Unsafe supporting evidence path')
    path = PROGRESS / relative
    require(path.is_file() and not path.is_symlink() and path.resolve().is_relative_to((PROGRESS / LEDGER).resolve()),
            'Missing or redirected supporting evidence: ' + name)
    raw = path.read_bytes()
    require(len(raw) == row['bytes'] and sha256(raw).hexdigest() == row['sha256'],
            'Supporting evidence bytes changed: ' + name)
    return raw


def read_context():
    require(REPORT.is_file() and not REPORT.is_symlink(), 'Final G readback is not available; no documents changed')
    report_raw = REPORT.read_bytes()
    report = json.loads(report_raw)
    require(report.get('schema') == 'pianino.studio3187.block-g-readback.v1'
            and report.get('passed_for_stated_scope') is True
            and report.get('status') == 'passed_for_stated_scope', 'Final G scope has not passed')
    require(report.get('date') == '2026-12-19' and report.get('timezone') == 'Europe/Moscow'
            and report.get('repository') == 'joker1228550/Pianino-Autoplay', 'Wrong dated project readback')
    app, setup = report['application'], report['final_setup']
    app_sha = identity(app['commit'], 40, 'Missing exact application SHA')
    setup_sha = identity(setup['commit'], 40, 'Missing exact setup SHA')
    runs = (app['rust_run'], app['native_run'], setup['run'])
    for run, commit in zip(runs, (app_sha, app_sha, setup_sha)):
        positive(run['id'], 'Missing run ID')
        positive(run['run_attempt'], 'Missing run attempt')
        require(run['head_sha'] == commit and run['status'] == 'completed'
                and run['conclusion'] == 'success', 'A required workflow has not succeeded on the exact source')
    rust_run, native_run, setup_run = (run['id'] for run in runs)
    for artifact, run, commit in ((app['artifact'], runs[1], app_sha),
                                 (setup['proof_artifact'], runs[2], setup_sha),
                                 (setup['kit_artifact'], runs[2], setup_sha)):
        require(artifact['api_matched'] is True and artifact['zip_crc_and_safe_paths'] is True
                and artifact['run_id'] == run['id'] and artifact['head_sha'] == commit,
                'Artifact is not verified against its exact completed run')
    portable = app['portable']
    identity(portable['sha256'], 64, 'Missing exact Portable SHA-256')
    require(portable['rebuilt_identical_members'] == 8 and portable['checked_internal_sha256'] == 7
            and len(portable['files']) == 8, 'Portable byte readback is incomplete')
    pins = setup['application_pins']
    require(pins['A'] == dict(commit='68a1af1e2d9355ea6c19e3118acf8fdf899534a6',
                portable_sha256='5a792d51c9a0409d530fdaddfeb12904d26046bfc237e6b5825b6f365e684fc6',
                run_id=50495024874, run_attempt=1, sequence=8), 'Setup A is not the verified block-F Portable')
    require(pins['B'] == dict(commit=app_sha, portable_sha256=portable['sha256'], run_id=native_run,
                run_attempt=runs[1]['run_attempt'], sequence=9), 'Setup B is not the verified G Portable')
    require(setup['independent_mechanical_readback_equal'] is True
            and setup['playback_setting_exact_bytes_retained_in_eight_snapshots'] is True
            and setup['setting_applied_by_setup_claim'] is False, 'Setup preservation scope differs')
    setup_summary = setup['summary']
    require(setup_summary['passed'] is True and setup_summary['profile_files'] == 6
            and setup_summary['profile_snapshots'] == 8 and setup_summary['playback_setting_preserved'] is True,
            'The six-file setup preservation evidence is incomplete')
    require(setup_summary['application_commits'] == {slot: pins[slot]['commit'] for slot in 'AB'},
            'Setup summary is detached from its pinned application pair')
    readiness = report['readiness']
    for key, expected in dict(software_readiness_estimate_percent=93, previous_estimate_percent=93,
            main_matrix_rows=43, active_routes=42, fully_accepted_routes=0,
            complete_acceptance_statuses_unchanged=True).items():
        require(readiness.get(key) == expected, 'Readiness must remain 93% and 43/42/0: ' + key)
    limits = report['limits']
    for key in ('public_release_accepted', 'ordinary_setup_channel_configured', 'publisher_trust_accepted',
                'new_full_user_corpus_test', 'user_playlist_65_plus_90_modified',
                'physical_windows_10_11_owner_acceptance', 'physical_midi_audio_game_acceptance',
                'actual_virtual_cable_acceptance', 'os_high_contrast_and_narrator_acceptance',
                'physical_monitor_dpi_acceptance', 'full_neon_ui_acceptance',
                'legacy_managed_text_bridge_compatibility_accepted', 'p09_or_game_repeat_accepted_by_this_block',
                'all_source_audition_routes_native_accepted', 'main_background_focus_policy_changed',
                'forced_finish_used_for_repeat', 'queued_worker_uia_modal_race_experiment'):
        require(limits.get(key) is False, 'An open scope was promoted: ' + key)
    supporting = {row['file']: row for row in report['supporting_files']}
    require(len(supporting) == len(report['supporting_files']), 'Duplicate supporting evidence path')
    native = app['native_sections']['playback_repeat']
    receipt_row = supporting[LEDGER + '/playback-repeat-receipt.json']
    receipt = json.loads(retained(receipt_row))
    require(receipt['schema'] == 'pianino.playback-repeat.native.v1' and receipt['commit'] == app_sha
            and receipt['passed'] is True and receipt['main_window_bound'] is True
            and receipt['diagnostic_only'] is False, 'Repeat receipt is not the final native acceptance route')
    require(receipt_row['sha256'] == native['receipt']['sha256']
            and receipt_row['bytes'] == native['receipt']['bytes'], 'Published repeat receipt differs from app readback')
    summary = native['summary']
    require(summary['passed'] is True and summary['commit'] == app_sha
            and summary['main_window_bound'] is True and summary['native_acceptance'] is True,
            'Repeat summary is not bound to the final native run')
    counts = dict(observations=len(receipt['observations']), sources=len(receipt['source_files']),
                  commands=len(receipt['commands']), panels=sum(row.get('panel') is not None for row in receipt['observations']),
                  app_pngs=len(app['captures']), setup_pngs=len(setup['captures']))
    for key, field in (('observations', 'observations'), ('sources', 'source_files'), ('commands', 'commands')):
        require(counts[key] == native[field] == summary[field], 'Repeat counts disagree: ' + key)
    require(counts['observations'] >= 70 and counts['panels'] >= 22 and counts['sources'] >= 77
            and counts['app_pngs'] == summary['captures'] == 6 and counts['setup_pngs'] == 8
            and native['clean_exits'] == receipt['clean_exits'] == summary['clean_exits'] == 3,
            'Required bounded G coverage is incomplete')
    for key in ('saved_default_only', 'restart_no_autoplay', 'queue_independent', 'training_independent'):
        require(summary.get(key) is True, 'Repeat contract missing: ' + key)
    require(summary['fixture_clocked_output'] is True and summary['physical_sound'] is False
            and summary['physical_game'] is False and summary['production_acceptance'] is False,
            'Repeat proof exceeds its fixture scope')
    visual = report['visual_review']
    count = counts['app_pngs'] + counts['setup_pngs']
    require(visual['completed'] is True and visual['root_view_image_count'] == visual['independent_view_image_count'] == count
            and visual['application_pngs'] == counts['app_pngs'] and visual['setup_pngs'] == counts['setup_pngs']
            and visual['original_png_bytes_preserved'] is True and count == 14, 'The 14 actual PNG reviews are incomplete')
    for section in (app, setup):
        require(section['visual_review_complete'] is True, 'A visual review remains incomplete')
        for frame in section['captures']:
            require(frame['root_reviewed'] is True and frame['independently_reviewed'] is True,
                    'An image was not reviewed by both reviewers')
            row = supporting[frame['published_file']]
            require(row['sha256'] == frame['sha256'] and row['bytes'] == frame['bytes'], 'Image binding differs')
            retained(row)
    require(report['rust_ci']['all_four_jobs_success'] is True
            and report['rust_ci']['focused_tests_excluded_from_workspace_totals'] is True,
            'Rust workspace evidence is incomplete')
    profiles = report['rust_ci']['workspace_profiles']
    for operating_system in ('windows', 'linux'):
        for mode in ('debug', 'release'):
            totals = profiles[operating_system][mode]
            require(totals['complete'] is True and totals['failed'] == 0, 'Incomplete or failed workspace profile')
            for key in ('passed', 'groups'):
                positive(totals[key], 'Missing workspace total: ' + key)
            require(type(totals['ignored']) is int and totals['ignored'] >= 0, 'Invalid ignored-test count')
    numeric = json.loads(retained(report['numeric_review']['report']))
    require(report['numeric_review']['passed'] is True and numeric['passed'] is True
            and numeric['source_commit'] == app_sha and numeric['four_summary_commits_match'] is True
            and len(numeric['summaries']) == 4, 'The four numerical readbacks are incomplete')
    require(NEXT in supporting, 'The next pause-gap review has not been retained')
    retained(supporting[NEXT])
    return dict(report=report, report_raw=report_raw, app=app_sha, setup=setup_sha, rust=rust_run,
                native=native_run, setup_run=setup_run, pins=pins, portable=portable,
                counts=counts, summary=summary, setup_summary=setup_summary, profiles=profiles)


def render(context, originals):
    app, setup = context['app'], context['setup']
    rust, native, setup_run = context['rust'], context['native'], context['setup_run']
    c, s = context['counts'], context['setup_summary']
    repeat = context['summary']
    app_link = f'[`{app[:7]}`]({GITHUB}/commit/{app})'
    setup_link = f'[`{setup[:7]}`]({GITHUB}/commit/{setup})'
    run_links = (f'[Rust {rust}]({GITHUB}/actions/runs/{rust}) и '
                 f'[Windows / Portable {native}]({GITHUB}/actions/runs/{native})')
    pair = f'A=`{context["pins"]["A"]["commit"][:7]}` / sequence {context["pins"]["A"]["sequence"]} → B=`{app[:7]}` / sequence {context["pins"]["B"]["sequence"]} → A'
    table = ['| Стенд | Профиль | Passed | Failed | Ignored | Группы |', '|---|---|---:|---:|---:|---:|']
    for operating_system, label in (('windows', 'Windows'), ('linux', 'Linux')):
        for mode in ('debug', 'release'):
            totals = context['profiles'][operating_system][mode]
            table.append(f'| {label} | {mode.title()} | {totals["passed"]} | {totals["failed"]} | {totals["ignored"]} | {totals["groups"]} |')
    totals_table = '\n'.join(table)
    current = f'''19.12.2026 подтверждён [блок G: повтор прослушивания композиции и выделенного фрагмента](rust/progress/{LINK}). Проверенное приложение — {app_link}; {run_links} — **SUCCESS**. Format, Clippy и четыре численных сверки пройдены. Полные workspace-итоги из readback; дополнительные focused-тесты в эти числа не включены:

{totals_table}

«Повтор прослушивания» по умолчанию выключен. Панель Neon отделяет черновик от сохранённого значения: Save/Cancel/Reset, явное предложение legacy `LoopEnabled`, проверка изменившегося профиля и исходного review перед записью. Настройка фиксируется только до нового Start. Повтор использует захваченные композицию и границы фрагмента; следующий проход начинается после естественного опустошения вывода, без принудительного Finished. Pause сохраняет позицию, Stop отменяет текущий запуск и дальнейшие проходы; изменение сохранённого значения не переключает уже запущенное прослушивание. Сохранение и повторный запуск приложения музыку не запускают.

Native Windows: **{c['observations']} наблюдений, {c['panels']} состояний панели, {c['commands']} UIA-команд, {c['sources']} исходников и {c['app_pngs']} PNG**; три процесса завершены штатно. Проверены обычные Toggle/Space/Tab, отказ disabled-флажка и действий отключённого владельца, свежие отказы записи/CAS и неизменность исходных MIDI. Зафиксированы {repeat['ordinary_cycles']} завершённых прохода композиции и {repeat['selected_cycles']} выделенного фрагмента; счётчики включают первый проход на управляемом звуковом стенде. Это не измерение слышимого звука или внешней игры. Существующая политика фокуса сохранена: обычное главное прослушивание продолжает работу в фоне; предпрослушивание исходника останавливается при потере фокуса. Очередь, тренировки и P09 имеют отдельные правила; игровой повтор этим блоком не принят.

[Точный readback](rust/progress/{READBACK}) подтверждает семь внутренних SHA и совпадение **8/8 файлов** повторной упаковки Portable; SHA-256 архива — `{context['portable']['sha256']}`. [Setup {setup_run}]({GITHUB}/actions/runs/{setup_run}), исходник {setup_link}, прошёл Windows и независимый readback с {pair}. Во всех **{s['profile_snapshots']} снимках сохранены {s['profile_files']} файлов** синтетического профиля, включая точные байты `playback-settings.v1=true`, при обновлении, откате и восстановлении после прерывания. Это проверка сохранности, применение настройки установщиком не заявляется. Лично и независимо просмотрены **{c['app_pngs'] + c['setup_pngs']} PNG**: {c['app_pngs']} приложения и {c['setup_pngs']} setup. Системные полосы прокрутки, значок подтверждения и оставшийся native chrome не объявлены полностью унифицированными.

**Общая программная готовность к единому ручному тесту остаётся ориентировочно 93%.** Это инженерная оценка, не доля принятых требований, не готовность публичного выпуска и не срок. В матрице **43 основные строки / 42 действующих маршрута / 0 полностью принятых**; статусы не повышены. Старый .NET text bridge, оставшаяся совместимость, модель пользовательских пауз/темпа, T18, остальные UI/доступность, производственные Full/Update, канал и доверие издателю, единая физическая проверка Windows 10/11, MIDI/аудио, виртуального кабеля и игры остаются открытыми. Обычный setup — **UNCONFIGURED**. Полноразмерный пользовательский набор не запускался; 65 активных + 90 удалённых записей не менялись. [Следующий блок: паузы и темп](rust/progress/{NEXT}).

### Предыдущая подтверждённая точка · блок F

'''
    result = dict(originals)
    old = originals['RUST_PROGRESS_RU.md']
    require(LINK not in old, 'Block G is already present in the progress entrypoint')
    anchor = '19.12.2026 подтверждён [блок F:'
    require(old.count(anchor) == 1, 'The confirmed F section has moved')
    start = old.index(anchor)
    require(old[:start].rstrip().endswith('## Сейчас'), 'Unexpected current-progress preamble; preserve it manually')
    new = old[:start] + current + old[start:]
    new = exact_replace(new,
        '**Общая программная готовность к единому ручному тесту — ориентировочно 93%, ранее 92%.**',
        '**На этой исторической точке программная готовность оценивалась примерно в 93%, ранее 92%.**',
        'historical F readiness wording')
    old_scope = '3. **Настройки и совместимость:** отдельный повтор текущей композиции/фрагмента, модель пользовательских пауз и связанное изменение темпа, явный перенос прежних значений, реальные профили и документы с правками. Сохранённые legacy Delays уже воспроизводятся; отсутствие редактируемой модели не означает потерю этих задержек. [Разбор следующего блока](rust/progress/studio-3187-20261219-f/next-settings-gap-review.md).'
    new_scope = f'3. **Настройки и совместимость:** модель пользовательских пауз и связанное изменение темпа; полнота повтора для внешнего клавиатурного/игрового исполнения и P09; явный перенос остальных прежних значений, реальные профили и документы с правками. Повтор обычного прослушивания композиции/выделенного фрагмента подтверждён блоком G в указанном ограниченном стенде. Сохранённые legacy Delays уже воспроизводятся; отсутствие редактируемой модели не означает потерю этих задержек. [Разбор следующего блока](rust/progress/{NEXT}).'
    result['RUST_PROGRESS_RU.md'] = exact_replace(new, old_scope, new_scope, 'remaining settings scope')

    old = originals['PIANINO_GOAL_RU.md']
    require(LINK not in old, 'Block G is already present in the goal entrypoint')
    start = old.index('Последняя сверенная программная точка — [блок F]')
    end = old.index('\n\n### История', start)
    goal = f'''Последняя сверенная программная точка — [блок G](rust/progress/{LINK}): сохраняемый повтор обычного прослушивания композиции или выделенного фрагмента, по умолчанию выключенный. Черновик, Save/Cancel/Reset и явный legacy import отделены от нового Start; захваченные границы, естественное завершение прохода, Pause/Stop и отсутствие самозапуска проверены в ограниченном программном стенде. Приложение `{app[:7]}`, точный Portable и setup `{setup[:7]}` прошли обязательные CI и [повторную сверку артефактов](rust/progress/{READBACK}); установка проверена как {pair}, с сохранностью {s['profile_files']} файлов в {s['profile_snapshots']} снимках профиля. Native: {c['observations']} наблюдений / {c['panels']} состояний панели / {c['sources']} исходников; лично и независимо просмотрены {c['app_pngs'] + c['setup_pngs']} PNG. Инженерная готовность к единому ручному тесту остаётся **около 93%**. Это оценка программного объёма; 43 основные строки / 42 действующих маршрута / 0 полностью принятых. Политика фонового прослушивания главного окна сохранена; очередь, тренировки и P09 независимы. Старый .NET text bridge, игровая/физическая приёмка, полный выпуск, производственные Full/Update и доверие издателю открыты; обычный setup остаётся **UNCONFIGURED**. [Следующее направление — паузы и темп](rust/progress/{NEXT}); точные ограничения и история F сохранены в [журнале](RUST_PROGRESS_RU.md).'''
    result['PIANINO_GOAL_RU.md'] = old[:start] + goal + old[end:]

    old = originals['rust/README.md']
    require(LINK not in old and '### Повтор прослушивания\n' not in old, 'Block G README sections already exist')
    start = old.index('### Последняя проверенная сборка\n')
    end = old.index('\n### ', start + 5)
    readme = f'''### Последняя проверенная сборка

[Блок G](progress/{LINK}): приложение {app_link}, [проверенный Portable]({GITHUB}/actions/runs/{native}) и отдельный [setup `{setup[:7]}`]({GITHUB}/actions/runs/{setup_run}). Обновление и возврат проверены с `{context['pins']['A']['commit'][:7]}` / sequence {context['pins']['A']['sequence']} → `{app[:7]}` / sequence {context['pins']['B']['sequence']} → `{context['pins']['A']['commit'][:7]}`; сохранены {s['profile_files']} файлов синтетического профиля, включая настройку повтора. Это программный кандидат: обычный setup остаётся **UNCONFIGURED**, публичный выпуск и физическая приёмка открыты. [Точные хеши, проверки и ограничения](progress/{READBACK}).

### Повтор прослушивания

1. Остановите текущее прослушивание и откройте **«Управление → Данные → Повтор прослушивания…»**. Можно нажать **Ctrl+K**, ввести **«повтор фрагмент»** и открыть найденную настройку.
2. Включите флажок **«Повтор прослушивания»** и нажмите **«Сохранить»**. По умолчанию повтор выключен. Если найден прежний `LoopEnabled`, кнопка **«Прежнее → черновик»** только предлагает его значение; запись происходит после «Сохранить».
3. Закройте панель и запустите композицию обычным **Start / F2**. Для выбранного фрагмента откройте исходник, выделите нужные ноты и включите его прослушивание. Настройка и границы фиксируются для этого нового запуска; изменение выделения отменяет прежнее предпрослушивание, после чего новый фрагмент запускается явно.
4. **Pause / Resume** сохраняют текущую позицию, **Stop** прекращает повтор. **«Отмена»** закрывает панель без записи оставшихся изменений. **«Сбросить»** выключает повтор в черновике; чтобы сохранить это значение, нажмите «Сохранить».

Сохранение настройки и повторный запуск приложения сами по себе не включают музыку. Уже начатое прослушивание сохраняет захваченное значение до Stop и нового Start. Очередь и тренировки управляют своими повторами; эта настройка относится к прослушиванию в Studio и не подтверждает игровой повтор P09. Обычное прослушивание главного окна сохраняет прежнюю работу в фоне; предпрослушивание исходника останавливается при потере фокуса. [Следующее направление разработки — паузы и темп](progress/{NEXT}).
'''
    result['rust/README.md'] = old[:start] + readme + old[end:]

    old = originals['rust/progress/ACCEPTANCE_RU.md']
    require(LINK not in old, 'Block G is already present in acceptance evidence')
    before = matrix_statuses(old)
    require(before == context['report']['readiness']['main_matrix_statuses'], 'Acceptance statuses changed after the final readback')
    require(list(before.values()).count('Снят') == 1
            and not any(status in ('Принят', 'Завершён', 'Полностью принят') for status in before.values()),
            'The 43/42/0 acceptance invariant changed')
    facts = {
        'T09': f'[19.12 · блок G]({LINK}): повтор обычного прослушивания композиции/выделенного фрагмента с захваченными настройкой и границами. Естественное опустошение вывода, Pause/Resume, Stop без позднего прохода, повторный Start, замена документа и отсутствие самозапуска подтверждены ограниченным стендом; native {native} SUCCESS, {c["observations"]} наблюдений. Очередь и тренировки независимы. Внешнее клавиатурное/игровое исполнение, P09 и физическая приёмка остаются открытыми.',
        'T14': f'[19.12 · блок G]({LINK}): в Studio отображается состояние «Повтор»; {c["app_pngs"]} реальных кадров приложения просмотрены, включая меню Данные, обычное и выбранное прослушивание, native-настройку и её отказы. Существующая политика фокуса сохранена: главное прослушивание работает в фоне, предпрослушивание исходника останавливается при потере фокуса. Полная приёмка HUD, физических мониторов и доступности остаётся открытой.',
        'T21': f'[19.12 · блок G]({LINK}): «Повтор прослушивания» выключен по умолчанию; Draft/Save/Cancel/Reset, явный legacy LoopEnabled и CAS исходного review/профиля, restart без автозапуска. Маршрут Данные и поиск «повтор фрагмент» сохраняют 73 прежних назначения; сохранённое значение применяется только при новом Start. Native {native} SUCCESS: {c["observations"]} наблюдений, {c["panels"]} состояний панели, {c["commands"]} UIA-команд, {c["sources"]} исходников, {c["app_pngs"]} PNG. Открыты пользовательские паузы/темп, остальные параметры и полная совместимость.',
        'T23': f'[19.12 · блок G]({LINK}): setup `{setup[:7]}` / {setup_run} SUCCESS, {pair}. Во всех {s["profile_snapshots"]} снимках побайтно сохранены {s["profile_files"]} файлов синтетического профиля, включая playback-settings.v1=true; обновление, откат, recovery/retry и независимый readback подтверждены. Это доказательство сохранности, применение настройки самим setup не заявляется. {c["setup_pngs"]} исходных setup/app PNG просмотрены. Ordinary kit UNCONFIGURED; производственные Full/Update, канал, издатель и физическая приёмка открыты.',
        'T33': f'[19.12 · блок G]({LINK}): новая native-панель Neon использует штатный checkbox BUTTON/UIA, Toggle/Space/Tab и отказ disabled, отклоняет действия отключённого владельца; {c["panels"]} состояний панели и {c["commands"]} UIA-команд в {c["observations"]} наблюдениях. Лично и независимо просмотрены {c["app_pngs"]} PNG приложения и {c["setup_pngs"]} setup; native-панель и основной G UI сняты при 96 DPI. Старый .NET TextRange bridge, Narrator/IME, системная высокая контрастность, физический DPI и оставшийся native chrome открыты.',
    }
    for key, fact in facts.items():
        require('|' not in fact and '\n' not in fact, 'Evidence would damage the Markdown table')
        pattern = re.compile(r'^(\| ' + key + r' \| [^|]+ \| [^|]+ \| )', re.M)
        old, number = pattern.subn(lambda match: match[1] + fact + ' Предыдущие доказательства: ', old, count=1)
        require(number == 1, 'Acceptance row missing: ' + key)
    headline = f'''**Блок G подтверждён 19.12:** [повтор прослушивания композиции/фрагмента]({LINK}), приложение `{app[:7]}`, setup `{setup[:7]}`. Rust {rust}, native/Portable {native} и setup {setup_run} — SUCCESS; [readback]({READBACK}) связывает точные байты, {c['observations']} native-наблюдений, {c['panels']} состояний панели, {c['sources']} исходников и {c['app_pngs'] + c['setup_pngs']} лично и независимо просмотренных PNG. Доказательства T09/T14/T21/T23/T33 дополнены без смены статусов. **43 основные строки / 42 действующих маршрута / 0 полностью принятых; инженерная оценка остаётся около 93%.** Старый .NET bridge, физическая приёмка и производственный выпуск открыты; обычный setup — UNCONFIGURED. [Следующий блок: паузы и темп]({NEXT}).

'''
    title_end = old.index('\n\n') + 2
    old = old[:title_end] + headline + old[title_end:]
    old = exact_replace(old, '**Актуальный блок D · 19.12.2026:**',
                        '**Исторический блок D · 19.12.2026:**', 'historical D headline')
    require(matrix_statuses(old) == before, 'A complete acceptance status was changed')
    result['rust/progress/ACCEPTANCE_RU.md'] = old
    return result


def main():
    context = read_context()
    raw = {name: (REPO / name).read_bytes() for name in TARGETS}
    originals = {name: value.decode('utf-8') for name, value in raw.items()}
    updated = render(context, originals)
    require(set(updated) == set(TARGETS), 'Unexpected write scope')
    require(REPORT.read_bytes() == context['report_raw'], 'Final report changed while rendering')
    for name in TARGETS:
        require((REPO / name).read_bytes() == raw[name], 'Document changed while rendering: ' + name)
        require(updated[name] != originals[name] and updated[name].endswith('\n'), 'Incomplete document edit: ' + name)
    # No mutation occurs before every report, scope and document guard passes.
    changes = []
    for name in TARGETS:
        data = updated[name].encode('utf-8')
        (REPO / name).write_bytes(data)
        changes.append(dict(file=name, before_sha256=sha256(raw[name]).hexdigest(),
                            after_sha256=sha256(data).hexdigest(), bytes=len(data)))
    print(json.dumps(dict(updated=changes, final_report_sha256=sha256(context['report_raw']).hexdigest(),
        source_commit=context['app'], setup_commit=context['setup'], counts=context['counts'],
        main_matrix_statuses_unchanged=True, readiness_percent_unchanged=93,
        tests_or_programs_executed=False), ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()
