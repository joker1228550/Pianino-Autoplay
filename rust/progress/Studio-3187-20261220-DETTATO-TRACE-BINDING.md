# Pianino Studio 3.18.7 · привязка диагностического trace Dettato

20 декабря 2026 года. Исходная точка: [`63b3a8a8`](https://github.com/joker1228550/Pianino-Autoplay/commit/63b3a8a8da5963c0ed1eee5b75c1b459c73a2fdc).
Изменения этого блока ещё должны пройти новые ограниченные Windows/Linux-прогоны.
**T18, полный trace обычной сборки и допуск CPU-пакета остаются открытыми.**

## Какой пробел устраняет блок

В [фактическом повторе очереди](Studio-3187-20261220-DETTATO-QUEUE-RESULT.md),
[run 50631633162](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50631633162),
[job 156231513987](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50631633162/job/156231513987),
короткий пример имел полный сохранённый trace. Для 28-секундного MusicNet 2628
в обеих сборках поле `trace_sha256` было `null`. Старое поле равенства trace
сравнивало два отсутствующих значения; отдельное поле полноты trace оставалось
`false`. Это не доказывало совпадение промежуточных значений длинного примера.

Проверенный исходник прежнего запуска —
[`70c6c6bf`](https://github.com/joker1228550/Pianino-Autoplay/commit/70c6c6bf1eef08539319d75561015c8ed47d7d6f).
Его [артефакт 17368593110](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50631633162/artifacts/17368593110)
сохранён как [исходный ZIP](studio-3187-20261220-dettato-queue-result/native-proof.zip):
31 105 байт, SHA-256 `cf0c09584e8abde37890ca750bd007a4935a39eff09895385d897eaa257ae0bb`.

## Реализация и границы доказательства

Вновь используется существующий
[`pianino-frontend-research --native`](../crates/recognition/src/frontend_research_main.rs).
Его политика `FrontendResearchPolicy::Native` выбирает `(false, false)` для
переносимых ветвей, а
[`run_wav_frontend_research`](../crates/recognition/src/dettato/engine.rs)
вызывает общий `run_ranges_inner` с обычной арифметикой, обычным расчётом ударных,
сбором диагностических batch и без durable cache. Дополнительные варианты
ударных при этом не рассчитываются. **Все исходники Rust в этом блоке
сохранены побайтно относительно исходной точки.**

Фактический аргумент диагностического процесса — `--native`; его квитанция
должна содержать `policy="native"`, `dense_kernel="wide"`, `checkpoint=false`,
`writes=false`, `activation=false`. Общая функция `environment()` очищает
унаследованные `PIANINO_DETTATO_*` и задаёт `PIANINO_DETTATO_DENSE_KERNEL=wide`
и `PIANINO_DETTATO_LAYER_PROFILE=1`, как для обычного A/B. Диагностические
executable собираются с `--features frontend-research`; AVX2-вариант получает
`RUSTFLAGS='-C target-feature=+avx2,-fma'`. Linux generic явно использует пустой
`RUSTFLAGS`; Windows generic сохраняет обычную команду сборки без добавления
target-feature. Новая отдельная арифметика не вводится.

Обычные generic/AVX2-процессы сначала заканчивают свои измерения. Затем отдельные
диагностические executable выполняют Native-политику на том же исходном WAV и
закреплённых весах. Они собираются в самостоятельных target-каталогах, поэтому
не заменяют обычные executable. Затраты диагностических запусков не включаются
в измеренные время и память обычного A/B.

[`collect_native_trace`](../baseline/tools/dettato_build_comparison.py) использует
прежний независимый canonical SMF decoder. Реальные MIDI-байты из памяти и
отпечатки музыкальных событий должны совпасть с результатом соответствующей
обычной сборки. До и после исполнения проверяются SHA-256 исходного WAV и
фактически запущенного диагностического executable. Общая проверка состава
моделей сохраняется. Raw MIDI из диагностического stdout не записывается в
доказательства; сохраняются только агрегаты и идентификаторы.

[`dettato_segment_trace.py`](../baseline/tools/dettato_segment_trace.py)
проверяет два сегмента, все шесть batch Transcriber/Evidence/GrouperInput,
принадлежность исходным временным интервалам, количество нот, хэши точных
значений до округления MIDI и итоговый stitched. Каждая стадия ограничена
4 096 строками; запись — 32 секундами. Недостающая стадия, неверный порядок,
иная политика, изменённый источник или иной MIDI отклоняются. Если отдельная
диагностика падает, её причина сохраняется, а предшествующий результат обычного
измерения не теряется.

Версия host-квитанции повышена до `pianino-dettato-host-build-comparison-v2`.
Непустые проверенные хэши обязательны: два `null` больше не удовлетворяют её
`exact_trace`. Старые v1-квитанции читаются с прежним смыслом; переименование
старой квитанции в v2 не допускается.

| Поле или решение для длинного примера | Что подтверждается |
| --- | --- |
| `diagnostic_pre_midi_trace_verified` | Полные агрегаты отдельной диагностической Native-сборки при их фактическом совпадении |
| `full_pre_midi_trace_verified` | Остаётся `false`: промежуточные значения обычного executable этим способом не измерены |
| `ordinary_intermediate_bits_proven` | Явно `false` |
| `candidate_for_independent_replication` | Остаётся `false` без полного ordinary trace |
| Допуск CPU-пакета | Не проходит за счёт совпадения diagnostic trace и округлённого MIDI |

Верхний `trace_complete` описывает наличие отдельной диагностики в области
`trace_scope="diagnostic-native-output-bound"`; это не полнота ordinary trace.

Этот предел проверяют
[`decision`](../baseline/tools/dettato_build_comparison.py),
[`checked_host`](../baseline/tools/dettato_cross_platform.py) и
[`host_gate`](../baseline/tools/dettato_cpu_admission.py).
Совпадающие диагностические trace и MIDI не доказывают все промежуточные биты
другого executable.

## Окончательные локальные проверки

[Python-журнал](studio-3187-20261220-dettato-trace-binding/final-python-tests.log):
**30 тестов, 29 passed, 1 skipped, 0 failed**. Пропущен только Windows-тест
измерения памяти процесса. Проверены повреждение batch/геометрии/идентичностей,
отсутствующий trace, переименование v1 в v2, несовпадение Native-политики и
музыкальных результатов. Отдельный отрицательный пример запрещает полный
ordinary trace и admission при совпадающих diagnostic trace/MIDI, если
`ordinary_intermediate_bits_proven=false`.

Тест orchestration подменяет только исполнение процесса. Настоящие canonical
SMF decoder, отпечатки событий, вычисление метрик, привязка политики и повторная
проверка исходного файла выполняются. Дополнительно подтверждены точный аргумент
`--native`, отсутствие сохранённого raw MIDI и отказ после изменения источника.

[Strict Clippy](studio-3187-20261220-dettato-trace-binding/final-recognition-clippy.log)
для окончательного recognition source, `--all-targets --features frontend-research
-- -D warnings`, прошёл. Исходники Rust соответствуют исходной точке;
`git diff --check` также пройден.

[Повторное чтение реального v1](studio-3187-20261220-dettato-trace-binding/legacy-v1-readback.json)
заново вычислило оба сравнения из исходного ZIP 70c6c6bf. Все поля совпали с
сохранёнными квитанциями. `exact=false` и прежний Windows MIDI 2628 сохранены.
Это чтение старого результата, а не новый расчёт нейросети.

Полный перечень девяти исходных файлов и их контрольных сумм находится в
[source-manifest.json](studio-3187-20261220-dettato-trace-binding/source-manifest.json).
[Локальная сводка](studio-3187-20261220-dettato-trace-binding/local-validation.json)
и [опись доказательств](studio-3187-20261220-dettato-trace-binding/evidence-manifest.json)
относятся только к окончательному Python-варианту. Промежуточный отброшенный
Rust-прототип и его журналы в этот комплект не входят.

## Следующая фактическая проверка

Необходимы два существующих ограниченных маршрута:

- [Windows: очередь и A/B](../../.github/workflows/pianino-dettato-queue.yml).
- [Linux: acoustic/AVX2 A/B](../../.github/workflows/pianino-dettato-acoustic-clock-avx2.yml).

Каждый использует прежние короткий smoke и 28-секундный 2628, добавляя два
диагностических Native-процесса. Требуются реальные шесть batch, исходные
временные интервалы, exact MIDI binding, идентичности обеих групп executable и
сохранённый отказ ordinary admission. Запуск не расширяет музыкальный корпус.
По проверенным path-фильтрам дополнительно запускаются существующий лёгкий
real-review и обычная Rust-матрица; historical-expanded, tick-risk-original и
evaluation с repair-parallel/global-probe эти файлы не запускают.

**Новый original-weight inference ещё не выполнен; Windows/Linux результат
ожидается.** Известный Windows результат 2628 —
`092a3413e1f08ea1c32d01883f609f9aa655ca7c8059b3f6a32f03d2cf56c4ec`,
407 нот; исторический target —
`6d3916024685452d3170a48fe376f29f480c4fa488096efa64f684304a1d9322`.
Прежний [конфликт исторического MIDI и строгого качества](M1-13-Dettato-historical-strict-conflict.json)
и отдельная проблема GM42 на 2382 сохраняются. Никакие пороги, аннотации,
модельные веса, MIDI writer, default arithmetic или automatic dispatch не
изменены. Диагностическое совпадение не закрывает T18 и не разрешает релиз.
