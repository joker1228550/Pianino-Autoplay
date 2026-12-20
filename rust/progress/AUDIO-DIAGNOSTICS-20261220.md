# WASAPI: запись, журнал отправителя и явный анализ — 20.12.2026

## Статус и граница доказательства

Реализован следующий программный блок §13.5 `RUST_MIGRATION_3.18.7_RU.md` поверх общей базы `9540bc115db9bf2e0a3b601fb202a8c7575fd6d0`. Он включает native user route, собственный worker захвата, сохранение и восстановление, QPC реального P09 отправителя, отдельный запуск штатной recognition queue и проверенную привязку `heard.mid` к целому WAV. Изменения находятся в рабочем дереве; этот отчёт не объявляет их опубликованным релизом.

**Физический звук, микрофон, игра и реальное WASAPI-устройство при разработке блока не использовались.** Локальные тесты используют собственные пакеты и файлы. Отдельный Windows → Linux workflow подготовлен, но его исполнение на точном общем коммите C ещё требуется. GNU cross compilation подтверждает типы и Windows ABI declarations в коде, а не фактическую работу драйвера или слышимость.

Основные опубликованные исправления прежнего окна экспорта диагностики относятся к отдельному B gate и описаны в `DIAGNOSTIC-EXPORT-UIA-FIX-20261220.md` и `DIAGNOSTIC-EXPORT-TEXTPATTERN-FIX-20261220.md`. Этот звуковой блок их не подменяет.

## Пользовательский маршрут

В «Управлении» доступна команда **«Проверка звучания…»**: запрос `проверка звучания`, destination `9`, UIA `controls.open-audio-diagnostics`. Открывается собственное modeless окно `Pianino.Neon.Audio.Diagnostics`. Окно Studio остаётся доступным для намеренного запуска P09. Само открытие только перечисляет звуковые выходы в фоне; оно не включает запись, не выбирает выход автоматически и не начинает распознавание.

Пользователь выбирает конкретный render endpoint, новую папку с новым GUID, длительность 1–30 секунд и подтверждает предупреждение, что общий микс может содержать другие приложения. После «Записать» идёт отменяемый трёхсекундный отсчёт. «Стоп» сохраняет полученные пакеты; «Отмена» отличима от обычной остановки. Физический микрофон напрямую не открывается. При исчезновении выбранного выхода другой endpoint не подставляется.

После записи или открытия прежней папки «Проверить» читает полный набор ограниченных файлов. Готовый WAV, тишина, отсутствие пакетов, прерывание до WAV, ошибка устройства, неполная публикация и устаревший MIDI не смешиваются. «Восстановить» доступно только для полностью проверенного, но ещё не опубликованного результата. Удалённые или недописанные файлы не дорисовываются.

Распознавание запускается отдельной кнопкой. По умолчанию выбран экспериментальный Dettato; Basic Pitch выбирается явно. Модель — локальная папка Dettato или локальный ONNX-файл Basic Pitch. Автоматического скачивания нет. Пока идёт захват, другая тяжёлая задача recognition и готовое прослушивание не допускаются. Пока идёт выступление или прослушивание, анализ требует сначала остановить его. Обычный P09 во время записи разрешён.

`analysis=absent` означает отсутствие привязанного `heard.mid`, а не отсутствие предыдущих попыток. Неудачная recognition attempt остаётся в своей папке. Текст интерфейса не утверждает «анализ не запускался» после такой попытки.

## Захват и фактические наблюдения

`pianino_output::wasapi::capture::record` владеет COM apartment, IAudioClient и IAudioCaptureClient на одном worker thread. Формат: shared render loopback, stereo PCM16, 44 100 Hz. Пара успешного `GetBuffer`/`ReleaseBuffer` сохраняется и на ошибке обработки пакета. RAII guard вызывает Stop при выходе. Выбранный endpoint проверяется до подготовки папки; имя остаётся в локальном `take.json`, постоянный identifier сохраняется как SHA-256.

`Take` хранит реальные packet position, QPC100ns, frames и flags. По device positions учитываются вставленная тишина, overlap и truncation. Неизвестный или немонотонный QPC повышает отдельный счётчик, не скрывая достоверный разрыв device positions. По фактическому WAV рассчитываются начальная/конечная тишина и число clipping samples. В отчёте есть причина завершения: предел, Stop, Cancel, device error, no packets или interrupted. Частичный WAV после Cancel/device error сохраняется с правильными flags.

В `take.json` записываются `EndpointName`, `SystemMix=true`, `DirectMicrophoneCapture=false`, исходные packet observations, границы захвата QPC и журнал только собственных музыкальных клавиш P09. Нет keyboard hook и наблюдения посторонних клавиш. Идентификаторы других приложений или их содержимое не собираются.

