# После I: узкий versioned .NET raw draft bridge

Read-only разбор 19.12.2026. Новый блок не реализован; исходники не менялись. Предложение: отдельный архив `PIANINO-LEGACY-DRAFT-2`, который переносит подтверждённый notation-only Document вместе с его RawNotation и документными manual-маркерами. Старый `PIANINO-LEGACY-DRAFT-1` сохраняет прежний конвертер и точные байты результата.

## Подтверждённый пробел и граница совместимости

`bin/profile/draft_archive.rs::decode` проверяет внешний .NET DraftEnvelope **Version=1** и SHA-256 UTF-8 декодированной строки Snapshot. `CustomizedPauses` сейчас только читается как строка и сохраняется внутри исходного JSON. `raw_draft` всегда создаёт `Dialect::StudioV1`; точное сохранение символа `;` поэтому ещё не сохраняет его значение старой паузы. `score` уже надёжно упаковывает исходный Document, а `checked_text` проверяет round-trip через существующий `.pianino` reader.

`load_checked` не ограничивается хэшами файлов: он вызывает `Archive::build` заново по primary.json/backup.json/history-index.json и сравнивает весь manifest и inventory. Если заменить текущий raw-конвертер на PNPROJ07 внутри прежнего HEADER, выпущенные v1-архивы перестанут проходить проверку. Внешняя .NET Version=1 и новая версия собственного архива — разные версии; первую менять не требуется.

## Предлагаемый конкретный v2 путь

1. Зафиксировать старые `convert/build` как v1. Добавить отдельный v2 builder и явные команды планирования/создания, например `--plan-legacy-draft-v2`, `--stage-legacy-draft-v2` и соответствующие history-варианты. Старые команды продолжают создавать v1. Создание допускается только в новом отдельном каталоге.
2. `load_checked` выбирает ровно один builder по заголовку `PIANINO-LEGACY-DRAFT-1` или `...-2`; неизвестный заголовок отказывает. После выбора сохраняются прежние проверки expected manifest SHA, полного пересобранного manifest, inventory и directory guards. Маркер `draft.manifest` и известные имена primary/backup .pianino можно сохранить.
3. V2 decode дополнительно извлекает `CustomizedPauses` из **того же проверенного Snapshot**, не из global settings. Для Document сформировать те же `Version: 3.2\n{document}\n` bytes и запросить `legacy::editable_text`. Только `Ok(Some(EditableText))` разрешает `LegacyTextV1`; timed notes/MIDI events, повреждённый или неподдерживаемый Document не разрешают угадывание диалекта по RawNotation.
4. Взять Normal/Fast/hold, delays и mappings из EditableText.rules. У существующих delay entries установить manual=true только при наличии их точного символа в документной строке CustomizedPauses; остальные остаются false. Не менять длительности, не создавать отсутствующие entries и не переносить маркеры между primary, backup или ManualMidiBackup. Дубликаты строкового множества можно устранить; отсутствующие/неподдерживаемые символы отмечать явным review, сохраняя исходный JSON. Новый типизированный результат и policy должны детерминированно входить в v2 manifest.
5. При HasRawDraft=true сохранить RawNotation байт в байт в `writing::Draft { dialect: LegacyTextV1(rules), resume:true, ... }`. При false использовать уже разобранный Document.text и resume=false: так manual-биты сохранятся для последующего явного открытия редактора, без автоматического показа сырого черновика. Предлагаемые anchor/caret/top — 0, поскольку Snapshot не содержит этих editor-полей. Упаковать через `writing::encode` в PNPROJ07 поверх проверенного исходного score, active=None. Ошибка синтаксиса самого raw draft допустима: остаются исходная партия и диагностируемый текст; raw нельзя предварительно компилировать и подменять им Document.
6. Если notation-only не подтверждён, сохранить точный envelope и, когда он валиден, отдельный score с явным review-статусом. Не выпускать для такого raw автоматически угаданный StudioV1/LegacyTextV1. ManualMidiBackup продолжает быть отдельным проверенным `*-midi.pianino`, без выдуманного Return MIDI отношения.

Все ограничения существующих readers сохраняются: внешний envelope до 128 MiB, legacy Document до 32 MiB, raw text до2 000 000 UTF-8 bytes, правила в пределах H. Строку manual-маркеров следует дополнительно ограничить размером допустимого BMP-множества до 65 536 UTF-16 единиц; недопустимое содержимое требует review, без усечения. Пути Source/PlaylistPath из JSON остаются метаданными, не источниками файлов и не командами.

## Что переиспользуется и какие потребители проверить

