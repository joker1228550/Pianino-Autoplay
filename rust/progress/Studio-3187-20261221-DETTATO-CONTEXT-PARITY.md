# Dettato: сравнение одинаковых контекстов до writer

21 декабря 2026. База реализации:
**`eaa11a1089e84b6729d09ff7a166356cbe5eecca`**.
Диагностический код и фактический original-weight run относятся к
**`1f1b8c838c1f07a4384c023c1cbf9201af1e694b`**. Последующие product/maintenance commits
не меняют принадлежность этого измерения.

**Одинаковые контексты дают одинаковые pre-writer программы во всех 7/7
контекстах. Full-song program parity остаётся 3/7 и строгий gate — FAIL.**
Ни модель, ни пороги, ни правила inference не изменены.
Полные hashes шести исходных файлов, исходная локальная проверка и фактические
результаты сохранены в
[Studio-3187-20261221-DETTATO-CONTEXT-PARITY.json](Studio-3187-20261221-DETTATO-CONTEXT-PARITY.json).

## Фактический результат 21 декабря

[Global-probe job 156417029332](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50690684841/job/156417029332) на
**`1f1b8c838c1f07a4384c023c1cbf9201af1e694b`** завершился **FAILURE**. Это прежний строгий
full-composition gate: `Full-composition diagnostic gate did not pass`.
Job длился **55 минут 36 секунд**, inference step — **53 минуты 50 секунд**;
90-минутный предел не достигнут. Все три reference-context процесса завершились
с exit code 0 и `timeout=false`. Native release host собран, десять NumPy
observer tests выполнены в pinned venv. Дополнительного inference для readback
не запускали.

Главный результат: **все четыре расхождения 3/7 с whole-source upstream
воспроизводит сам pinned upstream, если ему дать те же контексты, что native**.
По сохранённым terminal JSON совпали точные source PCM hashes во всех семи
контекстах; полное однозначное сопоставление охватило 42 context rows. Эти
42 строки включают перекрытия и соответствуют 25 отдельным owned attacks.
До writer совпали memberships групп и все chosen/raw/expected-credit labels.

| Исходник | Контексты / строки | Pitch с full upstream | GM с full upstream | GM с upstream на тех же контекстах | Pre-merge программы native = context upstream |
|---|---:|---:|---:|---:|---|
| three-segments-22k | 3 / 4+5+2 | 7/7 | **3/7** | **7/7** | 71 → 68 → 80 |
| disjoint-timbres-22k | 2 / 6+3 | 6/6 | 6/6 | 6/6 | 80 → 80 |
| dual-timbres-22k | 2 / 12+10 | 12/12 | 12/12 | 12/12 | 80 → 80 |

У `three-segments-22k` полный upstream присваивает программу 68 всем семи
атакам. Native и одинаковые upstream contexts дают 71 трём атакам первого
core, 68 трём атакам второго и 80 одной атаке третьего. Поэтому
`matches_both=3`, `matches_context_only=4`.
В первом pre-merge контексте оба decoder выбирают expected-credit 71 при raw
argmax 73; во втором оба дают 68/68, в третьем — 80/80. Расхождение с полным
источником локализовано в области контекста принятия instrument decision
до writer. Это достаточное объяснение этих четырёх расхождений; результат
не доказывает отсутствие любых иных дефектов native.

Биты первых четырёх meta-полей и tuning ratio совпали во всех семи контекстах.
Полный 12-field meta hash, probabilities, embeddings и hidden hashes
различаются. Первый наблюдаемый уровень различия — дополнительные Grouper
input features. Во всех семи случаях эти различия сосуществуют с одинаковыми
partitions и выбранными программами. **Численная причина ошибочного naming
не доказана**; значения `numeric_cause_proved=false` сохранены.