Временная шкала отправителя получается **после принятого `SendInput`**, а не из GUI tick или планового времени ноты. QPC ticks переводятся через `QueryPerformanceFrequency` в 100 ns units, используемые `IAudioCaptureClient::GetBuffer`. SDK contract: <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer>.

В существующий фиксированный ACK собственного P09 helper добавлено поле QPC. Протокол получил `P9I2`, 40 bytes; запросы должны иметь QPC=0, READY/FINAL — точную исходную форму с QPC=0. Старый P9I1 и timestamp в запросе отвергаются. Timestamp сохраняется и тогда, когда принятое событие успело произойти до последующей потери фокуса. Утрата ACK не превращается в выдуманную успешную ноту.

Recorder включён только на явную запись. Он ограничен 16 384 edges, заранее выделяет ёмкость, использует `try_lock` на музыкальном пути и отмечает переполнение/неизвестный pitch/пропущенный timestamp как `lost`. Точная высота восстанавливается по реально удерживаемому Shift и mapping собственной музыкальной клавиши. На отпускании сохраняется высота принятого Down, даже если Shift уже отпущен. Voice, interaction, Shift и произвольные физические клавиши не становятся «нотами». Неоднозначные alias не угадываются.

## Сохранение, привязка и восстановление

Новая папка создаётся явно на локальном диске с private ACL. Retained directory identities, запрет symlink/reparse и create-new запрещают незаметную перезапись прежней записи. Parent identity проверяется между подготовкой и записью. Реальная exclusive lease `capture.lock` удерживается до конца capture или analysis; второй экземпляр получает отказ.

Порядок публикации: `capture.pending` → ожидаемый `capture.staged` → `capture.wav`/`take.json`/`sender.manifest` → полная повторная проверка → `capture.receipt` последним. Файлы синхронизируются. Неполная запись не получает финальную receipt. Recover разрешает только точное завершение полностью сохранённого образа и проверяет fingerprint выбранного состояния. Ошибка сохранения terminal marker сообщается явно вместе с причиной ошибки устройства.

Ограничения: WAV не больше 44 + 30 × 44 100 × 4 bytes; metadata не больше 4 MiB; MIDI не больше 32 MiB; packet count не больше 32 768; sender edges не больше 16 384; UI report не больше 4096 characters. Fingerprint не содержит выводимых приватных путей. Сама приватная запись может содержать системный звук, поэтому не включается автоматически в общий экспорт или телеметрию.

Analysis использует существующие queue/interfaces, а не отдельный inference backend. Новая `analysis-<run_id>` содержит настоящий JOB-4 с явными defaults, whole selection и сохранённым исходником. Успешный Outcome экспортируется существующим result exporter; `diagnostic_result_binding` проверяет canonical Spec всех версий, outcome, MIDI и closed inventory. Только после этого `AnalysisSession::finish` разрешает привязку к захвату.

Для привязки нужен SHA-256 и размер исходного **целого** WAV. Подготовленный вход должен быть самим WAV либо точной canonical whole preparation. Выделенный range того же оригинала отвергается. `analysis.staged`, `heard.mid` и `recognition-result.receipt` проверяются до создания финальной `analysis.receipt`. Подмена MIDI, старый MIDI без receipt, неполная публикация и неподходящий WAV не дают status completed.

CLI интерфейсы companion:

```text
--audio-diagnostic-inspect <root>
--audio-diagnostic-recover <root> <fingerprint>
--audio-diagnostic-analyze <root> <fingerprint> <run_id> <engine> <model>
--audio-diagnostic-attach <root> <fingerprint> <exported_result> <result_receipt_sha256>
```

Capture запускается собственным native worker только после явного GUI действия. Старый `--capture-loopback` сохраняет отдельный интерактивный consent.

## Сравнение нот и область выводов

Сравнение использует точный pitch, монотонное one-to-one matching и одну временную поправку для всего проверенного отрезка. Каждая нота используется один раз. Группа начинается от первой атаки и имеет окно 50 ms; поздние атаки не удлиняют её транзитивно. Поэтому десять нот аккорда дают один голос при оценке времени.

Для смещения нужны минимум три совпавшие независимые группы. Поиск ограничен ±2 s с сеткой 5 ms; затем одно глобальное уточнение по равновесным медианам групп. Отдельного смещения для каждой ноты и octave fallback нет. Выводятся количество пар и независимых групп, общее смещение и размах групп. Число сравниваемых атак ограничено 4096 с каждой стороны.

Разрывы capture, потерянные sender edges, несогласованные QPC, несколько sender sessions и недостаток групп запрещают оценку задержки. Фраза о системном миксе видна постоянно: совпадение микса не доказывает внутреннее принятие команд конкретной игрой. Даже положительный расчёт не считается физической приёмкой.

