# Нативная проверка кандидата Piano Studio 3.17.3

Эта папка содержит подготовленный маршрут проверки. Само наличие файлов не означает, что приложение собрано или Windows-тесты прошли. Скрипты не публикуют обновление и не изменяют stable feed.

## Точные входные данные

Workflow получает тот же архив `Source/`, из которого Windows run `46319282936` собрал 3.17.2: Drive `1vMp7uVaqKUJSt8hihNz61qxLmcEpazhJ`, 25 588 055 байт, SHA-256 `44888d76fc2cf81e507b65fdbcbcf8c3ee5109d1fc92a7f64b722054c1643cc3`. Все 896 файлов восстановленного локального baseline совпали с полным source receipt старой Windows-сборки; все 635 compiled inputs также совпали. Это проверено по публичному build artifact `15332849317`; приватные updater artifacts не использовались.

Отдельно скачивается прежний 3.16.3 Full ZIP с неизменным SHA-256 `97111719f7c29e8f6d9d6c4f9dd4e34ca0979df6f800d22a09095d0f35694220`, только для 128 исходных композиций в core-тестах. Downloader принимает лишь два закреплённых входа; обычное подтверждение скачивания допускается один раз, смена файла, обход отказа или вход в аккаунт не выполняются.

Новые исходники доставляются маленьким overlay. Для каждого изменённого файла записаны старый и новый SHA-256; весь исходный и итоговый набор также связан хэшем. Windows checkout получает `core.autocrlf=false` и `core.eol=lf` через scoped Git environment, чтобы не преобразовывать проверенные bytes при доставке. Данные `SongRecognitionWorker/` должны оставаться неизменными. Изменение модели или worker требует отдельного пересмотра тестов.

## Подготовка после завершения правок

Из корня рабочей копии выполните:

```text
python Release3173/prepare_overlay3173.py --baseline "/workspace/scratch/f8ad6dc20045/piano-3172-baseline/Pianino_Studio_3.17.2_Source/Source" --source . --output Release3173/Overlay
```

Существующий `Overlay` не перезаписывается. При следующем кандидате сохраните предыдущую попытку отдельно и создайте новый снимок после завершения правок. Скрипт не принимает source, который изменился во время снимка.

В отдельную ветку `validation/pianino-3.17.3-audio` должны попасть:

- Все скрипты и JSON непосредственно в `Release3173/`, этот README и `Release3173/Overlay/**`.
- Содержимое `Release3173/pianino-windows3173.yml` под путём `.github/workflows/pianino-windows3173.yml`.

Исходное историческое `src/` в GitHub и `main` изменять не требуется. Главный commit повторно проверен при подготовке: `07b118361ad5ad20e103348a24e6b9233be5b060`. Удалённая ветка/commit этим подготовительным этапом не создавались. Для переноса достаточно GitHub App create-blob/create-tree/create-commit/update-ref; новый 26-МБ source archive не требуется.

## Что запускается на Windows

1. `windows-2022`, закреплённый SDK `11.0.100` и настоящий .NET Framework. Parent `global.json` фиксирует SDK, не меняя исходники кандидата.
2. Независимые деревья `CandidateA` и `CandidateB` собираются с `Deterministic=true`, `ContinuousIntegrationBuild=true`, единым `PathMap=/src` и отключённым shared compiler. Сверяются все EXE/DLL/PDB/config/native outputs и SHA-512 восстановленных NuGet-пакетов.
3. Прежняя проверка desktop подготавливает экран 1920×1080 и сохраняет native OS/CLR/Framework identities и PNG. Mono или отсутствие реального desktop не принимаются за Windows-проверку.
4. Запускаются весь default core с исходными 128 композициями, новые `--audio-core3173`, focused `--core3161`/`--core3162`, recognition queue без модели и затронутые GUI: новый audio flow, YouTube lifecycle, подготовка игры/темпа, запуск интерфейса и старые audio diagnostics.
5. Новый GUI тест должен создать четыре PNG: `game-audio-options3173-100.png`, `game-audio-options3173-150.png`, `game-audio-report3173-100.png`, `game-audio-report3173-150.png`. Папка передаётся через `PIANINO_AUDIO3173_SCREENSHOTS`. Для старого YouTube GUI используется `PIANINO_SONG_UI_EVIDENCE`.

Новые CLI flags должны быть зарегистрированы в `Tests/Program.cs`; `--audio-ui3173` также должен получать штатный message loop через `NativeGuiTestHost3170.ShouldHost`. Версия собранного приложения проверяется как `3.17.3.0`. Пропущенный обязательный тест, отсутствующий итоговый `RESULT`, failure, timeout или отсутствующий PNG не считается PASS.

## Артефакты и границы подтверждения

Экспортируются только явные `Evidence` файлы и ZIP 26 проверенных runtime-файлов. Папка `PrivateProfiles`, пользовательские recordings, cache и подписывающие ключи не экспортируются. В каждом gate проверяются неизменность source/runtime и окружения. Процесс получает отдельные disposable profiles; updater в них выключен.

Итог `PASS_AUTOMATED_CANDIDATE` подтверждает только перечисленные синтетические нативные проверки. `accepted_release`, `publication_ready`, `real_majestic_rp_audio_verified` и `visual_review_complete` остаются `false`. PNG нужно просмотреть; реальный приём и звучание Majestic RP требуют отдельного измерения. Длительность MIDI-ноты не превращается автоматически в длительность удержания клавиши: профиль инструмента не использует sustain от key-up, темп не должен замедляться без явного согласия.

Отдельный `--audio-capture-native3173 <output>` выполняет native process-loopback smoke: целевой собственный test process, синтетический звук, реальная activation/COM/capture lifecycle. JSON `audio-capture-native3173.json` различает `pass`, `unavailable` и `fail`, отдельно указывает `ActivationPassed`. Если runner не имеет output endpoint, итог называется `PASS_TESTS_WITH_AUDIO_ENDPOINT_UNAVAILABLE`; `native_capture_verified` остаётся `false`. Ошибка COM activation на поддерживаемой системе не должна маскироваться как отсутствие endpoint. Это не проверка реальной игры.

## Маршрут короткого audio→MIDI integration

В старом публичном runtime artifact нет установленного Python/ONNX cache. Production `SongRecognitionRuntime3170.EnsureAsync(false, progress, token)` может установить существующий BasicPitch CPU из закреплённого manifest: 13 packages, 77 074 828 байт загрузки; модель ONNX — 230 444 байт, SHA-256 `2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec`.

Workflow вызывает новый `--audio-model3173 <new-output-directory>`: 11 различных нот с нерегулярными началами в 10-секундном WAV, созданном production piano renderer, проходят настоящий installer/BasicPitch/worker и новый raw-pitch matcher. Минимум — четыре независимых совпадения и три высоты; совершенство нейросетевого распознавания не требуется. Дополнительный reference с неверной октавой и отсутствующей нотой проверяет сохранение консервативной классификации и `GameConfirmed=false`. Синтетические WAV/MIDI и JSON экспортируются; вложенный `private-runtime` с установленными компонентами не экспортируется. C# probe ограничен восемью минутами, обёртка — десятью.

Прежний `--recognition-windows3170` дополнительно выполняет queue/cancel/61-секундные clips и 40 worker-тестов; его полный запуск и Dettato/YouTube не включены в этот scoped workflow. Модель и inference этим подготовительным этапом локально не запускались; фактический Windows-результат появится только после запуска CI. Model/capture integrations выполняются и после неуспеха отдельного regression gate, чтобы сохранить независимые доказательства; общий workflow при неуспехе обязательного этапа остаётся неуспешным.