Strict full-song program gate остаётся **FAIL**. Синтетическая GM truth тоже
не пройдена: native и full upstream дают 0/7, 0/6 и 0/12 правильных программ.
Равенство двух реализаций на одинаковом контексте не подтверждает качество
модели. Все router comparison строки были ineligible с null scores;
их служебный `passed=true` не является положительным доказательством audio
или router качества.

### Независимое чтение исходного артефакта

Первый readback использовал три полных `M1_DETTATO_LONG_CASE` JSON из terminal
job log; **72 проверки согласованности** подтвердили source/native bindings,
геометрию, baseline naming/posterior receipts и owned-scope counts.

Затем успешно выполнен отдельный
[read-only export 50696785886 / job 156436318798](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50696785886/job/156436318798).
Workflow commit — `427fd82c2ea9dc4b2e1fffbab5227b78eabb3028`;
его точный checkout — `5b52eba72e2d380f1eb948521d81928722da9abf`.
Исходное Dettato измерение по-прежнему принадлежит `1f1b8c838c1f07a4384c023c1cbf9201af1e694b`.

Exporter заново проверил source run и artifact API, скачал полный
[global ZIP 17393654036](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50690684841/artifacts/17393654036)
и сверил **198 087 байт / SHA-256
`74a163ee8d56c1843416eb51da47919a02d757b2e34ba1ddc5e3a0e326500046`**.
Затем он извлёк ограниченный набор members без запуска сохранённых binaries.
Данные переданы через нумерованные Base64 chunks с размером и SHA-256 каждого
файла. Model inference не повторялся, personal data не экспортировались.

Этот agent независимо восстановил и проверил **51 JSON файл / 866 772 байта**:
21 global JSON / 505 061 байт, 29 repair JSON и download provenance.
Все 51 byte hashes совпали. Исходный `dettato/long-evaluation.json` имеет
**225 177 байт**, SHA-256
`b6135f25b67f5a4766e276125872fd8e321e2880057638e6fe6bd48b7b87f7e1`.
Полная проверенная JSON inventory и hashes сохранены в соседнем отчёте.

Новые **137 проверки согласованности и повторного подсчёта** прошли успешно.
Три archived `long-comparison.json` полностью равны прежним terminal case
records; отдельные summary, context-parity и program-scope файлы согласованы.
Raw upstream reference связывает фактические input PCM hashes, integer bounds,
pinned parameters, original observer calls, memberships и naming/posterior
receipts. Для семи контекстов заново вычислены f32 little-endian hashes первых
четырёх note fields. По raw `long-events.json`, whole reference и owned
context reference заново сопоставлены 25 атак: результат **3/7 против full,
7/7 против context** и контрольные 6/6, 12/12 воспроизведён.

Это независимая проверка исходных архивных JSON и подсчёта программ.
**Полный `compare_context_reference` на raw native stderr повторно не
запускался: stderr не входил в этот export. Native PCM bytes не
перехешировывались.** Результаты native trace comparator остаются измерением
исходного CI; новый readback проверяет их сохранённые bindings и согласованность
с отдельными исходными reference/output JSON. Локальный executor был offline,
поэтому byte-verified extraction выполнен в указанном независимом CI export,
а JSON readback — в доступном JS runtime.

`repair-parallel` в том же run завершился SUCCESS. Его artifact
17392661787 (85 523 байта,
`38bf84281ee99a25396989aac0dc2a6e725b314103d0ac9fab3743a12af4236a`)
был независимо прочитан до отключения executor. Оба serial/parallel случая
exact: pitched-smoke 2/2; sampled-dusk 28/30 с двумя FP, F1 0,9655.
Это отдельная ограниченная проверка; она не заменяет global gate.

### История длительности и отдельного preflight отказа

Предыдущий global job 156369184043 в run 50675560049 длился 46:31,
его inference step — 44:56. В новом прогоне семь upstream contexts
(20 + 21,5 + 5,5; 20 + 9; 20 + 9 секунд аудио) заняли суммарно
523,664 секунды, то есть 8:43,664. Новый job уложился в 90 минут без timeout.

