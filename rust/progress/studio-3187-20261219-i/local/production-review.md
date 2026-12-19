# Блок I: независимая проверка production verifier и UI

Дата: 19.12.2026. База рабочего дерева: `9416b40abe312ab605c9c566a65198728051f891`.
Проверяющий: `editor_timing_model`. Это аудит исходников незакоммиченного блока I, а не нативная приёмка.

**Результат: новых подтверждённых блокирующих дефектов не обнаружено.** Проверены привязка рекомендаций к сохранённому HTML, совместимость builder, ограничения входов, отмена, URL redirects и ранее просмотренная UI-интеграция. Исходники в этом проходе не изменялись; отчёт сохранён вне репозитория.

## Production verifier и совместимость

- `rust/crates/neon/src/catalog_transfer.rs::virtual_proposal` принимает только канонический requested URL Virtual Piano и ограниченный snapshot. `decode_layers` проверяет структуру и digests проекта. Verifier отвергает дополнительные слои, ненулевой active index, edits и расхождение source bytes между snapshot и `Prepared.project`.
- `catalog_project/archive.rs::original` проверяет provider, версию attachment, канонический final URL, корректный base64, допустимый объём HTML и SHA-256 восстановленных bytes. Verifier отдельно связывает этот digest с выбранной карточкой.
- Рекомендации вычисляются повторным production parse сохранённого HTML, затем `prepare_virtual_piano_with_conversion`. Сравнивается **весь rebuilt snapshot**, а также native/keyboard counts и octave offset. Одной согласованной подмены `Converted`, warning или copied timing fields недостаточно: возвращается только результат повторной конверсии HTML. Поля title, raw notation, requested/final URL и timing входят в детерминированный архив.
- Diff `catalog_project/virtual_piano.rs` содержит обёртку `prepare → prepare_with_conversion` и возврат `(Prepared, Converted)` вместо одного `Prepared`. Порядок JSON-полей, warnings, имя, время, таблица пауз и вызов `encode_layers` не менялись. По чтению diff существующий путь подготовки сохраняет прежние snapshot bytes; новая схема хранения этим refactor не введена. Сравнение отдельного старого бинарника с новым в этом аудите не запускалось.
- Значения 200/100 остаются исполнимыми defaults с `speed_suggestion_applied=false`, если HTML не содержит подходящего timing metadata. Verifier сохраняет этот признак; модель переноса не принимает defaults и производные паузы за рекомендации. Exact MIDI clock из буквенной карточки не выводится.

## Bounds, отмена и redirects

| Участок | Проверенная граница |
|---|---|
| Переданный snapshot | Непустой, не более `32 * 1024 * 1024 + 1024` bytes до decode |
| HTML / raw VP notation | Существующий лимит 6 MiB |
| Построенный JSON source | 32 MiB; `Json` проверяет рост до записи |
| HTML tree | 32 768 nodes, depth 128, 128 attributes; бюджет извлечения текста |
| Редактор | 2 000 000 UTF-8 bytes, проверяются отдельно в `CatalogTarget::preview` |

Запас 1024 bytes над JSON достаточен для обычного single-layer snapshot этого builder: canonical VP slug ограничен 512 ASCII bytes; generated filename не длиннее 535 bytes, header и trailing digest занимают ещё 92 bytes. Дополнительные слои в этом контракте запрещены.

Отмена проверяется до обработки и между decode, parse, rebuild и возвратом результата. Существующие HTML parser, notation converter и base64 writer также проверяют token во время работы. Decode проекта, отдельные операции хеширования/JSON quoting и legacy compile прерываются на следующих контрольных точках, а не в каждой инструкции; все входы ограничены. Никакая гарантия мгновенной отмены или измеренное время на предельных входах здесь не заявляются.

Сетевой fetch сохраняет initial request и canonical final sheet identity раздельно; допускает до пяти redirects через существующую provider policy. Final transport URL может содержать разрешённый query, который исключается из portable identity после валидации полного адреса. Builder хранит `RequestedUrl` и final `PianinoCatalogSource.Url` отдельно. При повторной проверке оба значения возвращаются в parser и полный rebuild; неверный requested URL меняет snapshot и отвергается.

Ранее root обнаружил проблему browser capture с initial/final URL. В прочитанном исправленном коде `Ready.requested_url` получает `Material.requested_url`, а worker передаёт именно `source.data.requested_url`; UI item продолжает представлять final sheet. Этот известный дефект повторно как новую находку не учитываю. Реальные HTTP-переходы в этом аудите не выполнялись.

