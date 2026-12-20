# Pianino Studio 3.18.7 · фактический Native trace Dettato на Windows и Linux

20 декабря 2026 года. Оба прогона относятся к
[`35d693bb`](https://github.com/joker1228550/Pianino-Autoplay/commit/35d693bb8835039b59ce1269c576ac3f4bd619fb).
**Диагностический trace MusicNet 2628 собран и проверен на обеих ОС.
Windows сохранил прежний FAIL исторического MIDI. T18, полный trace обычной
сборки и допуск CPU-пакета остаются открытыми.**

Это фактическое продолжение [блока привязки trace](Studio-3187-20261220-DETTATO-TRACE-BINDING.md).
Новые результаты получены на закреплённых оригинальных весах. Локальный
пересчёт ниже читает сохранённые квитанции и не запускает inference повторно.
Исходники приложения, эталон MIDI, критерии качества и production dispatch
этим отчётом не изменяются.

## Прогоны и сохранённые исходные данные

| ОС | Run / job | Результат | Артефакт |
| --- | --- | --- | --- |
| Linux | [50640617200](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50640617200) / [156259763117](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50640617200/job/156259763117) | SUCCESS | [17372497530](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50640617200/artifacts/17372497530), 15 061 байт |
| Windows | [50640617191](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50640617191) / [156259763160](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50640617191/job/156259763160) | FAILURE, шаг 13 | [17373850379](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50640617191/artifacts/17373850379), 33 335 байт |

Сохранены точные ZIP: [Linux](studio-3187-20261220-dettato-native-trace-result/linux-native-proof.zip)
и [Windows](studio-3187-20261220-dettato-native-trace-result/windows-native-proof.zip).
Их SHA-256 соответственно:

```text
b5060763a40c2ae56e683cb2baec7acd4a9db4bdcaaa967cc06cda943de6453d
0935edad4bc827fe3016fa6fe239289ac0419a7c75de17d617026d7d62b4a406
```

Linux ZIP содержит 5 файлов, 118 850 распакованных байт; Windows — 64 файла,
122 561 байт. [Пересчёт](studio-3187-20261220-dettato-native-trace-result/readback.json)
закрепляет размер и SHA каждого файла внутри архивов. Они содержат агрегаты,
квитанции и синтетический MIDI; реальные записи, их MIDI и веса не включены.
Состояния шагов сохранены в [Linux metadata](studio-3187-20261220-dettato-native-trace-result/linux-run-metadata.json)
и [Windows metadata](studio-3187-20261220-dettato-native-trace-result/windows-run-metadata.json).

У Windows успешно закончились шаги 8–12: фактическое прерывание процесса,
восстановление очереди, точный экспорт, source clock, синтетический музыкальный
стык, проверка маршрута специализированного worker и отказ cross-target
checkpoint. Шаг 13 завершился кодом 1 после полностью собранного A/B:
`complete=true`, `trace_complete=true`, `trace_errors={}`. Единственный false
в сравнении длинного примера — `historical_midi_exact`. Это сохранённое
непрохождение исторического критерия, а не потеря диагностического trace.

## Что именно было исполнено

Обычные `pianino-recognize` generic и AVX2/no-FMA измерены отдельно. Длинный trace
получен самостоятельными `pianino-frontend-research`, собранными с feature
`frontend-research`, в других target-каталогах. На каждой ОС его MIDI SHA и
точные отпечатки событий совпали с соответствующим обычным executable.
Это связывает выходы, но не доказывает все промежуточные биты обычного процесса.

[Фактические команды из журнала](studio-3187-20261220-dettato-native-trace-result/native-command-records.json)
и [исходники прогонов](studio-3187-20261220-dettato-native-trace-result/source-manifest.json)
закрепляют следующие настройки:

- диагностическая команда `--native`, `policy="native"`, `dense_kernel="wide"`;
- `checkpoint=false`, `writes=false`, `activation=false`;
- `ordinary_intermediate_bits_proven=false` во всех четырёх длинных запусках;
- AVX2/no-FMA: `RUSTFLAGS='-C target-feature=+avx2,-fma'`;
- Linux generic явно использует пустой `RUSTFLAGS`; Windows generic использует
  обычную команду сборки без добавления `target-feature`;
- обычный A/B и диагностика используют общий `environment()` с фиксированным
  Wide и очищенными унаследованными `PIANINO_DETTATO_*`.

В [`FrontendResearchPolicy::Native`](../crates/recognition/src/dettato/engine.rs)
ветви переносимой арифметики имеют значения `(false, false)`. Существующий
`run_wav_frontend_research` вызывает общий `run_ranges_inner` с обычными
ударными, сбором batch и без durable cache. Самостоятельная арифметика для
этого блока не добавлена. Проверяемый код сериализации —
[`frontend_research_main.rs`](../crates/recognition/src/frontend_research_main.rs),
проверки привязки — [`dettato_segment_trace.py`](../baseline/tools/dettato_segment_trace.py).
Точные SHA ordinary и diagnostic executable сохранены в исходных host-квитанциях;
они проверяются раздельно.

## Фактическое сравнение MusicNet 2628

Источник обеих ОС — один excerpt `musicnet-2628-10718-1249246`:
44 100 Гц, 1 238 528 кадров, SHA-256
`1c95c433cba47e4ead7719871c3875fc83c02e728efca665026eb4d2c9fdb45e`.
Все поля source proof равны. В каждом запуске получено 407 нот и два сегмента.

| Проверка | Linux generic ↔ AVX2 | Windows generic ↔ AVX2 | Linux ↔ Windows |
| --- | --- | --- | --- |
| MIDI байты | Совпадают | Совпадают | Различаются |
| Исторический MIDI | Совпадает | Не совпадает | Критерий сохранён |
| Полный диагностический trace | Совпадает | Совпадает | Различается |
| Source/core/context | Совпадают | Совпадают | Совпадают |
| Frontend в пределах одной ОС | Совпадает | Совпадает | См. ниже |
| Полный trace обычного длинного запуска | Не доказан | Не доказан | Не доказан |

| Выход | Linux | Windows |
| --- | --- | --- |
| MIDI SHA-256 | `6d3916024685452d3170a48fe376f29f480c4fa488096efa64f684304a1d9322` | `092a3413e1f08ea1c32d01883f609f9aa655ca7c8059b3f6a32f03d2cf56c4ec` |
| Diagnostic trace SHA-256 | `e5c70956c557205d0cf583d859d5f8c09a5e15b2897030d40b5cefa303a1eb3d` | `6afbe795cbd7186afdc402da74a05935932b3dfa7fd13355422e2007cf663600` |

Первый сегмент: core `[0,705600)`, context `[0,882000)`; второй:
core `[705600,1238528)`, context `[529200,1238528)`. В каждом собраны все три
стадии. Здесь «равно» означает точное равенство агрегата IEEE-полей до MIDI
округления в диагностических executable:

| Сегмент / стадия | Нот | Count и lineage | Onsets | Offsets | Confidence |
| --- | ---: | --- | --- | --- | --- |
| 1 / Transcriber | 346 | Равны | Различны | Различны | Различна |
| 1 / Evidence | 345 | Равны | Равны | Различны | Различна |
| 1 / GrouperInput | 345 | Равны | Равны | Различны | Различна |
| 2 / Transcriber | 291 | Равны | Различны | Различны | Различна |
| 2 / Evidence | 290 | Равны | Равны | Равны | Различна |
| 2 / GrouperInput | 290 | Равны | Равны | Равны | Различна |
| Stitched | 407 | Равны | Равны | Различны | Не записывается |

**Первое наблюдаемое расхождение нот в этой диагностике уже есть на выходе
Transcriber обоих сегментов.** Оно предшествует writer. После Evidence
расхождение offsets остаётся в первом сегменте и сохраняется в stitched.
Хэши не раскрывают величину, число различающихся значений или единственную
причину; они не дают основания заменять математические операции.

Отдельный frontend probe имеет собственную область — непаддированные context,
без нейронного trace. В нём исходный/mono/retuned PCM и линейные спектральные
мощности между ОС совпадают. Отличаются tuning bits и lane/grouper log;
retuning не включается на обеих ОС. Это согласуется с прежним наблюдением,
но не доказывает причинность конкретного offset. MIDI projections подтверждают
совпадение routing и всех полей при исключении offset; изменившийся marginal —
только offset. У короткого smoke MIDI совпадает между ОС, raw trace различается.
Поэтому равный MIDI сам по себе не является полным доказательством trace.

## Сохранение обычного поведения и очереди

Независимо прочитан прежний v1 из
[run 50631633162 / artifact 17368593110](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50631633162/artifacts/17368593110),
commit `70c6c6bf1eef08539319d75561015c8ed47d7d6f`,
[точный старый ZIP](studio-3187-20261220-dettato-queue-result/native-proof.zip).
Для обоих примеров и обоих ordinary Windows executable совпадают status,
MIDI SHA, отпечатки событий, historical-флаг и все диагностические поля,
кроме времён стадий/интервалов/layer profiling. Конфигурация, dense dispatch,
segment и stitch receipts сохранены. Старый длинный trace остаётся `null`,
его `full_pre_midi_trace_verified=false`; значение старого v1 не переписано.

[`verify_queue`](../baseline/tools/dettato_cpu_admission.py) повторно связал
generic и specialized workers с фактически измеренными direct hosts, всеми
восемью model pins, CPU route и checkpoint isolation. Обе очереди восстановили
один сегмент и рассчитали один следующий; экспорт совпал с uninterrupted MIDI.
Музыкальный стык относится к **синтетическому** примеру из четырёх нот:
`quality_scope="synthetic-two-segment"`. Это фактическая проверка жизненного
цикла с оригинальными весами, а не приёмка реальных музыкальных записей.

Измерения ordinary процессов, отдельно от diagnostic trace:

| ОС / пример | Generic, с | AVX2, с | Отношение времени | Peak memory AVX2 / generic |
| --- | ---: | ---: | ---: | ---: |
| Linux / smoke | 33,105 | 21,850 | 1,5151 | 0,99908 |
| Linux / 2628 | 254,916 | 166,760 | 1,5286 | 0,99991 |
| Windows / smoke | 42,516 | 23,453 | 1,8128 | 1,00186 |
| Windows / 2628 | 330,250 | 186,484 | 1,7709 | 1,00009 |

Точные неокруглённые значения — в ZIP; это отдельные CI-измерения, без оценки
разброса. Linux метрика — GNU time max RSS, Windows — peak working set с
успешным финальным чтением процесса. Установленный performance gate проходит
в этой паре, но остальные необходимые gates остаются закрыты.

## Независимый пересчёт и оставшиеся границы

[recompute.py](studio-3187-20261220-dettato-native-trace-result/recompute.py)
проверяет неизменность 12 reader-модулей, SHA архивов, source commit и каждого
member; затем выполняет `checked_host`, `verify_instrumented`, `decision`,
`bind_research`, `review_hosts`, `verify_queue` и общий admission reader.
Для обеих ОС внесены по 14 отрицательных изменений в копии реальных квитанций:
**28 из 28 отклонены**. Среди них отсутствие обоих trace, потерянная стадия,
чужой сегмент/контекст/source/binary, иной diagnostic MIDI, неверная политика,
пропавший frontend, завышенная полнота памяти и попытки выставить ordinary
trace либо candidate в true.

```bash
python rust/progress/studio-3187-20261220-dettato-native-trace-result/recompute.py
```

Результат [повторного исполнения](studio-3187-20261220-dettato-native-trace-result/recompute.log)
совпадает с сохранённым JSON. Дополнительных model inference — 0.

Для длинного примера на обеих ОС сохраняются:

```text
diagnostic_pre_midi_trace_verified = true
full_pre_midi_trace_verified = false
ordinary_intermediate_bits_proven = false
candidate_for_independent_replication = false
automatic_dispatch_allowed = false
release_accepted = false
```

Admission reader сохраняет пять препятствий к полноте candidate evidence:
ordinary trace Linux, historical Windows, ordinary trace Windows,
cross-platform MIDI mismatch и отсутствие точных package bytes в этой
readback-папке. Подпись издателя, runtime launch binding и полная T18 также
этими диагностическими квитанциями не подтверждаются.

Новый факт сужает поиск до уже существующих стадий до writer, но не даёт
обоснованного арифметического исправления, которое одновременно сохранит
исторический MIDI и выполнит все исходные музыкальные критерии. MusicNet 2382,
полный held-out, официальная эквивалентность корпуса и физическая музыкальная
приёмка не объявляются закрытыми. Эталон, допуски и критерии оставлены прежними.