Исторический expanded run 50690684891 на том же source остановился до
inference: Linux — formatting и отсутствующий Current/signed.rs в sparse
checkout, Windows — Filename too long при checkout. Его единственный artifact
17392366462, 434 байта, hash
`9422810b0d30947b37754e3bf5f306a574a1ef3b8c4cc23dc24e75a57bdfca23`,
содержит только commit.txt и rustc.txt. Maintenance ref `40ec` исправляет
checkout closure/core.longpaths; нового numeric PASS для этой ветки нет.

## Зачем понадобился отдельный trace

В [сохранённом run 50675560049](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50675560049/job/156369184043)
для `three-segments-22k` совпадают семь атак, но только три программы с full
upstream. Native назначает программы 71/68/80 в контекстах 0–20, 12–33,5 и
28–33,5 секунды; whole-source upstream назначает 68 всем семи нотам.
Эти labels уже присутствовали до MIDI writer. Сохранённого upstream на тех же
контекстах не было, поэтому данных не хватало для разграничения контекстной
зависимости и конкретного дефекта native реализации. Это описано в
[предыдущем scoped разборе](Studio-3187-20261221-DETTATO-SCOPE.md).

Существующий `--compare-contexts` сохранял только owned attacks после upstream
decode и использовался в отдельном long suite. Новый маршрут использует его
совместно с `--compare-instruments`. Дополнительный argument внутреннего
reference child — `--observe-context-grouper`; непосредственно обычное
распознавание этой опции не получает.

## Что теперь наблюдается

В explicit native instrument-study переменная
`PIANINO_DETTATO_CONTEXT_TRACE=1` включает две новые независимые строки JSON:

- `source-pcm-f32le-v1`: фактические integer core/context bounds, исходная
  частота, число кадров и SHA256 **тех mono f32 PCM bytes**, которые переданы
  pitched inference. Сравнение только имени WAV или длительности недостаточно.
- `grouper-pre-writer-v1`: input rows и их f32 identity, hash всех 12 meta
  полей, hashes probabilities/embeddings/hidden, inverse tuning ratio и точное
  членство pre-merge групп. Это привязывает имеющиеся naming/top2 receipts к
  конкретным строкам. Запись производится до `render_tracks`.

Обычная очередь/runtime не вызывает source hash helper; decoder hashes и
клонирование memberships выполняются только при explicit study и этом флаге.
Существующие JSON `instrument_partition`, `instrument_naming` и
`instrument_components` сохранены без новых полей. Их строгие readers
продолжают читать прежние формы; новые строки распознаёт отдельный reader.

Reference child читает ровно те же integer ranges. Observer временно
оборачивает исходные `Grouper.predict`, `group`, `decode` и `track_logits`,
передаёт оригинальные аргументы и возвращает **оригинальные объекты результата**.
Один `transcribe` и один model prediction выполняются на контекст. Два
дополнительных вызова pure `track_logits` вычисляют note/head summaries из уже
готовых predictions; transcribe и Grouper.predict повторно не запускаются. Blended log проверяется
против фактически использованного оригинального результата. Выбранные имена
и memberships воспроизводят exact original decoder output, включая merge
нескольких одинаково названных групп. Все временные подмены восстанавливаются
и при исключении; файлы pinned upstream не изменяются.

