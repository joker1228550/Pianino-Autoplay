# Автономный цикл Pianino · 26 декабря 2026 · 93d0

## Первый объединённый срез

Исходная опубликованная точка — `f201f03`. Сохранены и объединены локальные
изменения до `6664c4d`: типизированная отмена подготовки MIDI/вокала,
передача отмены через чтение и пересчёт PCM, сохранение позднего отказа
декодера после освобождения клавиш, завершение MIDI coordinator при Drop
и отдельный нативный MIDI probe. Изменения прежней рабочей копии не потеряны.

Дополнительно включена независимая проверка `a1eb051`: нулевой source clock
до Start, монотонное время вне подтверждённой перемотки и точный префикс
исходных нот при Stop/Drop/потере фокуса. Девять исходных отказов обнаружены
двумя унаследованными регрессиями; добавлена проверка повторной первой ноты.
Проверка не подменяет Windows ввод синтетическим JSON.

## Проверка точного исходника

`a1eb051fd25b3bbe5f8e2be47827170eb5030dd0`, tree
`041443069ad0f3c5cba7e77361e586ef024d1dfa`:

- Linux workspace: **3091 passed / 0 failed / 86 ignored**, 52 завершённых наборa.
- Windows/MSVC all-target Clippy: PASS с `-D warnings`; это компиляция, не исполнение Windows.
- Python R2: **76/76**.
- Форматирование Rust и `git diff --check`: PASS.
- [Исходные журналы и хеши изменённых модулей](../rust/progress/studio-3187-20261226-autonomous-93d0/cycle1-local/summary.json).

Первые попытки в разреженной рабочей копии не имели compile-time fixture и
`rust/scripts`; после восстановления неизменённых файлов из Git сборка и
контроль повторены. Продуктовый код ради такой ошибки окружения не изменялся.

## Объединённый срез библиотеки, звука и окон

Включены отмена ZIP preflight, snapshot recovery и проверки вложений;
rollback теперь сохраняет файлы, которые успел принять другой экземпляр.
Предварительное прослушивание удерживает первую настоящую ошибку источника
или Reset и присоединяет подготовленный reader даже при раннем Stop.
В распознавании два pipe reader всегда присоединяются; поздний отказ чтения
сохраняется после ранее выбранной отмены или тайм-аута.

Окна распознавания и настроек импорта MIDI освобождают Panel/HFONT вне
синхронных Win32 callbacks. Отложенный layout применяется внешним pump;
ошибка отдельного открытия распознавания также присоединяет установленную
задачу. HWND связан с поколением, поэтому старое завершение не передаётся
новому окну.

Точный Rust subtree среза `0f293cc` прошёл **3125 passed / 0 failed /
86 ignored**, 52 набора, strict Windows/MSVC all-target Clippy и fmt.
Пять проверок нового reader прошли. [Исходные журналы и binding](
../rust/progress/studio-3187-20261226-autonomous-93d0/cycle3-local/summary.json).
[Новый native workflow](native-window-lifecycle-ci.md) исполняет десять
изолированных сценариев и отдельно перечитывает их доказательства на Linux.

Пользователь прямо разрешил публикацию исходников и обезличенных журналов
этой сессии в `implementation/unified-r2-20261226` и запуск Actions.
Первоначальный отказ автоматической проверки сохранён как история в cycle2;
он больше не описывает текущую авторизацию. После отправки требуется
проверить фактические Windows, R2 и Rust результаты именно нового commit.

