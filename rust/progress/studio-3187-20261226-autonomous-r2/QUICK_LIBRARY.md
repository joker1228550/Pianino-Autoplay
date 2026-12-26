# Компактная библиотека: фильтр, отмена и допуск навигации

## Новая фактическая Windows проверка

Объединённый `f201f0397e0e9632b2dfbb94002826dd84cdbe34` прошёл [R2 Windows и Linux 51924334099](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51924334099). Все 13 unit cases исполнены на Windows; отдельный обычный UI-маршрут дал 45 UIA-команд, два PNG и один штатный выход. Фильтр A сохранён при отложенном Open; loaded_id меняется с B на A только после decode, проигрывание не запускается. Отдельный Escape очищает фильтр, затем восстановлены A selected/B loaded и исходные байты PNLib. Windows/Linux/дополнительный root readback совпали побайтно. [Исходные результаты](evidence/f201f03-ci/compact-check.json), [визуальная проверка](evidence/f201f03-ci/compact-visual-review.json). Физическая приёмка не заявляется; дальнейшие typed-изменения имеют другой исходник.

База реализации — `d811aa8`. Это исправление воспроизводимых пользовательских
сценариев компактной библиотеки в текущем R2. Полная приёмка T15/T34 и физическая
приёмка не заявляются.

## Подтверждённые отказы и изменение поведения

В `win/music/quick.rs::tick` успешное завершение отложенного Open, тайм-аут и
исчезновение панели очищали `query`. Открытие после остановки проигрывателя
неожиданно возвращало весь список, хотя обычное открытие сохраняло фильтр.
Стрелки, Page Up/Down, Home/End вызывали `select` напрямую и могли менять выбор,
viewport и привязанные к строке намерения при визуально отключённых строках.
Мышь и UIA уже проверяли доступность. Escape отменял pending/import вместе со
сбросом поиска. После отмены pending оставался статус «Переключаем композицию…».

Теперь завершение pending возвращает исходный зафиксированный Id и сохраняет
query, строки, индекс позиций, выбор и viewport. При отказе или отмене
одноразовое намерение перехода к игре снимается. Escape сначала закрывает
модальное меню/редактор либо отменяет текущую операцию; отдельный Escape при
отсутствии операции очищает применённый поиск. Статус явно сообщает об отмене.
Импорт остаётся занятым до наблюдения окончания его worker. Даже уже
завершившийся, но ещё не принятый owner поток не публикует файлы после Escape.

`quick_library.rs` содержит единственное production-определение прежнего
`State`, извлечённое из Windows-адаптера. Обработчики мыши, клавиатуры и UIA
используют общий `navigate`, который проверяет тот же `enabled(Row, loading)`
до изменения выбора. `select` теперь закрыт внутри контроллера. Каталог,
HWND, запуск worker, открытие документа и таймер остались в Windows-адаптере.
Реальный commit импорта перенесён в `State::poll_import` без изменения правил
записи, чтобы тестировать owner-границу непосредственно.

HelpText обычного UIA-списка сообщает точный применённый фильтр:
`Фильтр по названию: <query>`. При пустом фильтре HelpText пуст. Это доступная
пользователю информация, которая также позволяет native reader читать query
из настоящего интерфейса без нового диагностического сообщения продукта.

Гипотеза о stale `app.state` не подтверждена: существующий pending-success
вызывает `refresh`, а `refresh_view` обновляет `app.state` до `open_selected`.
Этот путь не менялся.

## RED и проверки

Сначала существующий State и тела обработчиков были перенесены без исправления
поведения. На них новый focused набор дал **5 FAILED / 1 PASS**: success,
timeout/hidden, disabled navigation, Escape pending и Escape completed import.
После исправления расширенный набор дал **13 PASS**: 12 новых проверок и
перенесённую проверку фильтра на 10 000 названий. Состояние View сравнивается
целиком, включая query, rows, positions, selected, first, changed и remove.

Проверены успешные Relative/Page/Home/End/Row, крайние смещения, нулевой
viewport, пустая выдача, несуществующая строка, активный редактор, pinned Id,
работающий и завершившийся импорт, отсутствие записи при отмене и единственная
публикация успешного импорта. Fixtures — синтетические локальные метаданные;
существующая или внешняя музыка не загружалась.

```sh
cd rust
cargo test --frozen -p pianino-neon --bin pianino-neon quick_library::tests
cargo clippy --frozen --workspace --all-targets -- -D warnings
cargo clippy --frozen --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
```

