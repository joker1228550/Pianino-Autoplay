# Следующий блок: пользовательские паузы и tempo nudge

**Read-only разбор исходников, не результат приёмки.** Срез: `53c510534b7af94f1ee12f8afd0e308a4d28fad1`, чистое рабочее дерево на момент проверки. Репозиторий `/workspace/scratch/faf6ca846472/Pianino-Autoplay`; ниже пути относительно него. Исходная записка — `f-next-settings-gap-review.md`. Код приложения не изменён; тесты, legacy PE, пользовательский набор и внешние источники не запускались.

## 1. Подтверждённый пробел

Rust уже воспроизводит сохранённые `Delays`, `NormalDelayMs`, `FastDelayMs`, удержания и mappings старых файлов: `midi/src/legacy/text.rs::compile`, `legacy/json.rs::Document::prepare`. Исходные байты остаются в `Project`/проектном envelope. Это **не потеря пауз при существующем импорте**.

Не хватает редактируемой связи между текстом и этими правилами. `legacy::Parsed` возвращает готовые attacks/events, но не исходную таблицу и текстовую модель правил. `project_file::writing::Draft` хранит только `text/anchor/caret/top/resume`; `notes::writing::Editor` компилирует исключительно новую нотацию, а saved baseline сравнивает только строку. `Pad::Change` и Undo/Redo тоже содержат только текстовые splice и положение курсора. Поэтому сохранение двух profile-полей само по себе не создаст ни редактируемые паузы, ни корректные Undo/recovery.

Новая грамматика `midi/src/notation.rs`, `notation/parse.rs::score` имеет другой контракт: `;` вне timing suffix начинает комментарий, `-` задаёт паузу шага, `<bpm=...>` меняет сетку, явные длительности имеют приоритет. Legacy lookup delay выполняется по **сырому символу до пропуска whitespace и alias**, включая возможную пользовательскую задержку для пробела. Эти грамматики нельзя объединить проверкой наличия `;` или скрытым включением checkbox.

## 2. Точная старая семантика

Основной источник: `Release3183/Overlay/files/Tower Unite Instrument Autoplayer/GUI/GraphicalUserInterface.cs`; worker-импорт: `Release3175/Overlay/files/Tower Unite Instrument Autoplayer/GUI/ImportPreparation.cs`.

| Действие | Исполняемый контракт |
|---|---|
| «Темп ниже» / «Темп выше» | `NudgeTempo(1.1)` / `NudgeTempo(1.0 / 1.1)`. Это множители **задержки**, а не умножение BPM на ту же величину. Normal/Fast вычисляются через `Math.Round(decimal_value * (decimal)factor)` и clamp. Runtime-конструктор GUI поднимает оба maximum до 3 600 000; minimum в Designer равен 1. |
| ApplyTempoToCustomization=false | Меняются Normal/Fast; таблица пользовательских пауз не меняется. |
| ApplyTempoToCustomization=true | `NudgeCustomPauseDelay` вызывается только для `';'`, `':'`, `','` и только если entry уже существует. Для каждого: `Math.Round(existing.Time * factor)` по **double**, затем clamp 0…3 600 000 и целое значение. Затем символ становится manual **даже если число осталось прежним из-за округления/нуля/clamp**. Прежняя manual-пометка не исключает явный nudge; отсутствующая entry не создаётся. |
| «Темп пауз ниже/выше» | `NudgeCustomDelaysOnly` меняет те же три существующие записи независимо от checkbox, Normal/Fast не трогает. Другие пользовательские символы сохраняются. |
| Ручное добавление/изменение | `AddDelayButton_Click`, `CustomDelayTimeBox_ValueChanged`: сохранить delay и добавить символ в manual set. Заполнение полей при выборе строки защищено `isPopulatingDelayFields`, поэтому само выделение строки не должно создавать manual change. |
| Удаление / удаление всех | Удаляется соответствующая manual-пометка / очищается весь набор. Это позволяет последующей автоматической рекомендации снова создать отсутствующую паузу. |
| Автоматические рекомендации | `PrepareImport`: паузы обрабатываются только при `!exact && (!append || !hasPrevious)`. `ApplyPreparedPause` не меняет ничего при отсутствии рекомендации или manual-пометке; иначе проверяет значение и обновляет/создаёт entry. Автоматическая запись не становится manual. |
| Сохранение и загрузка marker set | `SaveUserSettings`: отсортированная строка `CustomizedPauseCharacters`. На startup учитываются только символы, реально существующие в текущих `Autoplayer.Delays`. Это набор символов, **не длительности**. В GUI он живёт на уровне формы/профиля; сам по себе не идентифицирует документ. |

