# Dettato: сравнение одинаковых контекстов до writer

21 декабря 2026. База патча: **`eaa11a1089e84b6729d09ff7a166356cbe5eecca`**.
Реализован диагностический маршрут и проверены локальные readers. Новый
original-weight inference ещё **не выполнен**: его запустит общая CI волна.
Причина прежних **3/7** и численная приёмка остаются **OPEN**. Полные hashes
шести исходных файлов, команды, локальные результаты и границы — в
[Studio-3187-20261221-DETTATO-CONTEXT-PARITY.json](Studio-3187-20261221-DETTATO-CONTEXT-PARITY.json).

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
готовых predictions; сеть повторно не запускается. Blended log проверяется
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

## Как будет локализовано расхождение

Reader требует одинаковые source PCM bytes, точные bounds, source revision,
observer source hash и полные native/reference batches. Затем отдельно
сопоставляет tuning ratio, note/meta bits, predictions и pre-merge groups.
Groups связываются по membership, а не по порядковому номеру или одинаковому
числу нот. Для различающихся входных нот используются только взаимно
однозначные pitch/onset пары с прежним пределом 50 ms. Неоднозначность остаётся
явной: она не превращается в доказанную ошибку программы.

`*.context-parity.json` сохранит native/upstream chosen, raw и expected-credit
labels, note/head/blended top2 и первый наблюдаемый уровень различия bits.
Различные hashes сами по себе не доказывают численную причину ошибки. Отдельно
сохраняется число full-song program disagreements, которые воспроизводятся
upstream на том же контексте. Этот показатель поможет проверить гипотезу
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
| Native Rust compile / rustfmt | Локально не запускались: toolchain отсутствует; ожидается CI |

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

## Ожидаемая CI проверка

Root добавляет модуль/tests paths и NumPy tests в pinned reference venv
существующего `pianino-dettato-evaluation.yml`. Матрица остаётся
`repair-parallel`/`global-probe`; global-probe получает `--compare-contexts`.
Три исходных случая дадут **семь** дополнительных upstream contexts с одной
загрузкой моделей на процесс случая. Job budget остаётся 90 минут.

Сохраняются `*.reference-contexts.json`, `*.context-parity.json`,
`*.program-scope.json`, raw native stderr и общий `long-evaluation.json` даже
при прежнем full-song FAIL. Reference-context wall/RSS измеряется отдельно.
Native timing этого диагностического запуска включает trace hashing;
ускорение обычного inference по нему не заявляется. После артефакта нужен
отдельный readback фактических labels и memberships; пока результата новой
сети нет, **3/7 не объявляется исправленным**.
