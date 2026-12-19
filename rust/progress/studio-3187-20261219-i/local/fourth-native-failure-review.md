# Блок I — независимый разбор четвёртого native FAIL

**Run [50524906859](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50524906859), attempt 1, source `ef4bb52aff0e5ea9441c6d6eb7117bb0f3b1c903`: FAILURE.** Все действия сценария завершены, но итоговый receipt verifier отказал; native PASS не присвоен. Сохранённый check.json имеет passed=false.

## Реально сохранённое evidence

| Факт | Значение |
| --- | ---: |
| Наблюдения | 30 |
| UIA-команды / успешные ответы | 134 / 134 |
| Строки transcript | 135: ready + 134 ответа |
| Процессы / clean exits с code 0 | 4 / 4 |
| Выход UIA client | 0 |
| Retained files / проекты PN07 | 17 / 10 |
| PNG / owned native messages | 6 / 6 |

Размер ZIP — **30 420 257 байт**, SHA-256 `3d02b6abf16865532524fd7f7c0e3e75b2cb64a09819c5ab259b148e1a4508ae`. Размер и digest совпадают с сохранёнными metadata и повторным connector GET. Проверены CRC и извлечённые байты **26 членов** catalog-transfer; PE-члены не открывались. Все file pins и каждый raw UIA response length/SHA совпадают.

## Где именно остановился reader

Step 30 workflow, job `155898274472`. Это ошибка **после завершения сценария** в `verify_transcript`, строка 525 exact Git source. Поле failure.step=midi_refused обозначает последнее наблюдение, а не неуспешное MIDI-действие.

Первая несовместимость — ответ **28 / preview_cancel_text / control 1303**. Reader требует Edit (50004) + Value (10002). Реальные семь снимков 1303 показывают **Win32 Document (50030), Scroll (10004) и Text (10014)**. UIA-команда успешна; требуемый reader-ом тип и pattern не соответствуют ответу провайдера.

Snapshot не содержит value, value_readonly или сериализованного TextPattern range text. Кандидатный текст отдельно записан через Win32 в panel.labels[1303] и в PN07. Поэтому наблюдаемый текст нельзя описывать как уже сохранённый UIA Value/Text-range read.

Exact control flow и traceback показывают, что CI уже достиг проверки всех команд и client exit, но не дошёл до последующих проверок preview geometry/text/индексов, explicit entry nodes, MIDI positive anchors/absence, native message bindings, PNG provenance/pixels и финального native_acceptance=True. finally перезаписал passed=false. Полный verifier локально не запускался, PE не перепроверялся.

## Что видно после точки отказа

Отдельным bounded разбором сохранённых данных подтверждены:

- У семи preview-снимков правильные automation ID, owner PID, framework, enabled и native geometry. Кнопки 1305 имеют Button/Invoke, правильные подписи и границы. Индексы uia_commands связывают наблюдения с реальными ответами.
- Win32 labels[1303] совпадают с ожидаемыми кандидатными текстами. Explicit legacy-entry и catalog-entry присутствуют с Invoke и правильным PID.
- В реальном MIDI catalog tree присутствуют видимые enabled Button/Invoke anchors catalog.material.back и catalog.material.preview. В соответствующих деревьях отсутствуют source.action.legacy-text, source.text.catalog и catalog.material.transfer.
- Последнее owned message midi_transfer_refused возвращает **1**; его PID/HWND/message/wp/lp совпадают с exact-source ожиданием. Наблюдаемые values/catalog/project digest до и после отказа одинаковы, transfer window отсутствует.
- У шести PNG совпадают provenance, размеры, SHA, разные изображения и признаки непустых кадров. Визуальная рецензия этим разбором не выполнялась.

Эти наблюдения не заменяют успешный прогон исправленного финального reader.

## Исходники, профиль и сохранённая музыка

source.autoplay и source-after.autoplay побайтово одинаковы: **90 байт**, SHA-256 `f0f3255d4809446985c27d826ec795838d3f0001ead4db8a17c0c14e62772b6e`. Профиль before/after также одинаков: **9 байт**, payload `504e54494d45310001`, SHA-256 `96826513c7d868ed3635ee82eeeac285e0eaaf5d703e720b668d472bf787e149`.

MIDI fixture из exact Git — **983 байт**, SHA-256 `f1a54737b6b68650a7b27110043a0d8bf4c91d5274a5eea1c0ce07149c7fc403`; он совпадает с receipt и project digest во всех midi_source/midi_ready/midi_refused. Отдельные disk before/after копии MIDI в разделе catalog-transfer не сохранены; здесь подтверждён frozen input blob и digest наблюдаемой партии.

Все десять проектов декодированы ограниченными чистыми PN07/LRT1/PNTR readers exact source. Before/cancel/undo идентичны, replace/redo идентичны. Applied/invalid сохраняют один last-good payload: **1 055 000 мкс**, ноты **57: 0–25 000**, **76: 555 000–580 000 мкс**. Source bytes, rules/manual markers и сырой ошибочный draft проверены по реальным файлам. Все 30 наблюдений имеют playing=0.

## Границы

Использованы frozen Git blobs ef4, а не изменяемый worktree. Репозиторий и предыдущие CI reports не менялись; PE, CI, тесты и полный receipt verifier не запускались. Нет claims о native PASS, физическом input/audio/game, live network, публичной подписи или полном корпусе. Полные pins и наблюдаемые predicates находятся в fourth-native-failure-review.json.