Observer использует исходники
[decode.py](https://github.com/kobimusic/dettato/blob/097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a/src/dettato/grouper/decode.py)
и [core.py](https://github.com/kobimusic/dettato/blob/097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a/src/dettato/grouper/core.py)
из прежнего pin **`097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a`**. Эффективные
параметры и исходный `params` сохраняются; reader сопоставляет их с проверенным
pinned config, не допускает min-notes/global probe вместо baseline.

## Как reader локализует расхождение

Reader требует одинаковые source PCM bytes, точные bounds, source revision,
observer source hash и полные native/reference batches. Затем отдельно
сопоставляет tuning ratio, note/meta bits, predictions и pre-merge groups.
Groups связываются по membership, а не по порядковому номеру или одинаковому
числу нот. Для различающихся входных нот используются только взаимно
однозначные pitch/onset пары с прежним пределом 50 ms. Неоднозначность остаётся
явной: она не превращается в доказанную ошибку программы.

`*.context-parity.json` сохраняет native/upstream chosen, raw и expected-credit
labels, note/head/blended top2 и первый наблюдаемый уровень различия bits.
Различные hashes сами по себе не доказывают численную причину ошибки. Отдельно
сохраняется число full-song program disagreements, которые воспроизводятся
upstream на том же контексте. Этот показатель позволяет проверить гипотезу
контекстной зависимости без замены full-song acceptance на local parity.

Прежние пороги full-composition gate **не изменены**. Даже если одинаковые
контексты дадут одинаковые программы, исходные 3/7 сохранят исходный FAIL,
пока full-song program gate не выполнен. Truth GM accuracy, качество на
реальных записях и release acceptance остаются отдельными открытыми вопросами.

## Локальная проверка

| Проверка | Результат |
|---|---|
| Новые unit tests | **10/10 PASS**, включая оба NumPy observer tests |
| Отрицательные controls внутри новых tests | **29 отказов** |
| Existing partition-report tests | **9/9 PASS** |
| Полный `dettato_eval.py self-test` | **PASS** |
| Python syntax / `git diff --check` | **PASS** |
| Native Rust compile / rustfmt | Локально не запускались: toolchain отсутствует; release build выполнен в указанном CI |

Отказы включают чужой source/PCM/commit, stale observer source, пропущенный
контекст, подмену bounds и типов, duplicate/orphan decoder, изменённую note
identity, missing/duplicate/foreign memberships, несовместимый posterior,
неполные group batches, повторный inference и изменённые pinned parameters.
Отдельно проверены перестановка строк/групп, неоднозначные унисоны,
repartition, пустой upstream и восстановление всех observers при ошибке.

Дополнительно **реальные pinned upstream decoder/instruments исходники**
запущены на двух малых synthetic prediction fixtures без модели. Git blob
identities сверены: `92e5a6224b6ed0bade08229dbccc035a86ac7219` и
`6258b00105ea23e12da1e87d7f5be933cf57aaea`. Для 4/64 строк получены 1/2
pre-merge groups и один original returned group. В обоих случаях выполнены
ровно один predict/decode, original output сохранён, arrays и methods
не изменены. Это проверка observer/decoder interface, не новое аудио inference.

Для evaluator self-test восстановлены два исключённых sparse-checkout файла
`M1-pitch/dusk.wav` и `quality.json` из точных HEAD blobs. Их ранее закреплённые
identities совпали; содержимое fixture не менялось.

## Неизменённые границы CI и следующий шаг

Существующая матрица `repair-parallel`/`global-probe` сохранена.
Global-probe выполнил `--compare-instruments --compare-partition-probe
--compare-global-probe --compare-contexts`. Пороговые значения, baseline
min_notes и model pins остались прежними. Source/runtime trace включался только
в explicit instrument study; сравнение same-context не подменяло строгий
full-song gate.

Native timing этого диагностического запуска включает trace hashing;
ускорение обычного inference по нему не заявляется. Reference-context wall/RSS
измерены отдельно. Приёмка реальных записей и release остаётся false.

Следующая обоснованная область работы — согласование instrument-decision
scope сегментированного runtime с полным источником при сохранении проверок
source truth и нескольких инструментов. Этот результат не разрешает
автоматическое переназначение программ, смену порогов или снятие gate.
Независимое чтение исходных JSON и повторный подсчёт завершены; полноценный
native-stderr comparator повторно не запускался. Изменение instrument-decision
scope потребует отдельной реализации и проверки. Full-song
**3/7 не объявляется исправленным**.
