# Блок I — независимый разбор первого native FAIL

**Run [50519203545](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50519203545), attempt 1, commit `8eeefa43727607adec65411cc19b424454f18f70` завершился failure.** Разбор подтверждает целостность сохранённого evidence и точку остановки; успешной native-приёмкой блока I он не является.

## Архив и привязка

Artifact `17322882659`, `windows-piano-proof-50519203545-1`:

- Размер ZIP: **30 257 841 байт**, совпадает с сохранёнными API metadata, повторным GET через GitHub connector и upload log.
- SHA-256: `3cf3aa3a5c2124bac69cdc991daa6f8d4dc4c78b09be3e0a1d99a50dd4d2a9b4` — совпадает во всех трёх источниках.
- Проверены **9 небольших членов** `window/catalog-transfer/`: извлечённые байты совпадают с ZIP. PE-члены не открывались и не исполнялись; идентичность PE отдельно не проверена.
- Run/jobs/artifact/check связываются с одним commit и run. Из 98 source hashes в receipt независимо пересчитаны три относящихся к причине сбоя файла exact Git commit; все совпали.

## Точная причина остановки

Job `verify` (`155880512964`), step **30 — Check reviewed Virtual Piano transfer into the existing legacy editor**.

Proof остановился на `cancel_catalog_tab`:

`ValueError: new catalog source should be Online Sequencer`

В метрике каталога **6** реально прочитано **0**, а proof требовал **5**. Это неверное ожидание harness: `SourceId::OnlineSequencer` — первый вариант `#[repr(u8)]`, а `index()` возвращает его числовое значение **0**. Production getter метрики 6 возвращает именно `panel.query.source.index()`. Это подтверждено exact-source файлами `catalog/sources.rs`, `win/catalog.rs` и `catalog_transfer_window.py` данного commit, включая совпадение их SHA-256 с receipt.

Failure JSON из строки **5711** raw job log совпадает с `check.json`; неверный assert виден в строке **5720**. Upload size/digest подтверждены строками **5816** и **5818**.

## Что реально выполнено

В receipt содержатся **3 наблюдения**: `source_ready`, `legacy_open`, `baseline_saved`. Есть **20 UIA-команд** и 21 строка transcript: одна ready + 20 ответов. Для каждого ответа подтверждены byte length и SHA-256 из команды; все ответы имеют `ok: true`. Последняя команда — `cancel_catalog_tab`, invoke `catalog.tab.1`.

До отказа открыта явная LegacyText-копия, настроены baseline rules и сохранён `before.pianino`: normal 55, fast 95, hold 25 мс; `;` = 55 с manual marker, `,` удалена, `:` = 0 automatic. В последнем наблюдении активная длительность равна **295 000 мкс**.

Далее открыт каталог и выбрана вкладка. Ошибка возникла **до переключения источника, поиска VP, подготовки карточки, окна transfer и применения предложения**. `prepared_sha256` во всех наблюдениях отсутствует; transfer HWND/panel отсутствуют. Зафиксированы один процесс, **0 clean exits, 0 captures и 0 native_actions**. Это не полный сценарий и не подтверждение Cancel/Replace/Append/Undo/Redo/stale/save/restart для переноса.

## Границы

Работа ограничена сохранёнными JSON/log/transcript, девятью маленькими членами архива, SHA-256 всего ZIP и тремя exact Git source blobs. Тесты, CI и rerun не запускались; репозиторий не менялся. PNG и PE не проверялись. Физические input/audio/game, live network, полный корпус и production acceptance не заявляются.

Машиночитаемые проверки, пути, размеры и хэши сохранены в `initial-native-failure-review.json`.
