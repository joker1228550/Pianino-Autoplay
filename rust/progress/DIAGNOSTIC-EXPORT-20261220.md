# Локальный диагностический отчёт и состояния распознавания — 20 декабря 2026

## Состояние блока

Реализованы bounded экспорт записанных состояний нативной очереди распознавания в общий диагностический ZIP и доступный native Win32 диалог «Диагностика и отчёт». Linux regression tests и Windows GNU compile check завершились успешно. Настоящий Windows UIA запуск нового focused gate на момент этого отчёта **ещё не выполнялся**; native execution и независимый Linux readback нужны после публикации общего коммита. Это программный блок приёмки, а не утверждение о завершённой производственной или музыкальной приёмке.

Ранее `OpenDiagnostics` возвращал пользователя в центр уведомлений, а producers не выдавали этот intent. Теперь поиск настроек «диагностика» открывает настоящий диалог. Ошибки без собственного действия предлагают тот же переход из уведомлений. Пункт не назначает новую клавишу и не меняет старые форматы файлов клавиш.

## Реализованное поведение

Диалог предлагает текущий профиль и требует явно выбрать новую папку результата. Очередь распознавания и попытка переноса включаются отдельными флажками и отдельными корнями. Сначала пользователь получает ограниченный, типизированный список разделов и размеров. «Сохранить отчёт» становится доступно только после просмотра. После записи приложение отдельно запускает проверку готового архива; только её точный ответ переводит интерфейс в состояние успеха. Архив не отправляется.

Выбор профиля, источников, флажков или папки результата отзывает просмотр. Изменение disabled edit через программный интерфейс также отменяет текущую работу. Кнопки запуска недоступны до завершения owned worker. Отмена и закрытие отзывают авторизацию даже для позднего успешного ответа. Обычное закрытие ожидает cancel/reap асинхронно; вынужденное уничтожение окна отменяет и присоединяет собственный supervisor, чтобы процесс и его дочерние процессы не оставались без владельца.

Общий CLI сохраняет старые формы и добавляет явный корень распознавания:

```text
--plan-diagnostics <profile> <sections> <attempt|-> [recognition-root|->]
--export-diagnostics <profile> <sections> <attempt|-> [recognition-root|->] <plan-sha256> <new-output>
--check-diagnostics <output> <receipt-sha256>
```

Раздел `recognition` требует отдельного корня. Без него очередь не обнаруживается и не обследуется. `recognition.txt` содержит только агрегаты и фиксированные перечисления: записанные/текущие `preparation-incomplete`, `queued`, `running-or-interrupted`, `cancel-requested`, `ready`, `no-notes`, `failed`, `cancelled`, `interrupted`, `timed-out`; неполные публикации, отсутствие/несоответствие размера payload, незавершённые audio stages. Само отсутствие pending-файла не означает успеха. `ready` означает записанный outcome, а не проверенную музыку или живой worker.

Аудио, MIDI, checkpoints, модели и содержимое незавершённых audio stages не читаются этим инспектором. Пути, ID задач, input/model hashes, частный текст и локальный confirmation не попадают в ZIP. В отчёте прямо указаны `readiness=not-authorized`, `live-worker=not-observed` и `*-integrity=not-inspected`. Повреждённые, противоречивые, слишком большие, перенаправленные метаданные и разрывы поколений отклоняют весь отчёт вместо молчаливого пропуска.

## Границы и заключительный аудит

- **Согласованность источника.** Два metadata-only снимка должны совпасть. Локальный binding включает все прочитанные метаданные и инвентари, не публикуя их. Изменение метаданных при неизменных публичных счётчиках изменяет confirmation. Экспорт повторяет проверку до создания результата и непосредственно перед ready-marker. Изменение payload при сохранённом размере намеренно не выдаётся за проверку его целостности.
- **Границы чтения.** До 128 задач, 64 попыток на задачу, 4096 записей корня, 32 записей попытки, 4096 байт на известный metadata-файл и 16 МиБ metadata на снимок. Готовый `recognition.txt` ограничен 8192 байт. Общий ZIP использует существующую границу 32 МиБ payload; UI принимает plan не более 4096 байт и показывает только whitelist-разделы.
- **UI и выполнение.** Сканирование, запись, хеширование и повторная проверка выполняются в отдельном companion через существующий bounded Job supervisor, 60 секунд на команду. Диалог не перебирает и не проверяет предлагаемые имена папок: picker формирует отдельное имя, а create-new проверяет companion. Win32 поля ограничены 32768 UTF-16 code units; перечень результата — read-only edit со скроллом. Основное окно отключено на время модального диалога, Escape и Close идут через один cancel path.
- **Папка результата.** Использованы существующие `checked_path`, `outside_lab`, `Directory`, exact inventory и ready-last publication. Сетевые/неоднозначные Windows paths, reparse points, вложенность в выбранные источники, существующая папка и изменённая идентичность каталога отклоняются. Конкурирующая запись в готовый результат обнаруживается проверкой его состава/байтов. Это не новая песочница против процесса, способного враждебно менять все filesystem objects: сохранена точная граница существующего `destination` API.
- **Отмена.** Неполная новая папка не удаляется автоматически. Поздняя отмена может оставить уже записанный архив, однако UI не подтверждает его готовность после отмены. Supervisor уничтожает только свой Job и дочерние процессы. Нормальный UI не выполняет синхронный join; final join относится к вынужденному shutdown.
- **Интеграция.** Busy state учитывается в update activity. В основном WM_CLOSE добавлены guards диагностики и согласованный `browser_window::close_guard`. Cleanup и dialog message pump включают новое окно. Поиск настроек и accessibility имеют отдельный `controls.open-diagnostics`.

