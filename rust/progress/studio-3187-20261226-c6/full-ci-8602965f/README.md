# C6: завершённая CI-матрица для 8602965f

Источник: [run 51953762126](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51953762126),
точный commit **8602965f45cd23f31a875b834364da2b1e20de17**.
Заключительная read-only сверка GitHub API: **2026-12-26 13:38 UTC**.

Итог run: **completed / failure**. Все шесть jobs завершены:

| Job | ID | Итог |
| --- | --- | --- |
| lint (windows-2022) | 160631265632 | success |
| lint (ubuntu-24.04) | 160631265972 | success |
| workspace-tests (windows-2022) | 160631265926 | success |
| workspace-tests (ubuntu-24.04) | 160631266043 | success |
| native-lifetimes | 160631266073 | success |
| native | 160631265890 | failure |

## Rust: каждый профиль посчитан отдельно

| Среда | Профиль | Passed | Failed | Ignored | Итоговых строк harness |
| --- | --- | ---: | ---: | ---: | ---: |
| ubuntu-24.04 | debug | 2842 | 0 | 83 | 51 |
| ubuntu-24.04 | release | 2842 | 0 | 83 | 51 |
| windows-2022 | debug | 3177 | 0 | 114 | 51 |
| windows-2022 | release | 3177 | 0 | 114 | 51 |

Во всех четырёх профилях `measured = 0`, `filtered out = 0`.
Суммы строк `test result` независимо сверены с именованными строками
`test … ok`, `test … FAILED` и `test … ignored`: все значения совпадают.
В подсчёт входят unit/integration harness и doc-tests соответствующего шага.
Нулевые harness сохранены в подробном отчёте; их наличие не подменяет
фактически выполненные тесты.

Debug и release — повторные исполнения набора в разных профилях.
Числа не суммируются как количество уникальных тестов. Windows также не
прибавляется к Linux для объявления единого уникального набора.

## Проверки readers: отдельные шаги Python

| Скрипт | ubuntu-24.04 | windows-2022 |
| --- | ---: | ---: |
| test_r2_personal_assist_receipt.py | 16 / OK | 16 / OK |
| test_c6_native_lifetimes.py | 3 / OK | 3 / OK |
| test_r2_settings_receipt.py | 8 / OK | 8 / OK |

Это тесты проверяющих программ. Они не добавлены к Rust-счётчикам и не
являются свидетельством успешного нативного UI-сценария.

В обеих средах завершились успешно `cargo fmt --all -- --check` и
`cargo clippy --frozen --offline --workspace --all-targets -- -D warnings`.

## Сохранённые материалы и воспроизведение

- `github-snapshot.json` — заключительные ответы connector API по run и всем шести jobs.
- `workspace-tests-*.log.gz`, `lint-*.log.gz` — полные декодированные job logs,
  сохранённые как UTF-8 и сжатые gzip с фиксированным mtime; GitHub timestamps сохранены.
- `workflow.yml` — точный workflow из commit 8602965f.
- `readback.json` — счётчики по каждому шагу и harness, номера исходных строк,
  SHA-256 сжатых файлов и исходных декодированных журналов.
- `recount.py` — повторный независимый пересчёт сохранённых журналов.

Повторить: `python -B recount.py` из этого каталога. Скрипт проверяет commit
в checkout-выводе каждого сохранённого job, завершённость шести jobs,
команды профилей, Rust-итоги против строк отдельных тестов и успешный
запуск каждого reader suite.

Журналы `native` и `native-lifetimes` повторно не загружались: их отдельные
свидетельства уже сохранены в соседних каталогах `native-ui-before` и
`native-lifetimes`. Заключительная API-сверка подтверждает их итоги.

Эти результаты относятся только к **8602965f**. Более поздние изменения
I01, P01 и экрана оценки не покрываются данным run. Общий нативный UI остаётся
**failure** для этой версии; полного принятия ТЗ здесь нет.