## UI lifecycle и ограничения платформы

GUI thread не читает WAV, не выполняет inference и не владеет WASAPI COM. Фоновые команды используют существующий owned Windows Job supervisor, пределы stdout/stderr и timeout. Обычное закрытие запрашивает отмену, сохраняет окно до освобождения worker и не принимает поздний ready. Смена root, модели или параметров меняет revision и отменяет pending task. Ошибки очищают ранее выданное разрешение Analyze/Recover.

Native layout содержит 26 элементов, client 780×600 при 96 DPI; report — настоящий readonly multiline Edit/Document с полным UIA TextPattern. Poll timer устанавливается до запуска worker; отказ `SetTimer` закрывает окно без запущенной фоновой задачи. Owner остаётся включённым. Main close/update guards учитывают занятую диагностику.

Windows unit test специально задерживает настоящий JoinHandle и завершает его успешным report **после** Cancel, source change или Close. Проверяется удержание pending до join, отмена сигнала, удаление observed authority и итоговый stage, а не один только bool. Отдельный native producer проверяет реальные HWND/UIA controls; unit test не выдаётся за UI execution.

Остаются аппаратные gates: реальный selected output, silent/no-packet/disconnect, Stop/Cancel на выбранном драйвере, слышимость и частота capture, обычное P09 в игре, внешняя MIDI цепь, реальные модели и результат `heard.mid`, DPI/многоэкранное поведение на целевых Windows 10/11. Обычно закрытие асинхронно, но принудительный destroy дожидается собственного worker; поведение зависшего системного драйвера этим CI не доказано.

## Проверки текущего блока

Все Linux команды использовали Rust 1.88.0 и существующий target, без новых больших build directories:

```text
PATH=/home/agent/.rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu/bin:$PATH
CARGO_TARGET_DIR=/workspace/scratch/768dc7f4b159/cargo-target
CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0

cargo test --frozen -p pianino-output loopback -- --test-threads=1
cargo test --frozen -p pianino-neon --lib audio_diagnostics -- --test-threads=1
cargo test --frozen -p pianino-neon --lib acapella::input -- --test-threads=1
cargo test --frozen -p pianino-neon --bin pianino-profile audio_capture -- --test-threads=1
cargo build --frozen -p pianino-neon --bin pianino-profile
```

Результаты: **7 / 10 / 9 / 1 PASS**, build PASS. Логи: `/tmp/pianino-audio-loopback.log`, `/tmp/pianino-audio-domain.log`, `/tmp/pianino-audio-sender.log`, `/tmp/pianino-audio-cli-tests.log`, `/tmp/pianino-audio-cli-build.log`. Неизменённые vendor warnings существуют отдельно; это не новые предупреждения данного кода.

Синтетические fixtures будущего Windows producer дополнительно переданы настоящему собранному Linux companion: recorded, unpublished, stale MIDI, interrupted, corrupt refusal; stale fingerprint recovery отказан; exact fingerprint recovery успешен; явный Dettato analysis с отсутствующей моделью оставил настоящий failed Outcome и исходный WAV неизменным, без `heard.mid` и без inference. Лог `/tmp/pianino-audio-cli-smoke.log`. Позднее изменены только два русских пояснения absent/comparison; stage/protocol не менялись.

Python проверки: audio reader self-test — 4 UIA negative controls PASS; отдельные malformed receipt и некорректный RIFF format с заново вычисленными внешними hashes — оба отказаны; diagnostic export reader — 26 negative controls PASS; AST четырёх затронутых producers/readers и YAML отдельного workflow PASS; `git diff --check` PASS.

Заключительный **общий Windows GNU Clippy PASS**, exit 0, Cargo 40.47 s / wall 40.625 s, выполнен после всех caption/timer/lifecycle changes, включая bounded `recv_timeout(3 s)` в cfg(test) worker. Команда:

```text
PATH=/workspace/scratch/b91960ba6cb9/toolchain/rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu/bin:$PATH
RUSTUP_HOME=/workspace/scratch/b91960ba6cb9/toolchain/rustup
CARGO_TARGET_DIR=/workspace/scratch/768dc7f4b159/cargo-target
CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo clippy --frozen -p pianino-neon --bin pianino-neon --bin pianino-profile --tests --target x86_64-pc-windows-gnu -- -D warnings
```

Лог `/tmp/pianino-recognition-options-final/windows-clippy-coherent-c.log`, машинный результат `/tmp/pianino-recognition-options-final/coherent-c.json`; запуск скоординирован recognition agent. Ранее также прошёл общий проход за 37.84 s (`/tmp/pianino-help-20261220/windows-clippy-3.log`). Native execution новых Windows tests и окна остаётся отдельным gate, не следует заменять его Linux результатами. После заключительного общего PASS собственные Rust-файлы заморожены для C.

