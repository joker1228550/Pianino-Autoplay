# Dettato · независимая сводка MusicNet по исходным записям

15.12.2026. Рабочий кандидат в отдельной ветке `implementation/m1-musicnet-recording-summary-20261215`.
Родитель: `3e7bf68c8b497255c9f5fcb557a42f96457698fe` (M1.193). Владелец сообщил о подготовке M1.194–M1.198 в предыдущем сеансе, однако на проверенной основной рабочей ветке эти коммиты пока не видны. Нумерация новых работ не присваивается до объединения, чтобы не затереть параллельные изменения. Main, рабочая ветка Neon, стабильные каналы и релизы не менялись.

## Подтверждённая предыдущая QA

Exact M1.193: [development 49482932842](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49482932842) SUCCESS; [Windows integrated 49482933004](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49482933004) SUCCESS. [Original-weight 49482932865](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49482932865) ещё выполнялся при чтении. Это не приёмка нового кода.

## Реализация

Существующие `dettato_corpus.py` и `dettato_eval.py` остаются неизменными. Новый независимый Python CLI читает уже сформированные `evidence/corpus.json` и `evidence/long-evaluation.json`. Для MusicNet проверяет точную идентичность case/source SHA/геометрии, непересекающиеся окна одной записи, уникальность фрагментов, полноту отчётов, баланс TP/FP/FN и покрытие GM программ. Ограничение: 10 ID записей, 64 фрагмента, 32 MiB на входной JSON. Отдельно рассчитывает micro-F1 по нотам и macro-F1 по исходным ID записей, для native/upstream и pitch/strict program. Данные по GM-программам и лишним ударным (вычислены из разности общих и pitched totals) сохраняются отдельно. Нет выдуманной velocity, нет агрегатов неполного прогона, код завершения 2 при неполном прогоне; существующий файл не перезаписывается.

Повторное распознавание и изменение порогов отсутствуют. Идентификация записи основана на MusicNet track ID, хэше фрагмента и интервалах; исходные хэши полного WAV/CSV этим модулем самостоятельно не проверены. Не считать отчёт доказательством настоящего корпуса, holdout, исправления разделения инструментов, ускорения или закрытия T18.

```sh
python -B rust/baseline/tools/dettato_recording_summary.py WORK/evidence/corpus.json WORK/evidence/long-evaluation.json WORK/evidence/recording-summary.json
cd rust/baseline/tools
python -B -m unittest -v test_dettato_recording_summary
```

## Проверки

Локально Linux/Python: 11/11 unit tests (сгенерированные receipts), включая неравные размеры записей, неполный прогон, повторный SHA, пересечение, подмену receipt, баланс счётчиков, отсутствие программы, velocity и перестановку данных. Дополнительно 3/3 CLI проверки: полный отчёт, отказ от перезаписи, неполный отчёт с кодом 2. Первоначальная слишком строгая сверка сумм не учитывала неаннотированные ударные; исправлено до фиксации, покрыто тестом. Хэши файлов GitHub совпали с протестированными локальными blob:

- `dettato_recording_summary.py`: `c18f910097a77133befed69115ac0394796040d3`.
- `test_dettato_recording_summary.py`: `a0971a38d14e884dc24587b66680e0aadba289b6`.

| Проверка | Статус |
| --- | --- |
| Unit / CLI Linux | PASS 11 + 3 |
| Windows Python / объединённая QA нового кандидата | OPEN |
| Реальный MusicNet, original weights | OPEN |
| T18 и выпуск | OPEN |

Следующий шаг: проверить наличие опубликованных M1.194–198, перенести независимые файлы без изменения их основной логики, включить unit tests в существующую объединённую offline/Windows проверку; проверить совместимость с точным пакетным форматом и оригинальными source receipts, затем выполнить реальный корпусный прогон. Не запускать дублирующую полную Windows матрицу в параллельной ветке, если она не объединена с кандидатом.

## Продолжение · проверка происхождения фрагментов и объединённая QA

Новый `dettato_musicnet_verified.py` проверяет реальные локальные WAV/CSV пары и точные sample-интервалы staged корпуса перед дорогим инференсом. Повторно использованы штатные MusicNet parser/conversion и проверка truth. Для каждого track исходная разметка разбирается один раз, окна сортируются, ноты распределяются через binary search по концам интервалов; дубли аннотаций сохраняются. Проверяются отсутствие пересечений и разрезанных нот, строгая музыкальная разметка, побайтовый PCM после штатного преобразования, контрольные суммы WAV/CSV/фрагментов до и после проверки, дубли одинаковых исходных WAV под разными ID. Не выполняется загрузка, распознавание или изменение исходников. Ограничения 10 записей, 64 окна, 20 000 нот на окно, 4 GiB staged WAV. Одинаковая запись в иной кодировке не доказана как дубль; официальное происхождение и независимость обучающих данных не доказаны.

