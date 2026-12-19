"""Update current block F pointers only after its completed readback exists."""
import json
from pathlib import Path
import re

REPO=Path('/workspace/scratch/faf6ca846472/Pianino-Autoplay')
report=json.loads((REPO/'rust/progress/Studio-3187-20261219-F-READBACK.json').read_bytes())
assert report['passed_for_stated_scope'] is True
app=report['application']['commit']; setup=report['final_setup']['commit']
rust=report['application']['rust_run']['id']; native=report['application']['native_run']['id']
setup_run=report['final_setup']['run']['id']
text_commands=report['application']['native_sections']['accessibility_text']['summary']['commands']
current=f'''19.12.2026 подтверждён [блок F: поиск настроек, доступный текст и Neon-мастер установки](rust/progress/Studio-3187-20261219-F.md). Проверенное приложение — [`{app[:7]}`](https://github.com/joker1228550/Pianino-Autoplay/commit/{app}); [Rust {rust}](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/{rust}) и [Windows / Portable {native}](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/{native}) — **SUCCESS**. В каждом Debug/Release Windows: **1905 passed / 0 failed / 32 ignored**, Linux: **1707 / 0 / 28**, по 48 групп. Format, Clippy и четыре численных сверки пройдены.

Ctrl+K находит команды и существующие настройки по нескольким словам, открывает панели через обычные проверки черновика и сохраняет 73 прежних назначения. Native: 31 наблюдение, 54 UIA-команды, 9 клавиатурных действий, 6 PNG и 64 исходника. Редактор предоставляет нативный COM TextPattern: точный UTF-16, выделение, поиск, прокрутка, события и отказ устаревших диапазонов; {text_commands} фактических команд при 51 обязательной, 11 наблюдений, 54 отказа, 4 PNG и 48 исходников. Старый .NET HUIATEXTRANGE-мост воспроизводимо падает при чтении выделения; его совместимость и внутреннюю причину сбоя не объявлять исправленными по успеху COM-клиента.

[Точный readback](rust/progress/Studio-3187-20261219-F-READBACK.json) подтверждает семь внутренних SHA и совпадение **8/8 файлов** повторной упаковки Portable. [Setup {setup_run}](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/{setup_run}), исходник [`{setup[:7]}`](https://github.com/joker1228550/Pianino-Autoplay/commit/{setup}), прошёл Windows и независимый Linux readback с A=`46f87ad` / sequence 7 → B=`{app[:7]}` / sequence 8 → A. Neon-мастер сохранил native controls: 32 теста, 49 UIA-команд, шесть клавиатурных маршрутов и семь состояний оформления. Лично и независимо просмотрены 10 PNG приложения и 8 setup. Светлая системная полоса прокрутки/значок подтверждения и часть native chrome остаются ограничениями оформления.

**Общая программная готовность к единому ручному тесту — ориентировочно 93%, ранее 92%.** Это инженерная оценка, не доля принятых требований, не готовность публичного выпуска и не срок. В матрице 43 основные строки / 42 действующих маршрута / 0 полностью принятых. Открыты оставшиеся настройки и совместимость, T18, производственные канал и доверие издателю, остальные UI/доступность и единая физическая проверка Windows 10/11, MIDI/аудиоустройств, виртуального кабеля и игры. Обычный setup остаётся UNCONFIGURED. Полноразмерный пользовательский набор не запускался; 65 активных + 90 удалённых записей не менялись.

### Предыдущая подтверждённая точка · блок E

'''
p=REPO/'RUST_PROGRESS_RU.md'; old=p.read_text()
start=old.index('**Продолжается блок F:**')
end=old.index('19.12.2026 подтверждён [блок E:',start)
new=old[:start]+current+old[end:]
e_start=new.index('### Предыдущая подтверждённая точка · блок E')
e_end=new.index('### Предыдущая подтверждённая точка · блок D',e_start)
history=new[e_start:e_end].replace('**Общая программная готовность к единому ручному тесту — ориентировочно 92%, ранее 91%.**',
    '**На этой исторической точке программная готовность оценивалась примерно в 92%, ранее 91%.**')
new=new[:e_start]+history+new[e_end:]
old_list='2. **Доступность Neon:** остальные панели, TextPattern, увеличение текста, высокая контрастность, отключённые native controls и настоящий Narrator.\n3. **Настройки и совместимость:** остальные прежние параметры, реальные профили и документы с правками, актуальный плейлист.'
new_list='2. **Доступность Neon:** совместимость старого .NET text bridge, остальные панели, увеличение текста, высокая контрастность, оставшийся native chrome и настоящий Narrator.\n3. **Настройки и совместимость:** отдельный повтор текущей композиции/фрагмента, модель пользовательских пауз и связанное изменение темпа, явный перенос прежних значений, реальные профили и документы с правками. Сохранённые legacy Delays уже воспроизводятся; отсутствие редактируемой модели не означает потерю этих задержек. [Разбор следующего блока](rust/progress/studio-3187-20261219-f/next-settings-gap-review.md).'
assert new.count(old_list)==1
new=new.replace(old_list,new_list)
p.write_text(new)

p=REPO/'PIANINO_GOAL_RU.md'; old=p.read_text()
start=old.index('Последняя сверенная программная точка — [блок E]')
end=old.index('\n\n### История',start)
goal=f'''Последняя сверенная программная точка — [блок F](rust/progress/Studio-3187-20261219-F.md): поиск команд и настроек, нативный TextPattern редактора и Neon-мастер установки. Приложение `{app[:7]}`, точный Portable и setup `{setup[:7]}` прошли обязательные CI и [повторную сверку артефактов](rust/progress/Studio-3187-20261219-F-READBACK.json); установка проверена как `46f87ad` / 7 → `{app[:7]}` / 8 → `46f87ad`. Инженерная готовность к единому ручному тесту — **около 93%, ранее 92%**. Это оценка программного объёма; финальный выпуск и полная приёмка 42 действующих маршрутов остаются открытыми. Старый .NET text bridge имеет воспроизведённый отказ, обычный setup остаётся UNCONFIGURED. Следующие направления и точные ограничения приведены в [журнале](RUST_PROGRESS_RU.md).'''
p.write_text(old[:start]+goal+old[end:])

