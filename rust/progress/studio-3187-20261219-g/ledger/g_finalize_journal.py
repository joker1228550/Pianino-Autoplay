"""Fill the G journal only from the completed, source-bound readback."""
from pathlib import Path
import json
import re

BASE = Path('/workspace/scratch/faf6ca846472')
REPO = BASE/'Pianino-Autoplay'
PROGRESS = REPO/'rust/progress'
report = json.loads((PROGRESS/'Studio-3187-20261219-G-READBACK.json').read_bytes())
assert report['passed_for_stated_scope'] is True
app = report['application']
setup = report['final_setup']
native = app['native_sections']['playback_repeat']
summary = native['summary']
portable = app['portable']
visual = report['visual_review']
profiles = report['rust_ci']['workspace_profiles']
assert report['rust_ci']['all_four_jobs_success'] is True
assert report['numeric_review']['passed'] is True
for os_name, count, ignored in (('windows',1925,32),('linux',1742,28)):
    for mode in ('debug','release'):
        p = profiles[os_name][mode]
        assert (p['passed'],p['failed'],p['ignored'],p['groups']) == (count,0,ignored,48)
assert visual['completed'] and visual['root_view_image_count'] == visual['independent_view_image_count'] == 14
assert portable['rebuilt_identical_members'] == 8 and portable['checked_internal_sha256'] == 7
assert setup['summary']['profile_files'] == 6 and setup['summary']['profile_snapshots'] == 8
assert setup['summary']['playback_setting_preserved'] is True
receipt_path = PROGRESS/'studio-3187-20261219-g/playback-repeat-receipt.json'
receipt = json.loads(receipt_path.read_bytes())
assert receipt['passed'] and receipt['commit'] == app['commit']
panels = sum(row.get('panel') is not None for row in receipt['observations'])
s = setup['summary']
neon = s['neon']
prefix = 'studio-3187-20261219-g/'
fields = dict(
    FINAL_STATUS='**Блок G подтверждён в указанной программной границе:** обязательные Rust, Windows / Portable и setup завершились SUCCESS; точные артефакты повторно проверены, 14 финальных PNG лично и независимо просмотрены. Полная приёмка ТЗ и публичный выпуск остаются открытыми.',
    APP_COMMIT=app['commit'], APP_TREE=app['source_tree'], SETUP_COMMIT=setup['commit'],
    RUST_RUN_ID=app['rust_run']['id'], NATIVE_RUN_ID=app['native_run']['id'], SETUP_RUN_ID=setup['run']['id'],
    NATIVE_RESULT=f"**SUCCESS на `{app['commit'][:7]}`.** Новый обязательный сценарий завершён полностью: {summary['observations']} наблюдений, {panels} состояний нативной панели, три штатно завершённых процесса и шесть кадров. По естественным завершениям проверены обычная композиция и source selected audition, включая выбор «Все». Остальные маршруты audition этим нативным сценарием не приняты. Успешны Pause/Resume, Stop, отдельная готовность окна к смене документа, перезапуск без autoplay, отмена/сохранение, отказы изменённого источника и профиля, чужой writer, corrupt/disabled, очередь и обучение. Результат не включает физическое аудиоустройство или игру.",
    REPEAT_COMMAND_COUNT=summary['commands'], REPEAT_SOURCE_COUNT=summary['source_files'],
    REPEAT_OBSERVED_COUNTS=f"{summary['observations']} наблюдений; {summary['ordinary_cycles']} завершённых прохода композиции, {summary['selected_cycles']} фрагмента; {summary['clean_exits']} штатных выхода",
    NATIVE_ARTIFACT_ID=app['artifact']['id'], PORTABLE_BYTES=portable['bytes'], PORTABLE_SHA256=portable['sha256'],
    APP_EXE_SHA256=next(row['sha256'] for row in portable['files'] if row['file']=='Pianino_Studio.exe'),
    APP_SOURCE_COUNT=app['python_sources_checked_before_execution'],
    PORTABLE_RESULT=f"**PASS:** скачанный архив совпал с API по размеру и SHA-256, прошёл проверку CRC и путей. До импорта проверяющих сверены {app['python_sources_checked_before_execution']} Python-файлов с точным Git. Проверены семь внутренних SHA-256; повторная упаковка дала **8/8 побайтно одинаковых файлов**. Сценарии фиксированного и адаптивного режимов в извлечённом ZIP завершились в исходном Windows workflow. EXE локально в Linux не запускался.",
    SETUP_RESULT=f"**SUCCESS, Windows и отдельный Linux readback.** Проверена пара A=`{setup['application_pins']['A']['commit'][:7]}` / sequence 8 → B=`{setup['application_pins']['B']['commit'][:7]}` / sequence 9 → A. Подтверждены установка, обновление, отмена отката, явный откат, прерывание собственного мастера и повтор. High-water после отката остаётся 9. Все шесть файлов профиля, включая точные девять байт настройки true, сохранены в восьми снимках. Выполнены {s['tests']} теста, {neon['uia_commands']} UIA-команд и {neon['keyboard_routes']} клавиатурных маршрутов. Обычный комплект содержит четыре файла; три внутренних SHA проверены, его EXE совпадает с отдельным ordinary helper в proof. Дерево `rust/crates` при подготовке setup не менялось.",
    VISUAL_RESULT='**Фактически просмотрены все 14 финальных PNG:** шесть нового сценария приложения и восемь установки, каждый root и независимым рецензентом. Блокирующих наложений и обрезаний в этих кадрах не найдено. У панелей G и мастера проверены кадры при 96 DPI; проверка шрифтов 100/125/150/200% не подменяет смену физического DPI. Остатки системного оформления мастера, включая светлую полосу прокрутки и значок подтверждения, не объявляются устранёнными.',
    PROOF_LINKS=' · '.join(f'[{name}]({prefix+name})' for name in ('playback-repeat-receipt.json','application-mechanical-readback.json','app-root-visual.json','app-independent-readback.json','setup-mechanical-readback.json','setup-root-visual.json','setup-independent-visual.json','rust-ci.json','numeric-review.json')),
    INTERMEDIATE_HISTORY=(BASE/'g-final-history.md').read_text().strip(),
)
template = (BASE/'g-final-report.concise.template.md').read_text()
assert set(re.findall(r'\{\{([A-Z0-9_]+)\}\}',template)) == set(fields)
for key,value in fields.items():
    template = template.replace('{{'+key+'}}',str(value))
assert not re.search(r'\{\{[A-Z0-9_]+\}\}',template)
(PROGRESS/'Studio-3187-20261219-G.md').write_text(template)
print(json.dumps(dict(journal='Studio-3187-20261219-G.md',source=app['commit'],setup=setup['commit'],fields=len(fields),observations=summary['observations']),ensure_ascii=False))
