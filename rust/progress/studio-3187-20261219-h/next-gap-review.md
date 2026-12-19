# После H: следующий функциональный блок и отдельный мост .NET

Разбор выполнен чтением кода 19.12.2026. Это план продолжения; перечисленные
ниже дополнительные функции не объявляются реализованными или принятыми.

## Рекомендуемый блок I

**Одна подготовленная карточка Virtual Piano → предварительный просмотр →
заменить/добавить в открытый LegacyTextV1 → одна отменяемая правка текста и
разрешённых правил → Save/restart.**

### Что уже есть

- `catalog_virtual.rs::Material` хранит исходный HTML, requested/final URL,
  raw notation, difficulty, recommended time, page TEMPO, title/artist.
- `catalog_virtual::convert` и `catalog_virtual/timing.rs::suggest` дают
  converted notation, normal/fast и три оценки short/long/extended pause,
  а также признаки `speed_suggestion_applied`, `delay_source`, BPM и статистику.
  Индивидуальной точной временной карты нот в этих данных нет.
- `catalog_project/virtual_piano.rs::prepare` уже сохраняет converted
  notation, normal/fast, hold=25 и `; : ,` в notation-only SongDocument.
  Исходный HTML, URL и SHA-256 входят в prepared snapshot. Поэтому H не
  оставляет первоначальную карточку без таблицы пауз: её можно явно открыть
  через legacy entry.
- `win/catalog/material.rs` владеет выбранной карточкой, подготовленным
  результатом, отдельным прослушиванием и сохранением в библиотеку.
  `MaterialOpen` открывает сохранённую композицию через `document::open_saved`.
  Команды переноса в существующий редактор пока нет.
- `catalog_download/snapshot.rs::validate_with_cancel` повторно строит
  snapshot из сохранённого HTML и сверяет bytes. Эту привязку можно использовать.

### Недостающая связка

`legacy/timing.rs::Rules::suggest_pause` пока вызывается только тестами.
Его ограничения уже определены: exact, append к существующему музыкальному
состоянию, отсутствие рекомендации и manual-бит конкретного символа означают
отказ от автоматической замены. Разрешённая рекомендация меняет только
`; : ,` с `manual=false`; удалённая запись может быть создана рекомендацией.

`catalog_project::Prepared` возвращает проект, snapshot, счётчики и warnings,
но не отдельное типизированное предложение для открытого редактора. Нужен
proposal, связанный с digest выбранного материала и захваченным EditorRevision.

`notes/pad.rs::Content` пока разделяет Text(Splice) и Rules(RuleChange).
Нужна одна составная операция. Два последовательных существующих вызова
создадут два Undo и не выполнят контракт импорта.

### Граница реализации и проверки

1. Захватить identity/digest материала и EditorRevision; показать текст и
   предлагаемые изменения правил до записи.
2. Раздельно предложить замену и добавление. `has_previous` получать из
   захваченного музыкального состояния, а не из непустоты строки.
3. Паузы менять через `suggest_pause`. Normal/Fast менять только при
   `speed_suggestion_applied` и разрешённом replace/append. При отсутствии
   рекомендации нельзя заменять их исполнимыми defaults 200/100 просто
   потому, что они есть в Converted.
4. Повторно проверить обе identity и опубликовать одну транзакцию. Cancel,
   устаревший результат и отказ валидации сохраняют прежний draft. Импорт
   сам не применяет партию и не запускает музыку.
5. Проверить ручную `;`, автоматическую `:`, удалённую `,`, append к
   существующей партии, отсутствие timing metadata, metadata-only stale
   edit, один Undo для текста+правил, сохранение и восстановление.

В этот блок не включать exact MIDI/Online Sequencer clock, глобальное
наследование private markers, массовый каталог и замену StudioV1 workflow.
Лимит конвертера HTML — 6 MiB, редактора — 2 000 000 UTF-8 bytes. Превышение
второго лимита требует явного отказа с сохранением исходного материала.
Исторический контракт находится в `Release3175/Overlay/files/Tower Unite
Instrument Autoplayer/GUI/ImportPreparation.cs`, методы PrepareImport и
ApplyPreparedPause.

## Отдельный блок: versioned .NET draft bridge

Файл: `rust/crates/neon/src/bin/profile/draft_archive.rs`.

`decode` проверяет DraftEnvelope v1 и SHA-256 декодированной строки Snapshot.
Внутри доступны Document, RawNotation, HasRawDraft, CustomizedPauses,
ManualMidiBackup. Сейчас CustomizedPauses сохраняется только в точном
исходном JSON; `raw_draft` безусловно создаёт StudioV1. Сохранность raw bytes
ещё не означает переноса семантики старых пауз: `;` получает другой смысл.

Для подтверждённого notation-only Document данные достаточны: получить
правила через существующий bounded legacy reader, связать RawNotation с
LegacyTextV1 и применить CustomizedPauses только к существующим entries
этого snapshot. Повреждённый или timed Document не разрешает угадывать
диалект по пунктуации и брать правила из глобального профиля. Нужны явный
review/fallback и сохранность исходного envelope. ManualMidiBackup остаётся
отдельным проектом.

**Совместимость архива:** `load_checked` повторно вызывает Archive::build,
затем сравнивает manifest и файлы. Замена PN05-конвертера на PN07 на месте
сделает выпущенные PIANINO-LEGACY-DRAFT-1 архивы непроверяемыми. Нужны новая
версия bridge/manifest с прежним reader для v1 либо отдельно выбранный новый
производный архив. Прежний конвертер нельзя молча заменить.

`settings-review.v1` для CustomizedPauseCharacters хранит только private/
deferred marker. Восстановить из него символы и длительности нельзя.
CustomizedPauses внутри .NET snapshot привязан к конкретному Document и
подходит для отдельного моста лучше, чем глобальная строка другого профиля.