Linux и Windows/MSVC strict Clippy прошли. Cross-Clippy не считается
исполнением native Windows-кода. Четыре portable-проверки producer lifecycle
прошли: нормальный close после restore, unsupported display, отказ UI-проверки
и отказ восстановления. CLI `--help` и синтаксис Python проверены.

Логи этого прохода: [RED](evidence/quick-library/red.txt),
[GREEN](evidence/quick-library/green.txt),
[producer lifecycle](evidence/quick-library/scope.txt),
[проверки сборки](evidence/quick-library/checks.txt).

## Узкий native-сценарий, подготовленный к исполнению

```sh
python -B rust/baseline/tools/manual_feedback_window.py \
  Portable.zip output-directory exact-commit --compact-library-only
```

Этот tooling-only режим использует существующие оригинальные синтетические
fixtures A/B и их штатный decode barrier. Он открывает B и выбирает A обычными
UIA-действиями, проверяет Home/End и существующие редакторы компактной
библиотеки, затем выполняет **paused B → применённый фильтр A → Open → decode
barrier → idle A**. Во время decode и после публикации требуется фактический
query `A`, единственная строка A, сохранённый выбор и отсутствие автозапуска.
Отдельный Escape очищает фильтр; B/A восстанавливаются для обычного завершения.

R2 скрывает боковую библиотеку в узком клиенте. Поэтому новый режим использует
существующий `DisplayScope` для реальной поддерживаемой широкой рабочей области
и восстанавливает исходные дисплей/окно в `finally`. Unsupported и failed restore
не могут получить PASS. Полный прежний manual-feedback режим сохранён.

`check.json` имеет отдельные `schema=pianino.compact-library.native.v1` и
`scope=compact-library-only`; stdout — `COMPACT_LIBRARY_WINDOWS_PASS` только
после проверок, restore и штатного close. `physical_input`, `physical_sound`,
`physical_audio`, `physical_game`, `full_tz_accepted`, `production_acceptance` и
`forced_completion` остаются false.

`filtered_deferred_open` хранит исходные `before_open`, `during_decode`,
`after_open`, `after_explicit_filter_clear`, `restored`. В каждом: `row_count`,
`row_ids`, `selected_id`, `loaded_id`, `pending_or_import`, `player_phase`,
`load_active`, `decode_waiting`, `load_cancellations`, `editor_kind`, `menu_open`,
`filter_help`, `filter_query` и `command` — индекс последнего прочитанного
UIA-ответа в полном `compact_uia.commands`. Native-отмена импорта здесь не
заявляется; счётчик отмен сохраняется как наблюдение.

Для независимого чтения сохраняются реальные `compact-before.pnlib` и
`compact-after.pnlib`, `compact-filtered-ready.png` до очистки фильтра и
`compact-library.png` после восстановления B/A. `compact_display.prepared` —
неизменённый результат `DisplayScope.prepare()`, `compact_display.restored` —
результат `restore()` с фактической проверкой восстановления.

Фактическое исполнение нового narrow native-сценария **ещё не проведено**.
Root подключает его к следующему R2 Portable и отдельному независимому reader.

## Независимое чтение нового native-сценария

`unified_r2_compact_receipt.py` проверяет точный Portable/EXE/source, штатные
выходы приложения и отдельного UIA client, исходные ответы UIA с их длинами
и SHA256. Каждый снимок состояния привязан к собственному `node`-ответу
обычного списка. Фактический HelpText обязан содержать `A` до/во время/после
deferred Open; только отдельный Escape очищает его. Сверяются paused B,
Stopped B во время decode, Ready A и последующее восстановление B/A.

Сохранённые PNLib before/after должны быть побайтно равны точному A/B fixture,
а не только иметь одинаковые заявленные хеши. Оба исходных PNG проверяются
по SHA256, scanline, размерам и маркеру owned destination. DisplayScope
сохраняет исходный клиент 880×520 и восстанавливает его; прежняя R2-проверка
по умолчанию по-прежнему требует исходные 1280×720.

При peer review воспроизведены ещё два reader RED: ложный `physical_sound`
и посторонний индекс с согласованными внешними хешами. Они закрыты явными
проверками scope и точных fixture bytes. Refusal controls не являются
наблюдениями Windows. Workflow выполняет narrow route на том же Portable,
имеет ограниченное время, сохраняет первоначальную ошибку и требует
одинакового независимого результата Windows/Linux.
