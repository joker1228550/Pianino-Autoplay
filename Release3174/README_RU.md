# Проверка кандидата Piano Studio 3.17.4

## Источник сборки

Используется тот же закреплённый публичный исходный архив 3.17.2, что и для
Windows-проверки 3.17.3. Его SHA256, размер, GitHub provenance и hash дерева
зафиксированы в `inputs3174.json`. Применяется **единый overlay относительно
3.17.2**, включающий сохранённые изменения 3.17.3 и новые изменения 3.17.4.

Точное дерево baseline: 896 файлов,
`497dc7ba7fe45e95c2653c8f06358f8f668cc19654d10bae5e1ada26a0964a99`.
Архив, получаемый CI: SHA256
`44888d76fc2cf81e507b65fdbcbcf8c3ee5109d1fc92a7f64b722054c1643cc3`.
Локальный внешний архив с лицензиями и материалами выпуска может иметь другую
упаковку; он не подменяет закреплённый CI-архив.

После завершения всех изменений владелец выпуска создаёт новый overlay:

```sh
python Release3174/prepare_overlay3174.py --baseline /path/to/exact-3172/Source --source /path/to/piano-3174-work --output Release3174/Overlay
```

Выходной каталог должен отсутствовать. Скрипт сверяет исходное дерево,
отсутствие удалений, отсутствие runtime-профилей и пользовательских аудиовложений,
а также неизменность всех файлов `SongRecognitionWorker`. Он копирует только
изменённые исходники и проверяет, что дерево не менялось во время фиксации.
Каталоги `Release3173` и `Release3174` исключены из продуктового overlay.

## Windows CI

Workflow: `pianino-windows3174.yml`; ветка
`validation/pianino-3.17.4-storage`. В репозитории workflow должен быть размещён
также в `.github/workflows/` владельцем выпуска. Скрипты локально не выполняют
сетевых записей или публикации.

Pipeline выполняет четыре последовательных этапа:

1. `prepare`: анонимное получение точных публичных source/corpus, проверка
   архивов и combined overlay, создание независимых CandidateA/CandidateB.
2. `build`: две native Release-сборки всего solution с SDK 11.0.100,
   `Deterministic=true` и одинаковым PathMap; сравнение всех выходных файлов и
   NuGet package hashes. Solution включает связанный updater.
3. `test`: существующие core, recognition, tempo/game/startup/diagnostics и
   acoustic gates плюс новые `--storage-core3174` и `--diagnostics-ui3174`.
4. `integrations`: короткая синтетическая пианинная запись через настоящий
   Basic Pitch CPU runtime и отдельная native проверка process-loopback.

Модель повторяется, потому что 3.17.4 меняет рабочие каталоги и environment
дочернего процесса. Проверяется сам запуск в новой схеме хранения. Dettato,
YouTube и пользовательское аудио в этом pipeline не используются.

Новый core gate включает `LocalStorage3174RegressionTests`,
`UpdateStorage3174RegressionTests`, `DiagnosticFullReport3174RegressionTests`
и `GameAudioStore3174RegressionTests`. Старые проверки FatalErrorLog,
ExecutionDiagnostics, ErrorJournal и SupportBundle остаются в общем core gate.

Новый GUI gate сохраняет 10 PNG через `PIANINO_DIAGNOSTICS3174_SCREENSHOTS`:
для 100% и 125% — узкий и раскрытый diagnostic hub, узкие окна cache,
audio-options и audio-result. Старый `--audio-ui3173` по-прежнему сохраняет
свои 4 PNG; его имитация 150% не считается реальным системным DPI 150%.

## Границы доказательств и экспорт

Каждый gate связан с точным source/runtime/Windows host и завершением процесса.
Полный private профиль каждого теста остаётся на runner. Workflow экспортирует
только перечисленные receipts, логи тестов, PNG и разрешённый runtime ZIP.
Два явно именованных WAV/MIDI model fixture являются синтетическими.
Файлы пользователя из `upload` и приватный разбор записи в CI не входят.

Candidate evidence не является проверкой приёма клавиш реальной игрой.
`real_majestic_rp_audio_verified` остаётся false. Сборка, ручной просмотр PNG,
проверка настоящего обновления/rollback и публикация постоянного feed —
отдельные этапы принятия выпуска.