p=REPO/'rust/progress/ACCEPTANCE_RU.md'; old=p.read_text()
before=re.findall(r'^\| (T\d{2}) \| [^|]+ \| ([^|]+) \|',old,re.M)
facts={
 'T07':f'[19.12 · блок F](Studio-3187-20261219-F.md): нативный COM TextPattern редактора, UTF-16/графемы, диапазоны, поиск, выделение, прокрутка и события. Windows {native} SUCCESS: 51 обязательная команда, {text_commands} фактических, 11 наблюдений, 54 stale refusal, 4 просмотренных PNG, 48 исходников. Старый .NET text bridge имеет воспроизведённый AccessViolation; Narrator/IME и полная редакторская приёмка открыты.',
 'T21':f'[19.12 · блок F](Studio-3187-20261219-F.md): поиск команд и четырёх направлений настроек, все слова/регистр/ё-е; пустой запрос сохраняет 73 назначения, Enter настройки открывает существующую панель через dirty guard. Windows {native} SUCCESS: 31 наблюдение, 54 UIA-команды, 9 клавиатурных действий, 6 PNG, 7 защищённых файлов, точная готовая партия. Остальные прежние параметры и общая приёмка открыты.',
 'T23':f'[19.12 · блок F](Studio-3187-20261219-F.md): Neon-мастер сохраняет native controls/UIA/клавиатуру, 3 UI-теста и 19 контролов при четырёх размерах шрифта. Setup `{setup[:7]}` / {setup_run} SUCCESS: точные A46/7→B{app[:7]}/8→A, recovery/retry, 32 теста, 49 UIA-команд, 6 клавиатурных маршрутов, 7 состояний оформления и 8 просмотренных PNG. Ordinary kit UNCONFIGURED; производственный канал/издатель/Full и физическая приёмка открыты.',
 'T33':f'[19.12 · блок F](Studio-3187-20261219-F.md): TextPattern через нативный COM подтверждён полным Windows gate; 51 обязательная команда, 54 отказа устаревшим диапазонам и 4 PNG. Поиск настроек: 54 UIA-команды и 6 PNG. Neon setup: 49 UIA-команд, 3 UI-теста, 7 appearance+1 app PNG. Все 18 исходных кадров лично и независимо просмотрены. Старый .NET TextRange bridge, настоящий Narrator/IME/системная высокая контрастность, физический DPI и оставшийся native chrome открыты.'}
for key,fact in facts.items():
 pattern=rf'^(\| {key} \| [^|]+ \| [^|]+ \| )'
 old,n=re.subn(pattern,lambda m:m[1]+fact+' Предыдущие доказательства: ',old,count=1,flags=re.M)
 assert n==1,key
headline=f'''**Блок F подтверждён 19.12:** [поиск, доступный текст и Neon setup](Studio-3187-20261219-F.md), приложение `{app[:7]}`, setup `{setup[:7]}`. Rust {rust}, native/Portable {native} и setup {setup_run} — SUCCESS; [readback](Studio-3187-20261219-F-READBACK.json) подтверждает точные байты и 18 просмотренных PNG. Доказательства T07/T21/T23/T33 дополнены, их состояния не повышены. 43 основных строки / 42 действующих маршрута / 0 полностью принятых. Инженерная оценка подготовки программного кандидата — около 93%; она не означает готовность публичного выпуска.\n\n'''
title_end=old.index('\n\n')+2
old=old[:title_end]+headline+old[title_end:]
assert re.findall(r'^\| (T\d{2}) \| [^|]+ \| ([^|]+) \|',old,re.M)==before
p.write_text(old)

p=REPO/'rust/README.md';old=p.read_text()
needle='### Данные и место\n'
summary=f'''### Последняя проверенная сборка

[Блок F](progress/Studio-3187-20261219-F.md): приложение [`{app[:7]}`](https://github.com/joker1228550/Pianino-Autoplay/commit/{app}), [проверенный Portable](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/{native}) и отдельный [setup `{setup[:7]}`](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/{setup_run}). Обновление и возврат проверены с предыдущей сборкой `46f87ad`. Это программный кандидат: обычный setup ещё не настроен для публичной установки. [Точные хеши, проверки и ограничения](progress/Studio-3187-20261219-F-READBACK.json).

'''
assert old.count(needle)==1
old=old.replace(needle,summary+needle,1)
needle='Совместимость с конкретным экранным диктором и физическая проверка Narrator остаются в общей приёмке.'
replace='Подтверждён нативный COM-клиент UI Automation. У старого .NET-клиента воспроизведён сбой чтения выделения; совместимость с ним, конкретным экранным диктором и физическая проверка Narrator остаются открытыми. [Границы проверки](progress/Studio-3187-20261219-F.md#t07t33--доступное-чтение-выделение-и-прокрутка-текста).'
assert old.count(needle)==1
p.write_text(old.replace(needle,replace,1))
print(json.dumps(dict(updated=['RUST_PROGRESS_RU.md','PIANINO_GOAL_RU.md','rust/progress/ACCEPTANCE_RU.md','rust/README.md'],main_matrix_statuses_unchanged=True),ensure_ascii=False))
