# Pianino Studio 3.18.7: общее решение об инструментах и сохранность MIDI

Дата: 21 декабря 2026 года, Europe/Moscow.

## Исходник и область изменения

Программный исходник этого блока —
[`6c7b031ecc8f96963fa233a53a7d81e9fb2ad0aa`](https://github.com/joker1228550/Pianino-Autoplay/commit/6c7b031ecc8f96963fa233a53a7d81e9fb2ad0aa).
Отдельный
[`3d883110d44274520401cd49fa41bd989ccccaa7`](https://github.com/joker1228550/Pianino-Autoplay/commit/3d883110d44274520401cd49fa41bd989ccccaa7)
меняет только подготовку и запуск threshold CI; код приложения в нём прежний.
Исходники опубликованы в `implementation/neon-studio-20261207`.

Добавлен явный диагностический режим
`--dettato-native-instrument-scope`. Он сохраняет обычный результат распознавания
в запрошенный MIDI, а отдельного кандидата строит из фактически рассчитанных
предсказаний первоначального владельца каждой ноты. Решение decoder/head
принимается для всей последовательности сохранённых событий. Повторный проход
нейросетей AMT/Grouper для этого кандидата не выполняется.

Параметры модели и исходные пороги сохранены. Метод называется
`context-features/source-decision-v1`: признаки остаются контекстными,
область решения расширена до источника. Это не доказательство равенства
признаков whole-source Grouper. Подробный
[контракт](Studio-3187-20261221-INSTRUMENT-SCOPE-CONTRACT.md)
разделяет эти области и обе стадии отказа.

У каждой окончательной ноты сохраняется точная связь с исходной строкой
предсказаний. Наблюдения из пересекающихся фрагментов не увеличивают её вес.
Кандидат меняет только программу GM и название партии; повторных render/stitch
нет. Внутренний контроль проверяет точные `f64`-времена, высоту, velocity,
кратность событий, ударные и счётчики сшивки. Независимый Python reader
дополнительно проверяет реальные MIDI-байты на часах writer — 9600 ticks/sec.
Эта внешняя проверка не объявлена чтением неэкспортированных float bits
или тензоров модели.

Сохранность нот не означает неизменность структуры всего SMF. В первом
измеренном примере после объединения GM число `MTrk` меняется с 4 на 2,
а каналы партий с 0/1/2 на 0. MIDI-времена, высоты, velocity и кратность
сохраняются; число дорожек и маршрутизация каналов не объявлены неизменными.

## Два исправленных крайних случая

**Пустой результат.** Обычный writer не создаёт SMF, если нот нет.
Кандидат теперь получает `no-result`, вместо успешного статуса с пустой строкой
MIDI. Обычный `no_notes`, exit code 3 и отсутствие выходного файла сохранены.

**Неоднозначное объединение одинаковых высот.** В MIDI отпускание ноты не
содержит ID конкретной атаки. Если две партии одной высоты с вложенными
интервалами объединить в одну GM-дорожку, существующий FIFO-reader может
иначе связать начала и концы. Сохранения внутренних структур для доказательства
неизменности MIDI недостаточно. Новый guard проверяет исходник и кандидата
на точных ticks и порядке writer. Неоднозначный вариант получает
`midi-pairing-ambiguity`; ноты не удаляются и не сдвигаются. Совместимые
перекрытия, унисоны и точное касание конца и следующего начала разрешены.

Если неоднозначность уже существует в baseline, отказ происходит до публикации
lineage. Если её создаёт только кандидат, остаётся корректная baseline lineage
без кандидатного MIDI. Эти случаи проверены фактически записанными SMF,
прочитанными библиотекой MIDI и отдельным Python reader.

## Выполненные программные проверки

[Focused run 50722398815](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722398815)
связывает исполняемый файл измерения с точным исходником `6c7b031e`.
Formatter и Clippy всего workspace с `--all-targets -- -D warnings` прошли
на обеих ОС. В каждом debug/release прогоне пакета распознавания —
**195 passed / 0 failed / 15 ignored**, по шесть test targets.
В их составе выполнены все **13 новых Rust controls**.

Локально выполнены **44 Python tests** без пропусков: 25 новых scope/CLI
проверок, десять context-parity и девять partition-report. Тот же набор
прошёл в focused CI обеих ОС. Отдельно прошли evaluator self-test и индекс
1017 исходников legacy reference; индекс не объявляется проверкой качества Rust.

[Полная матрица 50722883054](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883054)
того же `6c7b031e` завершилась SUCCESS, включая cross-OS numeric-review:

| ОС | Debug: passed / failed / ignored | Release: passed / failed / ignored |
|---|---:|---:|
| Linux | 2344 / 0 / 33 | 2344 / 0 / 33 |
| Windows | 2636 / 0 / 38 | 2636 / 0 / 38 |

В каждой ячейке полный workspace, 50 test targets. Focused-тесты входят
в эти числа, а не прибавляются к ним. Отдельно вызванные ignored numeric probes
также не увеличивают указанные workspace totals. Ignored не засчитаны
выполненными. Numeric-review проверяет свои численные контроли, не нейросетевое
качество этого нового кандидата.

### Реальная проверка раннего отказа CLI

На каждой ОС выполнены три процесса собранного CLI без каталога моделей:

| Вход | Наблюдаемый результат |
|---|---|
| 129 секунд | `source-limit` до загрузки моделей |
| 1 секунда и несовместимый probe | `incompatible-probe` до загрузки моделей |
| Ровно 128 секунд без probe | Допуск source preflight, затем ожидаемый отказ отсутствующего каталога моделей |

Ни один процесс не создал MIDI, `.partial`, каталог моделей или успешную
scope/model-ready квитанцию. Root отдельно скачал три артефакта, проверил
их ZIP SHA-256 и состав, исходный commit, WAV, stdout/stderr и результаты
всех шести процессов. Реальные байты Linux host сверены с его host receipt.
Windows host hash взят из CI receipt: отдельного Windows CLI executable
в этих трёх артефактах нет. Полные связи сохранены в
[независимом readback](Studio-3187-20261221-INSTRUMENT-SCOPE-NATIVE.json).
Один быстрый Windows процесс записал elapsed `0.0`; это сохранено без
заявления о скорости. Preflight не является performance benchmark.

## Измерение на исходных весах

[Run 50722398815](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722398815),
[measure job 156518673029](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722398815/job/156518673029),
завершился **SUCCESS**: `MEASUREMENT_PASS` и `STRICT_CANDIDATE_PARITY_PASS`.
Все три заранее закреплённых примера измерены; отказов кандидата нет.
Использованы восемь неизменённых model/config assets и upstream
`097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a`.

| Синтетический пример | Ноты | Совпадение GM с whole-source upstream до | После общего решения | Изменено назначений |
|---|---:|---:|---:|---:|
| three-segments-22k, 33,5 с | 7 | 3/7 | **7/7** | 4 |
| disjoint-timbres-22k, 21 с | 6 | 6/6 | **6/6** | 0 |
| dual-timbres-22k, 21 с | 12 | 12/12 | **12/12** | 0 |

Pitch onset/offset F1 и GM onset/offset F1 кандидата относительно upstream
равны 1,0 во всех трёх случаях. Это соответствие при существующих допусках
сравнения, не побайтное равенство с upstream: например, у первого случая
onset MAE 1,438 мс и offset MAE 8,682 мс. Времена и velocity между baseline
и кандидатом не изменились. Стыки сохранили непрерывные ноты и соседние атаки;
на трёхсегментном примере проверены обе границы — 16 и 32 секунды.
Никакие пороги оценки не ослаблены, примеры не исключены.

Один source decision на каждом примере использует соответственно 7, 6 и 12
owned rows, хотя локальные контексты содержат 11, 9 и 22 captured rows.
Обработка пересечений не удваивает вклад одной ноты. У первого примера
четыре GM меняются с 71/80 на 68; два других кандидатных MIDI побайтно
совпадают со своими baseline. Отдельный обычный процесс на dual-timbres
дал тот же MIDI SHA-256, что baseline внутри экспериментального режима.
Его dense kernel явно закреплён по фактически выбранному `split`,
а не объявлен процессом с буквально той же средой калибровки.

**Качество по разметке не принято.** GM onset F1 относительно аннотированных
исходных тембров остаётся **0 во всех трёх примерах**, у upstream тоже.
У первого примера исчезло ложное разделение одной партии на три; однако
disjoint/dual по-прежнему объединяют две исходные партии в одну
(9 и 36 ошибочно объединённых пар нот). Это исправление области принятия
решения и совместимости с upstream, а не подтверждённое распознавание
реальных инструментов. `accepted`, `promoted`, `real_recordings_accepted`,
`release_accepted` и `production_default_changed` остаются `false`.

### Фактически измеренные затраты

| Пример | Native baseline + candidate, с | Peak RSS native, KiB | Upstream, с | Peak RSS upstream, KiB |
|---|---:|---:|---:|---:|
| three-segments-22k | 275,417 | 501 752 | 123,381 | 1 814 340 |
| disjoint-timbres-22k | 171,358 | 461 088 | 81,811 | 1 690 952 |
| dual-timbres-22k | 171,266 | 461 096 | 82,808 | 1 690 872 |

Это полные процессы с загрузкой моделей и диагностикой на данном runner.
Native использовал calibrated `split` и worker cap 4, reference — две
BLAS/OMP нити. Поэтому эти результаты не являются нормированным CPU benchmark.
Общее native время трёх примеров — 618,041 с на 75,5 с аудио, RTF 8,186;
upstream — 287,999 с, RTF 3,815. Ускорение приложения этим не заявлено.
Отдельный обычный dual-процесс: 171,594 с и 461 096 KiB; это один контроль,
не повторная статистическая оценка накладных расходов.

Всего выполнено семь inference-процессов: три upstream, три scope и один
ordinary. Partition/global/context probes в этот measurement не добавлялись.
Фактическая отмена работающей модели в этом запуске не измерялась;
ограничение timeout не считается доказательством cooperative cancellation.

Артефакт [17405264711](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722398815/artifacts/17405264711)
содержит 56 файлов; ZIP — **82 168 байт**, SHA-256
`086ae23cbcddc3117610d7426a8df9398f3a9f00cd94658f0f8fa3a8a150e6d6`.
Root проверил размер, digest, безопасные пути и привязку `host.json`
к тем же фактическим Linux executable bytes, что прошли native readback.
Полный неизменённый
[measurement JSON](Studio-3187-20261221-INSTRUMENT-SCOPE-MEASURE.json)
сохранён в репозитории: 129 087 байт, SHA-256
`3fb5cc9378d76d5735903f965374631c43788fcc4366aab5d1beb1d2a0879f74`.

Второй reader разобрал все семь SMF отдельным FIFO-parser на Python stdlib,
без проектных `validate_scope`, SMF reader и `compare`: 25 baseline,
25 candidate и 12 ordinary событий. Он независимо пересчитал метрики и
проверил raw stderr / `midi_hex`, владельцев, покрытие окон и точную MIDI
идентичность всех 25 нот. Его 1351 проверки структуры и согласованности
не прибавляются к числу unit-тестов. В этой когорте нет drum-нот;
равенство пустых drum-наборов не объявляется нейросетевой приёмкой ударных.
Веса и исходные WAV отсутствуют в diagnostic ZIP: их pins проверены
в CI, а при внешнем чтении сверена согласованность квитанций. Фактический
Linux executable root прочитал из отдельного same-run host artifact.

## Portable и интерфейс

[Основной Windows M0/Portable 50722883114](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883114)
на точном `6c7b031e` завершился **SUCCESS**. Пройдены native UI, распознавание
и independent Ready, переносы, восстановление редактирования после сбоев,
штатный банк, архивы и версии, text reflow, MIDI output, учебные попытки,
настройки обновления, упаковка и запуск непосредственно из извлечённого ZIP.

[Artifact 17405794526](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883114/artifacts/17405794526):
**80 245 202 байт**, SHA-256
`3b194affb2f1e4dae73737f13ad196320bfdfad96f941b19f5542fdb69eeb131`.
Внутренний Portable — **29 562 620 байт**, SHA-256
`6de9a7b2ccd9b12544ad997ec95e42f861b5166dfe1aff223f7f9f91647f0bf6`.
Root независимо проверил внешний ZIP, все **15 файлов и 14 checksum-строк**,
`build.json`, исходник, реальные байты Studio, profile worker, банка и шрифтов.
Portable содержит `pianino-profile.exe`; отдельного `pianino-recognize.exe`
в нём нет. Поэтому эта проверка не переименована в независимый hash
Windows standalone CLI из focused run.

Чтение фактических доказательств извлечённого пакета подтвердило **два процесса,
два чистых завершения, 22 UIA-команды**, сохранение масштаба текста между
запусками и профиль вне bundle. Повторный независимый Portable reader и
Options/Ready reader прошли над сохранёнными данными без запуска PE в Linux.
Дополнительное локальное чтение bank proof не завершалось из-за отсутствующего
в sparse checkout исторического `Release3187/native.py`; его native CI PASS
сохранён отдельно и не объявлен локально повторённым.

Root просмотрел все три `home_125`, `studio_125`, `source_125` PNG:
**880×520, 96 DPI, текст приложения 125% — PASS**. Управляющие подписи
читаемы, блокирующих перекрытий нет. Компактная строка metadata Studio
сокращена многоточием. Это визуальная проверка этих трёх кадров, не физическая
приёмка всех DPI, Narrator, устройства воспроизведения или игры.
Пакет остаётся unsigned, `release_accepted=false`.

## Существующие регрессионные маршруты и исправление CI

Первый threshold run
[50722883099](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883099)
на `6c7b031e` завершился FAIL **до inference**: Windows checkout упёрся
в длинное имя исторического proof-файла, а Linux sparse checkout не включал
`Release3187Upgrade/Current/signed.rs`, необходимый formatter.
Workflow-only `3d883110` включает longpaths до checkout, добавляет
нужный каталог в обе sparse-выборки и запускает проверку при изменении
самого workflow. Условия оценки, команды модели, веса и пороги сохранены.

Исправленный
[threshold run 50723271677](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50723271677)
на `3d883110` завершился **SUCCESS** в Linux, Windows и cross-OS review.
В каждом случае `original_midi_unchanged=true`: MusicNet 2382 — 414 нот,
2416 — 284. Это воспроизводимость исходного результата на каждой ОС.
Между ОС MIDI 2382 по-прежнему различаются; MIDI 2416 одинаковы.
В каждом случае обнаружено одно различие диагностического агрегата
`offset_peak_below` в segment 1 / slot 2; onset buckets и число сохранённых
нот совпадают. Причина межплатформенного расхождения этим не доказана.
Strict music quality, heldout и Release не приняты.

[Durable queue 50722883057](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883057)
завершился SUCCESS в **push build-and-parser-only** области: harness self-test,
7 segment-trace tests, 7 build-comparison tests и три release host builds.
Inference/interrupted resume/AVX2 ветки пропущены по исходному условию
`workflow_dispatch/run_inference`; это не новая численная приёмка очереди.

В [original CPU run 50722883074](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883074)
ветка `repair-parallel` прошла. На двух примерах same-runner repair exact;
pitched-smoke совпал с upstream 2/2, sampled-dusk — 28 совпадений из 30
native/28 reference, с двумя лишними нотами и onset/offset F1 0,965517.
У sampled-dusk относительно независимой MIDI-разметки onset совпал 30/30,
offset F1 остался 0,666667. Короткие host-примеры не вызвали параллельный
dispatch (`worker_counts=[1]`); это не доказательство ускорения всего host.
Отдельные четырёхпоточные microbench и context-index probes сохранили exact.

[Historical expanded 50722883056](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883056)
также завершился SUCCESS как измерение и чтение результатов на обеих ОС,
но его **`additional_strict_gate=false`**. Ordinary native для MusicNet 2382
и 2416 точно воспроизведён на Linux и Windows (`native_reproduced_both=true`).
Для 2416 все дополнительные historical-policy predicates проходят.
Для 2382 на Windows отдельный прежний historical-log кандидат не проходит
`candidate_historical_exact`, `identity_except_offset` и `quality_nonregression`.
Это другой эксперимент, не новый instrument-scope кандидат.

Три малых diagnostic ZIP (expanded Windows/review и repaired threshold Windows)
прочитаны независимо с проверкой размера и SHA-256. Historical-log MIDI 2382
имеет SHA-256 `d5e3ed0c64ea7f3f7fb8008a46e1204b6545c76356d2212ef3033599a4158300` —
точно такой же `previous_midi_sha256` в прошедшем threshold comparator,
привязанном к прежнему `b154055d4909c3dc97d0b49868328d282d45abe3`.
Совпали также fingerprints, quality и trace. Это цепочка через сохранённый
предыдущий результат и проверенный CI comparator; старый ZIP root/reader
заново не скачивал. Новый ordinary regression этим не обнаружен.

У historical-log кандидата 2382 число нот 414 и canonical fingerprints без
program совпадают с ordinary native, но изменены GM и маршрутизация.
Такие мультимножества не объявлены доказательством уникальной связи 1:1.
Для GM42 onset F1 ухудшается с 0,227074 до 0,224299, offset F1 — с 0,139738
до 0,130841; offset MAE растёт с 85,463 до 91,909 мс. Кандидат не повышен.
Численная или CPU-причина не назначена без доказательств.
Третья запись 2628 взята из прежних immutable proofs, поэтому same-commit
full-three-recording gate, heldout, full T18 и Release остаются false.

Последняя ветка прежнего `global-probe`,
[job 156518972612](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883074/job/156518972612),
завершилась **FAIL строгого whole-composition gate**. Все три случая реально
измерены, процессы завершились с exit 0 без timeout; стыки прошли. Actual case
records показывают прежний результат ordinary baseline: pitch **7/7**,
whole-source GM **3/7** для three-segments, контроли **6/6 и 12/12**.
Все семь pre-merge контекстов совпали с upstream на тех же контекстах;
все четыре full-source расхождения снова воспроизведены upstream при
контекстном запуске. Сравнение с synthetic truth остаётся **0/7, 0/6, 0/12**.

Baseline MIDI SHA-256 всех трёх случаев точно совпали с baseline нового
instrument-scope measurement. Поэтому новый candidate PASS **не переименовывает
старый ordinary FAIL в PASS** и не меняет его gate. Это проверенные разные
режимы: новый общий decoder/head явно включается, производственное поведение
остаётся прежним. В старом прогоне не возникло нового сбоя inference;
сохранился существующий отказ дискретной совместимости инструментов.

[Global artifact 17407281551](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883074/artifacts/17407281551):
**198 807 байт**, SHA-256
`22de632778150ad38282e3cf3ae33c8a1f1bca41740b860e7f234ed4f111fb9d`.
Первоначальные и окончательные статусы, прочитанные артефакты и области
каждой проверки сведены в
[машинный интеграционный отчёт](Studio-3187-20261221-INSTRUMENT-SCOPE-RESULT.json).

### Сохранённая история исправлений этого блока

Первый source `02b6522c` прошёл полные Linux/Windows workspace tests,
но [run 50720700751](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50720700751)
остановился на formatter, поэтому измерение модели в нём не выполнялось.
Применён точный patch закреплённого rustfmt. В `fd23e3a2` добавлены оба
MIDI guard и настоящий CLI preflight; его
[50722183047](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722183047)
выявил ещё четыре форматных переноса в новых тестах. Windows job этой
промежуточной ревизии был отменён при замене исходника, а не засчитан PASS.
Финальный `6c7b031e` содержит только этот formatter correction поверх
`fd23e3a2`; затем заново прошли обе native ОС и полная matrix.
Первоначальные FAIL не удалены и не переименованы в успешные проверки.

## Ограничения и приёмка

Известный источник длиннее 128 секунд и несовместимые probe/replay параметры
отклоняются до загрузки модели. Динамический отказ сохраняет обычный результат;
для пустого обычного результата выходной файл по-прежнему не создаётся.
Разные tuning ratio, неполная связь владельцев и разреженное отображение окон
не маскируются под успешного кандидата.

Предел 64 MiB относится к удерживаемым диагностическим данным с резервом
для владельцев событий. Это не предел RSS всего процесса: обычные модели,
decoder workspace и ограниченная проекция учитываются отдельно. Для режима
установлены также пределы 8 контекстов, 16 384 captured rows, 8192 owned pitched
events и 32 768 window visits. Общая производственная граница обычного
распознавания остаётся 1800 секунд.

Production default, принятие модели и итоговый Release этим блоком не повышены.
Приёмка [§13.4 полного ТЗ](../../RUST_MIGRATION_3.18.7_RU.md) требует своего
заранее закреплённого корпуса не менее чем из **30 размеченных фрагментов**,
разрешённых источников, независимой контрольной части и проверки
качества партий/нот/громкости, стыков и прослушивания. Синтетическое совпадение
с upstream не заменяет эту приёмку.

Следующий предметный development-контроль — все пять уже закреплённых реальных
примеров [URMP Jupiter](../baseline/tools/dettato_urmp_sample.py),
[Spring](../baseline/tools/dettato_urmp_diverse.py) и
[MusicNet 2382/2416/2628](../baseline/tools/dettato_musicnet_mirror.py).
Они ранее участвовали
в разработке и не становятся независимым holdout; пересечение с обучением
на уровне датасета [отмечено для URMP](../baseline/tools/dettato_corpus.py)
и не исключено для MusicNet. Текущий измерительный маршрут
принимает только три pinned synthetic ID, поэтому новый real-development
маршрут должен сохранять отдельный synthetic gate, всю заранее выбранную
когорту, явные отказы и отдельные оценки upstream/annotation. Этот будущий
прогон в результаты настоящего блока не включён.

Полная матрица ТЗ сохраняет **43 строки / 42 действующих маршрута /
0 полностью принятых**. Личный Windows Full и выбранные legacy settings,
физические звук/MIDI/игра, Windows 10/11, Narrator/IME/DPI, длительная нагрузка,
произвольный YouTube URL и production publisher/feed остаются отдельными
открытыми условиями. Ordinary — UNCONFIGURED. Предыдущий Full v2 и личный
music-only результат сохраняют свои исходники и область доказательств.