## Выполненные проверки

Рабочий каталог команд Cargo: `rust`. Общий target: `/workspace/scratch/768dc7f4b159/cargo-target`, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`. Ни одного нового большого target не создавалось.

| Команда | Наблюдённый результат |
|---|---|
| `cargo test --offline -p pianino-neon --bin pianino-profile diagnostics -- --test-threads=1` | **14 PASS**, в том числе 8 новых metadata-only recognition tests; `/tmp/pianino-recognition-diagnostics-tests.log` |
| `cargo test --offline -p pianino-neon --bin pianino-profile plan::diagnostic_export -- --test-threads=1` | **8 PASS**, в том числе 3 новых общих recognition-export tests; `/tmp/pianino-diagnostic-export-tests.log` |
| `cargo test --offline -p pianino-neon --lib diagnostic_report -- --test-threads=1` | **3 PASS**: точный typed preview, отдельный readback, отзыв/расходование review |
| `cargo test --offline -p pianino-neon --bin pianino-neon shortcuts::tests -- --test-threads=1` | **26 PASS**, включая новые запросы поиска и старые форматы/назначения; `/tmp/pianino-diagnostics-search-tests.log` |
| `cargo check --frozen -p pianino-neon --bin pianino-neon --tests --target x86_64-pc-windows-gnu` | **exit 0**, 27.36 секунды; `/tmp/pianino-diagnostics-windows-check.log`. Это compile check, не исполнение PE. Позднее picker получил чистую генерацию имени вместо filesystem probes. |
| `python -B rust/baseline/tools/diagnostic_export_receipt.py --self-test` | **6 negative reader controls PASS**; `native_execution=false` |
| Python AST, YAML parse; `git diff --check`; scoped `rustfmt` | **PASS** |

Важные новые случаи Rust: cancel/retry/started/recovery/no-notes цепочка; Ready с повреждённым payload не превращается в integrity claim; missing payload остаётся видимым; повреждённые, конфликтующие, превышающие границы метаданные; разрыв поколений; лимит задач; symlink refusal на Unix; незавершённый audio stage без чтения содержимого; одинаковые публичные counts с разным локальным binding; opt-in root; неизменность источников; отделение diagnostics ZIP от library ZIP.

## Точный следующий native gate

`.github/workflows/pianino-diagnostic-export-focused.yml` запускается через push ветки `verification/diagnostic-export-*` или `workflow_dispatch` после доступности workflow. Windows Server 2022 собирает точный Studio/companion, выполняет focused Rust tests, затем `diagnostic_export_window.py`. Источник должен дословно совпадать с Git commit; fixtures синтетические, assets и бинарные файлы сохраняются.

Native script проходит обычный UIA-маршрут Home → настройки → поиск «диагностика» → диалог; наблюдает 8 состояний; проверяет opt-in, недействительный старый plan после реального cancel/retry очереди, успешный экспорт с независимой проверкой, повреждение queued marker, disabled actions, read-only доступный отчёт, фактические непересекающиеся native controls и возврат управления владельцу. 14 CLI вызовов создают настоящую локальную очередь без модели и inference; сохраняются три разных диагностических ZIP и UIA transcript. Linux reader отдельно проверяет ZIP members/CRC/receipt/member hashes, redaction, записанные состояния и сохранённые исходники, не исполняя PE.

Отмена supervisor и deadline проверяются существующими native `win::recognition::command::tests`; отзыв позднего ответа и изменённого выбора проверяются `diagnostic_report::tests`. Native UIA script данного блока проверяет закрытие свободного диалога; он **не выдаёт** этот сценарий за наблюдение закрытия во время долгой операции. Проверка поведения устройства/игры, Narrator, physical DPI, музыкальная точность и полный production gate в этот focused scope не входят.

## Файлы блока

Новые:

- `rust/crates/neon/src/bin/profile/recognition_diagnostics.rs`
- `rust/crates/neon/src/bin/profile/recognition_diagnostics_tests.rs`
- `rust/crates/neon/src/bin/profile/diagnostic_recognition_tests.rs`
- `rust/crates/neon/src/diagnostic_report.rs`
- `rust/crates/neon/src/win/diagnostic_export.rs`
- `rust/baseline/tools/diagnostic_export_window.py`
- `rust/baseline/tools/diagnostic_export_receipt.py`
- `.github/workflows/pianino-diagnostic-export-focused.yml`
- `rust/progress/DIAGNOSTIC-EXPORT-20261220.md`

Изменены:

- `rust/crates/neon/src/bin/profile/{recognition_queue.rs,diagnostic_export.rs,plan.rs}`
- `rust/crates/neon/src/bundle/zip.rs`
- `rust/crates/neon/src/{lib.rs,shortcuts.rs,win.rs}`
- `rust/crates/neon/src/canvas/shortcuts.rs`
- `rust/crates/neon/src/win/{shortcuts.rs,notice_bridge.rs,accessibility/scene.rs}`
- `rust/baseline/tools/accessibility_client.cs` — только allowlist класса нового окна в CI-клиенте.

Этот агент не менял общие `RUST_PROGRESS_RU.md` и `ACCEPTANCE_RU.md`, не выполнял stage/commit, публикацию или отправку пользовательских данных.