Команды (после штатного локального staging):
```sh
python -B rust/baseline/tools/dettato_musicnet_verified.py verify --piece /local/musicnet --work WORK --output WORK/evidence/musicnet-source-proof.json
python -B rust/baseline/tools/dettato_musicnet_verified.py summarize --piece /local/musicnet --work WORK --output WORK/evidence/musicnet-verified-summary.json
```

Вторая команда повторяет проверку входов и связывает сводку native/upstream с corpus/evaluation JSON SHA-256; неполный результат не выдаёт итоговые метрики, код 2. Существующий output не перезаписывается. Локальные WAV, CSV и результаты остаются локальными. Непроверенные claims evaluator не становятся доказанным holdout или приемкой релиза.

Добавлено девять интеграционных unit tests с generated WAV/CSV, штатным import_musicnet и stage_corpus: roundtrip, source-bound summary/partial, потеря одинаковой ноты, разрез ноты, подменённый PCM даже с новым SHA, изменение оригинала, повтор исходника под другим ID, пересечение, неверный hash. В тесте исправлена повторная запись write_json: старый тестовый отчёт удаляется перед созданием нового, производственный режим exclusive create сохранён. Оба модуля подключены к существующей Windows/Linux матрице Rust development checks, без дополнительной дорогой оригинальной inference job и без изменения старых gates.

Повторно локально выполнены 11/11 тестов предыдущей сводки, хэши GitHub совпадают. Новые файлы прошли Python syntax compilation; полный integration/Windows QA нового commit до чтения фактических CI результатов не считать PASS. M1.193 repair original weights job [152330636429](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49482932865/job/152330636429) SUCCESS; три независимых блока exact: 8991→5370, 26394→18088, 88450→39889 мкс. Это измерения отдельных компонент, не сквозное ускорение. Global-probe ещё выполнялся. T18, реальный corpus и release OPEN.

Следующий шаг: readback development checks на exact HEAD, немедленно исправить обнаруженные ошибки, получить разрешённые локальные оригинальные пары и выполнить verify → evaluate-long → summarize. Ветку main, релизы и подписанные каналы не изменять.

## QA readback · exact 1d52652

Рабочая ветка `implementation/neon-studio-20261207` fast-forward от точного M1.193, без force и без изменения main. Проверен diff (семь ожидаемых файлов, ни одного изменения Rust-ядра). [Объединённый development run 49489293986](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49489293986): обязательный шаг MusicNet metrics + source receipts завершился SUCCESS на [Ubuntu 152351685310](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49489293986/job/152351685310) и [Windows 152351685625](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49489293986/job/152351685625); 11+9 тестов в команде. Raw logs активных jobs пока недоступны (404); финальные Rust tests/Release/Clippy ещё выполняются. [Formatter/offline evaluator/corpus/queue self-test 152351685585](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49489293986/job/152351685585) SUCCESS. Реальных записей в этих тестах нет.

### Исходный M1.193 · оригинальные веса и неустранённый инструментальный дефект

[Global-probe 152330635975](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49482932865/job/152330635975) завершился FAILURE именно неизменённого full-composition gate: три измерения выполнены, pitch onset/offset F1=1.0 и synthetic seam PASS во всех трёх; full GM F1 3/7, 1.0, 1.0 соответственно. Это паритет с upstream, не точность истинных GM. Strict annotation GM F1=0 во всех трёх синтетических прокси. В three-segments bypass ухудшил upstream GM F1 с 3/7 до 1/7 и split pairs с 15 до 17. В disjoint/dual нет исправления групп (9/36 merged pairs), note и head до blend независимо выбирают GM program 80 для разных групп, argmax/expected credit совпадают. Следовательно, гипотеза «исправить одним пропуском global merge или выбором classifier head» не подтверждена. Bypass не продвигать, пороги не ослаблять, повтор дорогого опыта без новой гипотезы не нужен. Открыт реальный музыкальный корпус: на оригинальном WAV/CSV пройти source proof, native/upstream, строгие annotation и partition metrics; лишь затем оценивать изменение классификатора. Артефакт 16854033738, SHA-256 указан загрузчиком Actions `96d308f5528b8a9cecaaf8ab47a9c8675134e706bd4c573c346adf5ccdb29eea`; архив отдельно не скачивался. T18 OPEN.
