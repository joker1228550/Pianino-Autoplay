# T18: локализация изменения событий по этапам

Изолированный диагностический observer для кандидата `tracklet-head-split` на базе `59fbba6308a895598b737bc86c3dff68f0d37be0`. Он не меняет веса, математику модели, пороги, группировку, названия инструментов или штатный writer. Это подготовка различающего измерения; успешные локальные контроли не подтверждают музыкальное качество или закрытие T18.

## Контракт

Identity повторяет `dettato_tracklet_head_split.compare`: мультимножество `(on, off, pitch, drum, velocity)`, включая кратность одинаковых событий. Program участвует только в отдельном routing digest. Snapshot сравнивает baseline и candidate **на одном этапе**:

1. `before_render`: реальные нормализованные события после применения ratio/минимальной длины/velocity proxy, непосредственно перед существующим dedup.
2. `after_render`: фактические дорожки после dedup.
3. `after_stitch`: фактические `Stitched` результаты штатной сшивки для обеих политик, включая ударные.
4. `after_independent_smf_fifo`: фактические MIDI прочитаны неизменённым `dettato_eval.inspect_native_smf` с прежними строгими требованиями к SMF и FIFO-парам.

Дополнительные `scope=smf` receipts закрепляют размер и SHA-256 фактических baseline/candidate байтов сразу после штатного writer. Reader отказывает при подмене входного SMF: чужой файл не считается наблюдением изменения FIFO.

Отдельные projection hashes для NoteOn `(on,pitch,drum,velocity)` и NoteOff `(off,pitch,drum)` различают перестановку пар при неизменном мультимножестве wire events (`pairing_only`) и изменение самих событий (`event_stream_changed`). Обозначение этапа `smf_fifo` охватывает writer и независимое чтение; более точный вид изменения указан в `writer_change_kind`.

Raw-состав разных этапов не обязан совпадать: dedup, сшивка и квантизация закономерно меняют представление. `first_divergent_stage` означает первый **наблюдаемый** этап, на котором расходятся baseline/candidate, в каноническом MIDI clock 9600 ticks/sec. Это локализация, не автоматическое доказательство дефекта. Отдельный `first_ieee_divergent_stage` сохраняет различия меньше одного тика. `-0.0` и `+0.0` равны, как в прежнем Python identity.

Canonical hash кодирует домен `pianino-stage-identity-v1\0`, ASCII clock, нулевой байт, маску полей, количество строк `u64le`, затем отсортированные записи полей `u64le`. Маски identity/routing/NoteOn/NoteOff — 31/63/29/14. В IEEE clock времена представлены битами положительного `f64`; в tick clock применяется round-to-even. Поля располагаются в порядке onset, offset, pitch, drum, velocity, program.

Счётчики `shared`, `removed`, `added` сохраняют кратность. `additional_matches_ignoring_field` считает дополнительные совпадения мультимножеств при проекции без одного поля; это не восстановленные пары нот, и счётчики разных полей могут пересекаться. `program_only_changes` использует разницу между identity и routing intersection.

Новые stage receipts и итог readback содержат только хеши, счётчики и дельты полей. **Существующий replay stderr по-прежнему может содержать `midi_hex` и другие прежние диагностические данные.** Его хранение требует тех же ограничений, что и исходные пользовательские материалы. Observer не очищает и не переопределяет старый stderr.

## Явное включение

Observer выключен по умолчанию. Для отдельного native instrument-study вызова нужны одновременно:

```text
PIANINO_DETTATO_PARTITION_REPLAY=1
PIANINO_DETTATO_TRACKLET_HEAD_REPLAY=1
PIANINO_DETTATO_STAGE_IDENTITY=1
```

Обычный `render_tracks` не собирает snapshot даже при установленном environment. Capture доступен только из study/replay decode пути; main публикует song pair только в instrument-study ветви. Повторного model inference observer не делает.

Подготовка/скачивание MusicNet, моделей или иных источников не включены в новый инструмент. Старый `dettato_tracklet_head_split.py` и его workflow сохранены без изменения. Для последующего разрешённого измерения используются уже предоставленные локальные материалы и существующий native CLI:

```text
pianino-recognize --dettato-native-instrument-study EXISTING_MODELS EXISTING_INPUT.wav NEW_BASELINE.mid
```

Этот вызов не является частью локальных контрольных команд ниже и в данной доработке не запускался. Привязка к source commit, binary SHA, модели и исходнику остаётся обязанностью существующего producer receipt.

## Offline readback

После получения opt-in stderr и baseline SMF:

```sh
python -B rust/baseline/tools/dettato_stage_identity.py \
  --stderr EXISTING_STDERR.txt --baseline EXISTING_BASELINE.mid \
  --seconds ACTUAL_FRAGMENT_SECONDS --output NEW_STAGE_IDENTITY.json
```

Candidate читается из единственного существующего `tracklet-head-split-v1` MIDI receipt. Можно передать отдельный сохранённый SMF через `--candidate`. Инструмент не запускает распознавание, проигрывание, сетевые загрузки или старый corpus staging. Он отказывает при отсутствии local/song этапов, повторных receipts, неизвестных полях, несовпадении числа строк или противоречивых счётчиках; имеющиеся старые артефакты без stage snapshots не получают выдуманную причинную атрибуцию.

## Локальные контроли

В `rust` выполняются:

```sh
cargo test --frozen -p pianino-recognition
cargo clippy --frozen -p pianino-recognition --all-targets -- -D warnings
cargo fmt --all --check
```

Для межъязыковой проверки задайте новый абсолютный путь `PIANINO_STAGE_IDENTITY_CONTROL_FILE` и выполните тест `stage_identity_exports_actual_rust_cross_language_controls`. Он создаёт только маленькие самостоятельно заданные синтетические ноты, реальные Rust receipts и фактические SMF штатного writer. Повторный запуск не перезаписывает файл.

С тем же `PIANINO_STAGE_IDENTITY_CONTROL_FILE` запустите из корня checkout:

```sh
python -B -m unittest discover -s rust/baseline/tools -p test_dettato_stage_identity.py -v
```

Необязательный `PIANINO_STAGE_IDENTITY_READBACK_FILE` указывает новый файл для aggregate без MIDI/note payload. Проверяются actual Rust → Python hashes, half-tick rounding, subtick различия, negative zero, program-only, pitch, offset, потеря события, реальный dedup, реальная сшивка и реальный SMF/FIFO. Python также отказывает при недостающем этапе. Без Rust control bundle межъязыковой тест явно skipped; остальные Python контроли выполняются.
