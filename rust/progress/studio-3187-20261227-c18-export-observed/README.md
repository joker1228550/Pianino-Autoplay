# C18 — actual D02 UIA остановлен фильтром внешнего клиента

**D02 external proof на C18 не завершён. Ни один формат и ни один preview
PNG не объявляются подтверждёнными этим запуском.**

Источник `7d3c58768120ac1e500627b89defa6282e3319e2`,
[run 52073868078](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52073868078),
native-local job `161015951322`, step 26. Скачан исходный artifact
`17962575534` размером 17 039 545 bytes; SHA-256 проверен:
`12e8417ae6e138efe4a7d8215680c337c7b2f197e7fedcf3e4cf928a7eaa0ac8`.

## Первая граница отказа

В 07:26:34 UTC producer получил
`ValueError: D02 malformed stamped action` в `export_surface()` на шаге
`project-format-before`, ещё до выбора формата, destination и Preview.

| Actual command | Результат |
| --- | --- |
| 13: Invoke `studio.export` | `ok:true` |
| 14: `project-format-before-snapshot-0` | `ok:true`; ответ 1 074 bytes |
| IDs в сохранённом tree | `pianino.studio`, `screen.status` |
| Статус панели | «Выберите формат, версию и новое имя. Затем просмотрите состав файла.» |
| Actual focused ID | `export.format.project:visit:1:revision:1` |

Таким образом, D02 уже открыт и его кнопка действительно имеет фокус.
Это не снимок прежнего workspace и не ожидание следующей revision.

## Подтверждённый дефект external client

В точном исходнике C18 `accessibility_client.cs`, функция `Ours()`, список
разрешённых префиксов не содержит `export.`. `Snapshot()` перечисляет
дерево UIA, но затем сохраняет только элементы, прошедшие `Ours()`.
Получение focused ID идёт отдельно и через этот фильтр не проходит.
Поэтому все новые кнопки и composition nodes пропадают из сохранённого
tree, а focused ID всё ещё указывает на настоящую кнопку D02.

Проверено совпадение bytes/SHA-256 этого исходника с `source_files` в
actual `check.json`. Сохранённый ответ command 14 также проверен по
точному размеру и SHA-256, включая исходный CRLF. `evidence.json`
содержит фактический список префиксов и границу отказа.

Исправление должно добавить конкретный `export.` в общую policy клиента
и проверять это на её реальном C# source. Оно не должно удалять проверку
полного inventory, visit/revision или обходить actual UIA. Native cases,
успех других экранов и теоретически исправленный фильтр не заменяют
новый завершённый внешний D02 run.

## Что сохранено и что остаётся непроверенным

Сохранены исходные check, raw transcript, input binding, original MIDI
простого локального упражнения, PNlib до/после и декодированный текст
полного native-local job log. `evidence.json` фиксирует исходные и gzip
размеры/SHA-256. Gzip распаковывается в точные исходные байты.

Actual cleanup завершил процесс: `clean_exits=1`. Target ещё не создан;
original MIDI совпадает с сохранённым source hash, PNlib до/после
совпадает побайтно. Export success, loss acknowledgement, stale Save,
existing target и PNG этой попыткой **ещё не проверены**. Полный artifact
сохранён отдельно в рабочей evidence-копии. Этот каталог не повышает
production acceptance и не меняет исторический результат C18.