Первый объединённый срез опубликован как [bf2a81e](
https://github.com/joker1228550/Pianino-Autoplay/commit/bf2a81ec0cc414f2fc3b54309ab933e055d10ad8),
tree `d5328d765b8ec0f5d2e5ba3d1c87df283c940244`, равный локальному `5d14124`.
Фактические [native lifetime](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51931085398),
[bundle](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51931085214),
[migration](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51931085208)
и [signed models](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51931085242)
завершились SUCCESS. Десять native lifetime-сценариев исполнены на Windows;
Windows/Linux/root readback совпали побайтно. В bundle сохранены 911 исходных
файлов и активный профиль, проверены коллизии и preview-before-copy; в migration
сохранены 906 файлов. Полные исходные журналы и API receipts сохранены в
[checkpoint bf2a81e](../rust/progress/studio-3187-20261226-autonomous-93d0/bf2a81e-ci/).

Первый [R2 51931085203](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51931085203)
завершился FAILURE. Основной UI и компактная библиотека отдельно прошли
независимое чтение (34+2 PNG, 3+1 штатных выхода), но executable Assist/MIDI
probe остановился на первом MIDI `pause-seek-complete`. Последний Down
опоздал на 203 frames (~4,6 мс), а на duration=92611 минимальное физическое
удержание ещё не истекло. Общий scheduler воспринял последний кадр как конец
доступных PCM frames и отказал последнему Up: processed=3/4, deadline_failed=true.
Все клавиши всё равно освобождены, helper FINAL получен; ложный Completed
не выдан. Исходный RED и одинаковые отказные Windows/Linux/root reports
[сохранены без подмены](../rust/progress/studio-3187-20261226-autonomous-93d0/bf2a81e-ci/r2-original-failure/summary.json).
Точечное исправление MIDI-only monotonic release tail выполняется отдельно;
предел 90 мс и запрет новых Down после конца сохраняются. Общая
[Rust-матрица 51931085212](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51931085212)
завершилась **6/6 SUCCESS**: Windows debug и release по **3537/0/117 ignored**,
Linux debug и release по **3125/0/86 ignored**. Профили считаются отдельно;
ignored, исторические и повторные проверки в PASS не добавлялись.

## Окончательный результат вокального сеанса

Следующий срез `ccb0a88` включает [явный окончательный исход](
vocal-completion-outcome.md). Completed разрешается после очистки и FINAL,
а принятые конкурентные Stop/UI fault согласуются с одним terminal mutex.
Ошибка, записанная между прежним чтением fault и generation, больше не
превращается в нормальную отмену. Решение фиксируется до записи квитанции;
поздние запросы после этого решения отклоняются. Работа с устройствами,
файловый ввод-вывод квитанции и публикация снимка выполняются вне mutex.

Исходное ошибочное завершение: **3 FAIL / 4 PASS → 7 PASS**. Найденная при
независимом review конкурентная гонка: **1 FAIL / 7 PASS → 16 PASS**.
Объединённый локальный Rust: **3128 passed / 0 failed / 86 ignored**, 52 набора;
Windows/MSVC all-target strict Clippy, fmt, **76** R2 и **5** lifecycle Python
проверок прошли. [Исходные журналы](
../rust/progress/studio-3187-20261226-autonomous-93d0/cycle4-local/summary.json).
Нативное исполнение этого нового вокального среза требует отдельного Windows
прогона его точного опубликованного commit.

## Исправление по фактическому Windows RED

В `aa71cd8` объединено [MIDI final release](midi-final-release.md): отображаемая
позиция ограничена исходной длительностью, а часы дедлайнов продолжают движение
для обязательного последнего Up. Прежний 90 мс deadline применяется к полному
фактическому лагу; Down, восстановление ноты и Shift после конца запрещены.
Pause/Resume сохраняет внутреннюю позицию и её дробную часть. Правила
окончательного consumed-audio кадра остаются прежними.

Шесть настоящих Transport/Driver-регрессий дали **4 FAIL / 2 PASS** на
исходном коде и **6 PASS** после исправления. Executable probe и Python reader
не менялись. R2 дополнительно исполняет эти transport-регрессии на Windows.
Объединённый Rust subtree `53908c8` прошёл **3134 passed / 0 failed /
86 ignored**, Windows/MSVC all-target strict Clippy, fmt и diff check.
[Исходные журналы и binding](
../rust/progress/studio-3187-20261226-autonomous-93d0/cycle5-local/summary.json).
Следующее обязательное действие — повторить фактический R2 на новом
опубликованном дереве и проверить исходные события последнего Up.

Полная M0,
T18/T34, длительность T24, физические звук/MIDI/VAC/игра, Windows 10/11 и
подписанный канал обновлений не объявляются принятыми. Stable не публикуется.