H уже предоставляет `legacy::editable_text`, Rules validation/канонический LRT1, `Dialect::LegacyTextV1`, PNPROJ07/08 и обычный recovery/editor с сохранением ошибочного raw. Для этого source-bound моста нужен PNPROJ07; PNPROJ08 не нужен, пока правила нельзя получить из валидного Document. `checked_text` следует дополнить явной сверкой восстановленного dialect/rules, а не только Pad.text.

I даёт готовую проверку последующего поведения: открытый v2 draft должен сохранять импортированный manual `;` при Replace VP-карточкой, обновлять разрешённые автоматические паузы и отменять текст+правила одной операцией. Сам detached migration не должен пользоваться live Book apply или создавать Undo-историю.

Точки интеграции: `plan.rs` — команды/аргументы; `draft_archive.rs` — version dispatch и rebuild; `draft_history.rs::selected/check` — выбор файлов из обоих форматов; `preparation_status.rs::Kind::Draft` — проверка обоих заголовков. `publication.rs` уже публикует `draft.manifest` через pending/ready; новый маркер не нужен. Существующий `PIANINO-APPLIED-DRAFT-HISTORY-1` может остаться тем же при неизменной схеме: selection уже связывает digest конкретного архива и SHA каждого выбранного проекта. Profile binary остаётся offline: ему не требуется HTML/network module блока I.

.NET основание: `CaptureStudioDraft` сохраняет отсортированное множество manuallyCustomizedPauseChars в CustomizedPauses; восстановление заново заполняет это множество из выбранного draft. Глобальный `CustomizedPauseCharacters` в `legacy_settings.rs` остаётся private/deferred и не является источником этих правил.

## Малые synthetic acceptance fixtures

| Проверка | Ожидаемый результат |
| --- | --- |
| Опубликованный v1 golden + новый checker | Точные manifest/files/SHA и PN05 остаются прежними; v1 не пересобирается v2-конвертером. |
| Notation-only `q;w r:s`, ;55 manual, :0 automatic, space20, mapping и отдельный MIDI backup | PN07 сохраняет raw/rules/manual bits; исходный Document и отдельный backup побайтно неизменны. |
| Raw с CRLF/Unicode и незавершённым `[` | Save/restart сохраняет raw и last-good Document; диагностируется ошибка, autoplay отсутствует. |
| Разные CustomizedPauses у primary/backup, отсутствующий символ, дубликат и неверный UTF-16 | Нет глобального наследования/создания пауз; неоднозначное содержимое явно требует review. |
| Timed Document и повреждённый envelope | Нет guessed legacy editor; исходный JSON сохранён, валидный exact score доступен отдельно. |
| Plan→stage: смена Snapshot/markers/index; tampered PN07/LRT1; удалён исходный каталог | Stale/tampered отказ, исходники и готовые каталоги не переписываются; sealed archive проверяется автономно. |
| Выбор v1+v2 в draft_history + H/I tiny native route | Только явные detached manual versions; manual пауза переживает VP Replace и единый Undo/Redo. |

Базовые tests находятся в `draft_archive.rs`, `publication_tests.rs`, `baseline/tools/profile_disk.py`. Последний уже жёстко проверяет PNPROJ05 для старого маршрута — оставить этот gate и добавить отдельный v2 сценарий. Независимый reader может переиспользовать H/I PNPROJ07/LRT1/PNTR decoder; synthetic fixtures и их selftests не объявляются native приёмкой. Полноразмерные плейлисты для этого блока не требуются.

## Контрольные SHA-256 прочитанного кода

| Файл | SHA-256 |
| --- | --- |
| `rust/crates/neon/src/bin/profile/draft_archive.rs` | `d599c463a5a64d77fac298df67b220dd97f6ea9d19198d1d78242977d9a8dbf0` |
| `rust/crates/neon/src/bin/profile/draft_history.rs` | `bfb6decca8bae5d0a4e3adb62e464ad52ef42e8924b129c3477888dcef1cbc54` |
| `rust/crates/neon/src/bin/profile/preparation_status.rs` | `e540e279b81a8fe80535159c75d0e9d5377b7fb9939fef963e7b0d5a59bba8d8` |
| `rust/crates/neon/src/bin/profile/plan.rs` | `54f813783c961fb28c573c3d049455ca22b587b760d4aa2308533c0a39078e31` |
| `rust/crates/midi/src/legacy.rs` | `2b88a18644e18d5334b653c873187a82edad3335357096857206167f01c1c500` |
| `rust/crates/midi/src/project_file/writing.rs` | `293416eb9004686c6187c0f9359f5c58b4a1c40a82e595cf17488e40dd3eed3e` |
| `Release3175/Overlay/files/Tower Unite Instrument Autoplayer/GUI/GraphicalUserInterface.DraftHistory.cs` | `c0c18d8ab0acf9d0a540ecf88d98bd2be67e715e4f9d896f2030f096c05104c9` |
