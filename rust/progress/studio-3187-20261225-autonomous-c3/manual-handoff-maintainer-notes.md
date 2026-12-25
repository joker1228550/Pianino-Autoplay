# Служебные заметки из черновика передачи C3

Этот текст перенесён из пользовательской инструкции при подготовке внешнего комплекта. Он сохраняет состояние черновика; окончательные metadata и ограничения определяются checkpoint-status.json.

## Примечания сопровождающему перед финальной привязкой

- Повторно сверить названия и маршруты с финальным продуктом. Отдельный маршрут **«Вручную без MP3»** реализован через `acapella/manual_only.rs`, `manual_only_live.rs` и существующую игровую панель. До финальной привязки приложить результаты точного Windows CI, проверки видимой панели и контролируемого целевого окна. Portable core и успешная компиляция не заменяют native-проверку и тем более наблюдение на компьютере пользователя. «Только MIDI» по-прежнему запускает автоматическую партию; «По шагам» и «Assist (ПК)» остаются отдельными локальными маршрутами.
- Источники: `RUST_MIGRATION_3.18.7_RU.md` (§11, §12.1, P09.2–P09.9, P09.15–P09.17); `rust/crates/neon/src/appearance/reflow.rs`; `canvas/music.rs`, `canvas/playlist.rs`, `canvas/game.rs`, `canvas/game/acapella.rs`; `win/import/music.rs`, `win/import/music_launch.rs`; `shortcuts.rs`, `win.rs`; `win/recognition.rs`, `win/recognition/options.rs`, `win/model_manager.rs`, `win/audio_diagnostics/view.rs`, `win/diagnostic_export.rs`; `win/game/acapella.rs`, `acapella/receipt.rs` относительно `rust/crates/neon/src` там, где префикс опущен.
- Этот файл — рабочий черновик вне product branch. Финальная передача пользователю требует заполненного блока сборки, конкретных ограничений кандидата и сохранения согласованной версии в Library.