`Math.Round` здесь означает ties-to-even; не заменять его обычным Rust `round()`. Существенно сохранить различие decimal-пути Normal/Fast и double-пути custom delays. Для Normal/Fast допустим отдельный ограниченный алгоритм для двух направлений nudge; эквивалентность старому decimal выражению нужно обосновать/проверить до публикации. Для custom delay — binary64 multiplication и `round_ties_even()` с указанным clamp; не подменять рациональным множителем без проверки midpoint-случаев. Уже есть локальные образцы `round_ties_even` в `legacy/fingerprint.rs` и `catalog_virtual/timing.rs`.

Константы трёх символов подтверждены `src/Tower Unite Instrument Autoplayer/Core/VirtualPianoImporter.cs`; упоминание точки в отдельных комментариях GUI не является контрактом. `Release31710/.../GUI/PlaybackControls.cs` отключает checkbox для busy/timed документа. Нельзя этим блоком заявить изменение точного MIDI темпа или исполнительных P09-параметров.

## 3. Предлагаемая минимальная модель и граница реализации

**Цельный первый scope — редактирование правил старой текстовой партитуры в явно обозначенном legacy-диалекте.** Это инженерное предложение, не уже существующий API.

```text
EditableDraft {
  dialect: StudioV1 | LegacyTextV1,
  text,
  legacy_rules: None | {
    normal_ms, fast_ms, hold_ms,
    delays: sorted map<one UTF-16 character, { milliseconds, manual }>,
    mappings
  },
  caret, anchor, viewport
}
```

- `StudioV1` оставляет нынешний parser без изменений: `;` остаётся комментарием. Старые PNPROJ05/06 без нового discriminant читаются именно так. Не угадывать диалект по расширению, наличию punctuation или профилю.
- `LegacyTextV1` выбирается явно при создании редактируемой копии **notation-only** старого документа. Существующий `legacy::text` reader/compiler сохраняет свои rules, Normal/Fast, hold и mappings; `;` здесь может быть delay. UI, help, syntax highlighting и compile dispatch знают этот mode. Обычный «Как текст» с новой нотацией должен сохранить прежний маршрут; для старой копии нужен явный вход/название.
- Поддержать все уже допустимые legacy delay-символы, а nudge ограничить тремя стандартными. Использовать нынешнюю валидацию: один допустимый UTF-16 символ, отсутствие дубликатов, задержка 0…3 600 000; запрещены `[ ] { }`, NUL/CR/LF/TAB. Не нормализовать ключи delay через note aliases. Mappings и hold нужны для точной компиляции, даже если первая панель их только сохраняет и не редактирует.
- Expose typed исходные правила из **того же** bounded legacy reader, без второго JSON parser. `Document::prepare` уже различает notation-only и TimedNotes; JSON с MidiEvents без TimedNotes отвергается. Для TimedNotes/MidiEvents не выдавать отображаемую Notes-строку за editable legacy timing: оставить существующую явную новую текстовую копию и точный источник отдельно.
- Компиляция legacy draft должна создавать допустимый самостоятельный PNTR performance через существующие legacy compiler/SMF-компоненты. Сохранить legacy hold и независимый Fast, а не заменить их новым 80%-hold и Fast=Normal/2. Нельзя просто передать raw legacy строку в `notation::compile` или заменить каждую паузу фиксированным `-<ms>` и затем обещать динамическую связь с таблицей.
- `ApplyTempoToCustomization` — сохраняемая настройка поведения **следующего явного nudge**. Команда захватывает её значение. Таблица и manual-биты входят в документный draft. Старый глобальный marker set переносится только при явной привязке к просмотренному набору Delays; автоматическое наследование частных markers произвольной другой композицией в этот scope не включать.

`settings-review.v1` уже содержит review bool, но для CustomizedPauseCharacters хранит только `deferred-private`; из него невозможно восстановить символы. Для явного переноса потребуется проверенный исходный `user.config`/его сохранённая точная копия, отдельный bounded reader известного поля, hash источника и preview пересечения с Delays текущего документа. Не превращать редактируемую таблицу в непроверенную глобальную строку и не сохранять неизвестные private/secret значения в публичном ledger.

## 4. Транзакции, Undo, сохранение и идентичность

