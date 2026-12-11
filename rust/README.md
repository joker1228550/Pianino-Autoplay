# Pianino Studio 3.18.7 · Rust

[Продолжить работу](../RUST_PROGRESS_RU.md) · [Требования](../RUST_MIGRATION_3.18.7_RU.md) · [M0](progress/M0.md) · [M1](progress/M1.md) · [Приёмка](progress/ACCEPTANCE_RU.md)

Внутренняя рабочая область Cargo для переноса приложения. Собственного графического интерфейса и установщика у неё пока нет. В исходную программу изменения не вносятся.

| Пакет | Назначение |
|---|---|
| [pianino-midi](crates/midi/src/lib.rs) | Чтение SMF 0 и 1, события нот, точное преобразование PPQ в микросекунды и отсчёты |
| [pianino-assist](crates/assist/src/lib.rs) | Оценка попаданий, предел сложности, помощь, рекомендации после исполнения и небольшие достижения |
| [pianino-preview](crates/preview/src/lib.rs) | Фортепиано PNPIANO1, предпросмотр в памяти и инструмент pianino-probe для автономной записи WAV |

## Проверка компонентов

Из каталога `rust/` на установленном Rust 1.88.0 с rustfmt и Clippy. У приложений нет зависимостей из внешних реестров. Для первоначальной установки компилятора через rustup нужен доступ к дистрибутиву.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --frozen -- -D warnings
cargo test --workspace --frozen
cargo test --workspace --release --frozen
cargo build --workspace --release --frozen
```

[Обычный CI](../.github/workflows/pianino-rust3187.yml) проверяет две платформы. [Отдельная проверка Windows](../.github/workflows/pianino-rust3187-reference.yml) восстанавливает эталон и сравнивает вывод. В [журнале M1](progress/M1.md) указаны источники банка и команды для офлайн-рендера.

Файлы в `baseline/tools` — служебные проверки, они не устанавливаются вместе с приложением. [MIDI «Фонари после дождя»](fixtures/neon-etude.mid) написан для проверки смены темпа и двух партий. `basic-pitch.mid` и `dettato.mid` — результаты распознавания синтетических сигналов из эталонного запуска [48888743154](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/48888743154). Внешние пользовательские записи не нужны.

Физическое звучание, задержка, системный ввод, визуальное совпадение Neon и перенос пользовательских данных требуют самостоятельной проверки. Использовать прежний EXE для работы пользователя до принятия финального кандидата.