## Предыдущий UI-аудит

Проверены `win/catalog/transfer.rs`, `win/catalog.rs`, `win/catalog/material.rs`, `win/writing.rs`, маршруты `win.rs`, accessibility scene/actions/catalog и общая геометрия.

- `open_for_text` допускает каталог поверх существующего legacy editor; paint, input routing и accessibility выбирают каталог раньше скрытого текста. Текущий draft сохраняется.
- Modeless preview принадлежит главному HWND. Worker владеет отдельным `CatalogTarget` и `Arc<Ready>`, не обращается к App/HWND. Закрытие ставит cancellation; завершившийся после закрытия результат не имеет пути публикации. `join` вызывается только после `is_finished`.
- Повторный open активирует имеющееся окно. Apply проверяет editor revision и active source, затем live material: open/available, generation, item ID, Arc identity и digest. Старый preview не может принять заново подготовленную или заменённую карточку.
- Между последними guards и атомарным изменением Pad нет compile, I/O или message pump. `APP.try_borrow_mut` отвергает reentrant мутацию. `DestroyWindow` после Apply/Cancel вызывается уже вне mutable borrow `PANEL`; accessibility COM events остаются отложенными до общего flush.
- Новые UIA-действия используют product handlers и paint/hit geometry. Результат на прежнем индексе не подменяет retained row: ID строки включает digest идентичности материала. Скрытые команды редактора не остаются в текущем scene каталога.
- Transfer не вызывает `apply_text`, установку нового документа или `Player::action(0)`. `versions::edited` планирует сохранение версии; last-good и активная партия меняются только последующими отдельными командами.

## Разрешённые lint fixes и выполненные проверки

До этого read-only прохода по отдельному указанию root исправлены ровно три замечания: два single-range assertions в `notes/pad/history.rs` используют `std::slice::from_ref`; shared re-export в `notes/writing.rs` получил unconditional `allow(unused_imports)` с пояснением, что importer `pianino-profile` не имеет catalog window. Проверка rustfmt этих файлов прошла. UI-владелец уведомлён.

Ранее мной выполнены 88/88 `notes::` tests, включающие 9 новых transfer и 2 compound-history tests, и 5/5 production-verifier tests до переноса helper в отдельный top-level module. Эти числа не прибавляются к workspace totals. В нынешнем аудите тесты, CI и коммиты не запускались; результаты последующего Windows Clippy/native proof в этот отчёт не включены.

Ожидания маленьких native fixtures также сверены по production arithmetic: `q;w r:s` — 295000 us; VP `a|b| c` с TEMPO120 — `a;b:c\n` и 2750 ms; untimed `e|f` — `e;f\n` и 550 ms с defaults. Перенос последнего с current normal500/manual `;`55 даёт 1055000 us; pitches e=57/f=76, отрезки 0..25000 и 555000..580000 us при hold25. Это сверка кода, не наблюдение Windows.

Остаются необходимыми нативный сценарий, просмотр PNG и итоговые gates root. Физическое аудио, игра, Win10, live HTTP и полноразмерные испытания не выполнялись.

## SHA-256 основных прочитанных файлов

| Файл относительно репозитория | SHA-256 |
|---|---|
| `rust/crates/neon/src/catalog_transfer.rs` | `30c12c6647e851d93c5c0933940680cdbc55505f8ae1b46f40f550e99322a88c` |
| `rust/crates/neon/src/catalog_project/virtual_piano.rs` | `e25396114f9cf4f4a09f10d8247df3f4961154ac79e796afd94269fb1152d96b` |
| `rust/crates/neon/src/win/catalog/transfer.rs` | `d21278baa52e0633f2711e060f48158e58fd72123f29942b38ba13389001b236` |
| `rust/crates/neon/src/win/catalog/material.rs` | `9186a8de8d9062346b330494a7b2f04345a7213f214433397c8e1ac23feab1fa` |
| `rust/crates/neon/src/notes/pad/history.rs` | `80415bd27d487f09724019d2c868af553edb6d3aa447194c12a6588110c86c44` |
| `rust/crates/neon/src/notes/writing.rs` | `015d69d592cf181815f45caa11408b115af1422df90efc234a8eb77a44e67bcf` |