1. Панель работает с отдельным candidate `(text/dialect/rules)` и captured document/editor revision. Nudge меняет Normal/Fast и затронутые pauses/manual-биты **одной** транзакцией. Cancel не меняет живой draft, last-good performance, исходник или настройки. Auto-import body + разрешённые suggestions также должен быть одной транзакцией; точный импорт/append к имеющейся партии не переопределяет паузы.
2. Разделить «применить правила к черновику» и существующее «Применить текст к партии». Незавершённый аккорд может оставаться сохраняемым draft вместе с валидными правилами; при этом старый playable performance не подменяется. Для применения/прослушивания — compile candidate и audio preflight, затем повторная проверка captured identity. Ошибка не возвращает старую музыку под видом результата нового текста.
3. `Editor::baseline`/dirty и semantic revision должны учитывать text + dialect + rules + manual-биты. Только caret/viewport не создают смысловую правку. Metadata-only change, в том числе manual=false→true при неизменном ms, обязан становиться dirty и запускать существующее versions recovery.
4. Нужен **единый хронологический Undo/Redo** для текстовых splice и rule deltas. Два независимых стека непригодны для последовательности «nudge → печать → undo → undo». Переиспользовать bounded `Pad::Change` и view restoration, расширив/перенеся владение history на документный уровень; составная команда хранит небольшие deltas. Не клонировать весь Pad/2 MB текста на каждый ввод. Текущие `win/writing.rs` прямые `e.pad.undo()/redo()` потребуют dispatch через Editor. Undo history остаётся transient, как сейчас; restart должен сохранять итоговый content, не обещать долговечный стек.
5. Для dialect/rules нужен новый versioned envelope, условно PNPROJ07/08 для source-backed/loose draft. Не расширять молча существующие 05/06 flags. Без новых данных продолжать читать/писать прежние схемы. В новый digest входят весь draft и правила; обновляются bounded lengths, verify/read/recovery preview. Сохранить отделение immutable original source, last-good active performance и потенциально ошибочного draft, а также original-digest binding для `same_origin`.
6. Переиспользовать `project_file::publish`: stage/create_new, sync, expected revision и original-source check, сохранение копии при конфликте. Источник `.autoplay` не переписывать. Для `.pianino` общий источник сохраняет прежний digest, compiled performance получает собственную идентичность; изменение manual-бита может не менять PCM, но меняет draft digest/revision.
7. Worker guard должен проверять не только Project pointer/revision, но и semantic editor/rules revision, иначе metadata-only edit пропустит позднюю компиляцию или suggestion. Сохранить `win/document/loading.rs::Guard`/epoch подход и `session::Store::save_checkpoint(expected, Pin)`: старый history writer не может заменить pin нового документа. `Book::recovery_bytes` должен включать новые rules и восстанавливать их только в отдельную выбранную копию без autoplay.

Есть два разных текущих лимита: legacy notation — 2 млн UTF-16 units, новый Pad/draft — 2 млн UTF-8 bytes. Часть валидного legacy Unicode-текста может не помещаться в редактор. Нужен явный bounded отказ от editable-copy с сохранением исходного просмотра/исполнения; тихое усечение недопустимо.

## 5. Переиспользуемые компоненты и затрагиваемые файлы

| Область | Существующая основа / конкретные точки |
|---|---|
| Typed legacy rules и compile dispatch | `rust/crates/midi/src/legacy.rs`, `legacy/text.rs`, `legacy/json.rs`; новый небольшой rules-модуль. `notation.rs`/`legacy_stream.rs` — общий PNTR performance, `notation/parse.rs` сохраняет StudioV1 grammar. |
| Draft codec и hash identity | `rust/crates/midi/src/project_file/writing.rs`, `project_file.rs`: `Draft`, `check_projects`, `verify`, `same_origin`, лимиты, новый codec discriminator. |
| Транзакционная модель редактора | `rust/crates/neon/src/notes/writing.rs`, `notes/writing/composition.rs`, `notes/writing/recovery.rs`, `notes/pad.rs`, `notes/pad/syntax.rs`; новый timing-draft/rules panel model. |
| UI, применение, preview | `rust/crates/neon/src/win/writing.rs`, `canvas/source/notation.rs`, `text_commands.rs`, source/Take preflight; доступность через существующие scene/actions modules. Название диалекта и область параметра должны быть видимы. |
| Preference и явный legacy transfer | `desktop_settings/disk.rs` + patterns из `playback_settings.rs` и `win/playback.rs`; `legacy_settings.rs`, `bin/profile/plan.rs`/связанный проверенный config reader только при добавлении explicit transfer. Не считать нынешний redacted ledger таблицей. |
| Import suggestions | `catalog_virtual.rs`, `catalog_virtual/notation.rs`, `catalog_virtual/timing.rs` уже дают converted notation, Normal/Fast и три оценки. Добавить применение к captured editable rules с manual/exact/append guards; сами оценки не объявлять точным MIDI clock. |
| Restart/history/source guards | `notes/writing/recovery.rs`, `win/versions.rs`, `recovery/preview.rs`, `session.rs`, `win/document/loading.rs` — переиспользовать текущую цепочку, добавить semantic draft identity. |

Это следующий программный блок для **старого текстового документа/его явной копии**: правила → preview/draft Apply/Cancel → общий Undo/Redo → Save/Save As → restart/recovery → повторное прослушивание. Его нельзя объявлять принятым только по успешному bool persistence или по текущему G repeat proof. Точная MIDI tempo-editing, P09/внешняя клавиатура, автоматическое применение глобальных private markers ко всем файлам и изменение StudioV1 `;`-комментариев в предложенную границу не входят. Проверки нового блока ещё не написаны и не выполнены.
