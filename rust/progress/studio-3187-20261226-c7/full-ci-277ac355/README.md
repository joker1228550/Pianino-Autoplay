# C7 · завершённая Windows/Linux матрица

Публичный исходник: `277ac355ce84a5cb47f67508db4eb560b25af2fa`, дерево `28dfdf3fba4d6f300b2fa8ef2c18515ea6190f0d`.
[GitHub Actions 51957143574](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51957143574) завершён: пять jobs SUCCESS, native UI FAILURE. Старый отказ сохранён; исправленные readers не переименовывают его в PASS.

| Исполнение | Debug | Release |
|---|---|---|
| Windows 2022 | 3185 passed / 0 failed / 114 ignored | 3185 passed / 0 failed / 114 ignored |
| Ubuntu 24.04 | 2850 passed / 0 failed / 83 ignored | 2850 passed / 0 failed / 83 ignored |

Это отдельные исполнения каждого профиля и ОС, а не сумма уникальных сценариев. Четыре независимых reader suites на каждой ОС: 21 Assist + 3 lifetime + 8 Settings + 14 Import = 46 PASS. Format и strict Clippy завершены на обеих ОС.

`recount.py` заново читает все четыре gzip-журнала, сверяет точный checkout SHA, набор/статусы шести jobs, команды workflow, соответствие каждой Rust-сводки harness и отдельным строкам результатов тестов. Он не полагается только на зелёный статус GitHub. `readback.json` сохраняет исходные и сжатые SHA-256/размеры, численные результаты и команды. `github-snapshot.json` — возвращённые API-метаданные.

Настоящие десять isolated Windows lifecycle cases и их двоичные исходные журналы сохранены отдельно в `../native-lifetimes/`. Actual UI FAIL, 15 кадров и самостоятельная исправленная проверка неизменённых Settings/Import находятся в `../native-ui-before/`. Полный personal Assist C5 ещё требует нового Windows исполнения.

Эти результаты относятся только к публичному C7. Новые ProjectSnapshot, GameAssistPlan, game-setup adapter и позднейшие изменения не покрываются этой матрицей. Полная/физическая приёмка, T18/T34, непрерывные 21000 секунд и подписанная stable-поставка не заявлены.