## Точный следующий native gate

Workflow `.github/workflows/pianino-audio-diagnostics-focused.yml` запускается push в `verification/audio-diagnostics-*` или workflow_dispatch после доступности workflow. Он собирает точный commit и сохраняет binaries/source closure, результаты owned domain/packet/sender/cancellation tests, JSONL реального UIA, native control inventory, снимки opened/recorded/recovered и complete source inventory.

Producer `audio_diagnostics_window.py` открывает обычный пользовательский маршрут и проходит девять состояний: opened, recorded, source_changed, unpublished, recovered, stale_midi, interrupted, corrupt_refused, analysis_failed. Последнее состояние использует настоящий missing-model failure и проверяет сохранённую failed attempt. В CI `capture::permitted()` и окно принудительно запрещают открытие реального аудиоустройства.

Независимый Linux reader `audio_diagnostics_receipt.py` без запуска PE проверяет hash bindings всех источников, binaries и JSONL, полное равенство readonly UIA report, реальную geometry/owner state, точную synthetic PCM/receipt/sender fixture, сохранность исходников и отсутствие ложного готового анализа. Поля `real_audio_capture`, `microphone`, `inference`, `physical_input`, `physical_game`, `physical_sound`, `production_acceptance`, `network`, `user_profile`, `automatic_analysis` жёстко **false**. Этот gate нельзя записывать в metadata основного пакета как physical capture acceptance.

## Файлы блока / интеграционный manifest

Новые собственные файлы:

```text
rust/crates/output/src/loopback/control.rs
rust/crates/output/src/loopback/qpc.rs
rust/crates/output/src/loopback/trace.rs
rust/crates/neon/src/audio_diagnostics.rs
rust/crates/neon/src/audio_diagnostics/compare.rs
rust/crates/neon/src/audio_diagnostics/storage.rs
rust/crates/neon/src/audio_diagnostics/storage_tests.rs
rust/crates/neon/src/bin/profile/audio_capture.rs
rust/crates/neon/src/bin/profile/recognition_audio_diagnostics.rs
rust/crates/neon/src/win/audio_diagnostics.rs
rust/crates/neon/src/win/audio_diagnostics/view.rs
rust/crates/neon/src/win/audio_diagnostics/work.rs
rust/crates/neon/src/win/audio_diagnostics/tests.rs
rust/baseline/tools/audio_diagnostics_window.py
rust/baseline/tools/audio_diagnostics_receipt.py
.github/workflows/pianino-audio-diagnostics-focused.yml
rust/progress/AUDIO-DIAGNOSTICS-20261220.md
```

Изменённые собственные существующие файлы:

```text
rust/crates/output/src/loopback.rs
rust/crates/output/src/wasapi/capture.rs
rust/crates/neon/src/acapella/input.rs
rust/crates/neon/src/acapella/input/windows.rs
rust/crates/neon/src/acapella/input/supervisor.rs
rust/crates/neon/src/acapella/input/supervisor/protocol.rs
rust/crates/neon/src/acapella/input/supervisor/worker.rs
rust/crates/neon/src/acapella/input/supervisor/worker_tests.rs
rust/crates/neon/src/bin/profile/plan.rs
rust/crates/neon/src/lib.rs
rust/crates/neon/src/win/document.rs
rust/baseline/tools/diagnostic_export_window.py
rust/baseline/tools/diagnostic_export_receipt.py
```

Последние два файла получили в C узкий запрос `диагностика отчёт`: общий запрос `диагностика` стал неоднозначным после появления звуковой команды. Опубликованный B gate читается своим frozen source, а не этим новым C reader.

Общие интеграционные файлы, которые редактировали согласованные владельцы, а не этот агент:

```text
rust/crates/neon/src/bin/profile/recognition_queue.rs
rust/crates/neon/src/bin/profile/recognition_result.rs
rust/crates/neon/src/shortcuts.rs
rust/crates/neon/src/canvas/shortcuts.rs
rust/crates/neon/src/win.rs
rust/crates/neon/src/win/shortcuts.rs
rust/crates/neon/src/win/accessibility/scene.rs
rust/crates/neon/src/win/recognition.rs
rust/baseline/tools/accessibility_client.cs
```

Recognition owner добавил JOB-4/options-aware bridge и проверяющий facade, ready audition/capture admission; Help owner подключил общий route, main lifecycle hooks и native UIA class allowlist. Эти файлы содержат также их самостоятельные блоки C; выделять только звуковой модуль с несогласованными common hooks нельзя. Главные ACCEPTANCE/progress документы не изменялись этим агентом.
