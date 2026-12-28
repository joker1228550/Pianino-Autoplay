# Проверка компиляции исходного Updates adapter

На exact baseline `fe7b0b744180a971f2faf53d315f03aec8a47d56` создан отдельный detached worktree. Production-код сохранён побайтно: в `win/updates.rs` добавлена только декларация `#[cfg(test)] mod lifetime_tests;`, а новый `win/updates/lifetime_tests.rs` скопирован из проверяемого candidate без изменений. SHA256 модуля: `d7229339d7a2878175250dfbefaeaa374eae04503a315fb49e9f9b6512f33a86`.

MSVC cross-check через `cargo clippy --offline --locked -p pianino-neon --bin pianino-neon --tests --target x86_64-pc-windows-msvc -- -D warnings` завершился с кодом **0**. Использован Rust **1.88.0**, отдельный target-каталог; Cargo сообщил **1m 07s**. Проверка включала четыре добавленных ignored native cases. До и после сборки проверены точный adapter diff, идентичность тестового модуля и отсутствие неожиданных исходников. Основной checkout этой проверкой не изменялся.

Это подтверждает совместимость тестового adapter с исходным составом на уровне проверки типов и Clippy для MSVC. Windows linking и исполнение native callbacks не выполнялись. Воспроизведение исходных падений, фактическое устранение их в candidate, строгий T34, физические устройства и приёмка полного ТЗ этим результатом не подтверждаются.

Полный raw Clippy log на диске не сохранялся. Результат наблюдался в выводе command-session tools; текстовый пересказ не выдаётся за исходный журнал. Машиночитаемая запись: `baseline-adapter-result.json`.
