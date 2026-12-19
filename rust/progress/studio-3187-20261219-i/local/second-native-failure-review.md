# Блок I — независимый разбор второго native FAIL

**Run [50521786693](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50521786693), attempt 1, commit `061570f6fe552cd10af2456e54ddd5d0995307e8`: failure. Частично выполненный сценарий не является PASS.**

## Архив и фактические счётчики

ZIP: **30 417 885 байт**, SHA-256 `23e0545e307c07b000beffb82da469416a9fb88ccf340a8a445506a4b9a37647`. Размер и хэш совпадают с сохранёнными metadata и повторным GET через GitHub connector. Побайтово сверены с ZIP все **24 члена** раздела catalog-transfer (348 581 распакованный байт); ZIP CRC выбранных членов прошёл. PE-члены не открывались.

| Факт | Значение |
| --- | ---: |
| Наблюдения | 28 |
| UIA-команды | 125 |
| Успешные / неуспешные UIA-ответы | 124 / 1 |
| Строки transcript | 126: ready + 125 ответов |
| PNG с совпавшими размером, SHA и IHDR | 6 |
| Запущенные процессы / записанные clean exits | 4 / 3 |
| Реально сохранённые проекты | 10 |
| Файлы в files receipt | 15 |

Для каждого UIA-ответа подтверждены byte length и SHA-256. Последняя команда сохранена как реальный неуспешный ответ; она не исключалась из счётчика. PNG проверены по байтам, хэшам и размерам, без визуальной рецензии.

Три clean exits имеют code 0: ordinary, valid_restart, invalid_restart. Для четвёртого процесса midi завершение в receipt не записано; это не утверждение о падении приложения.

## Точная причина остановки

Job verify (`155888562391`), step 30 — Check reviewed Virtual Piano transfer into the existing legacy editor. Команда **125**, `midi_catalog_open`, пытается Invoke `studio.catalog` и получает `Expected one live UIA element: studio.catalog / 0`. Failure JSON в raw log, строка 5731, совпадает с check.json.

Exact source объясняет route: `studio.catalog` создаётся в controls(), когда preferences открыт, group == 0, нет listening/swap и focus != Find. `studio.controls` соответствует tool 0x804 и открывает Editor::new с group 0. Proof после закрытия MIDI source через Escape сразу вызывает prepare_card(..., midi=True), который обращается к studio.catalog; промежуточный Invoke studio.controls пропущен. Отсутствие узла на текущей странице соответствует production tree.

## Сохранённые проекты и достигнутая граница

Все десять проектов прочитаны чистыми Python-декодерами PNPROJ07/LRT1/PNTR, выбранными из exact Git source; проверки PE, полный receipt verifier и тестовые наборы не запускались. Проверены envelope checksum, длины, исходник, текст, правила, manual bits и active payload.

| Файл | Байт | Текст, представленный JSON-строкой | Normal / fast, мс |
| --- | ---: | --- | ---: |
| before.pianino | 364 | `"q;w r:s"` | 55 / 95 |
| cancel.pianino | 364 | `"q;w r:s"` | 55 / 95 |
| append.pianino | 370 | `"q;w r:sa;b:c\n"` | 55 / 95 |
| replace.pianino | 370 | `"a;b:c\n"` | 500 / 250 |
| undo.pianino | 364 | `"q;w r:s"` | 55 / 95 |
| redo.pianino | 370 | `"a;b:c\n"` | 500 / 250 |
| untimed.pianino | 368 | `"e;f\n"` | 500 / 250 |
| stale-refused.pianino | 368 | `"e;f\n"` | 501 / 250 |
| applied.pianino | 549 | `"e;f\n"` | 500 / 250 |
| invalid.pianino | 550 | `"e;f\n["` | 500 / 250 |

before/cancel/undo побайтово одинаковы; replace/redo также побайтово одинаковы. Append конкатенирует текст без вставленного разделителя и сохраняет исходные правила. В Replace сохранены ручная ;=55 и остальные нестандартные паузы, автоматическая :=875 и отсутствующая ,=1500 взяты из timing metadata. Untimed-карточка сохраняет текущие timing rules. Сохранён stale-refused с normal=501; snapshot показывает отказ устаревшего Apply без принятого изменения предложения.

До явного music_applied активный project digest остаётся исходным. В applied.pianino и invalid.pianino last-good payload побайтово одинаков: **1 055 000 мкс**, ноты **57: 0–25 000 мкс** и **76: 555 000–580 000 мкс**. Зафиксированы valid_restart и invalid_restart; второй сохраняет сырой незавершённый текст с [ и editor_error=1. Во всех 28 наблюдениях playing=0.

Последнее наблюдение — **midi_source**. Не выполнены midi_ready и midi_refused: каталог/материал MIDI-ветки не подготовлены, отсутствие transfer-действия в каталоге и прямой отказ переноса не проверены. Также не записаны четвёртый clean exit, profile-after.v1 и source-after.autoplay. Итоговый successful receipt verifier не достигнут; passed остаётся false.

## Границы

Это bounded readback сохранённого частичного evidence. Репозиторий не менялся; PE, тесты и CI не запускались. Полная native-приёмка, физические input/audio/game, live network и полноразмерные испытания не заявляются. Все реальные file pins, выбранные source hashes, PNG metadata и точные ограничения находятся в second-native-failure-review.json.
