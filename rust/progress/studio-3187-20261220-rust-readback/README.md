# Rust CI 8e0a05c: независимый подсчёт workspace

Подтверждён успешный запуск [50612689116, attempt 1](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50612689116) для точного коммита `8e0a05c98b56e9a619f29ed9d7d14486ffe1bd33`, workflow `.github/workflows/pianino-rust3187.yml`.

| ОС | Профиль | Passed | Failed | Ignored | Measured | Filtered |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Ubuntu 24.04 | Debug | 2024 | 0 | 30 | 0 | 0 |
| Ubuntu 24.04 | Release | 2024 | 0 | 30 | 0 | 0 |
| Windows 2022 | Debug | 2280 | 0 | 34 | 0 | 0 |
| Windows 2022 | Release | 2280 | 0 | 34 | 0 | 0 |

Каждая строка охватывает ровно 50 завершившихся harness: 10 unit, 34 integration и 6 doc-test. Шесть doc-test harness не содержат тестов. В Linux unit дают 1817 passed / 25 ignored, integration — 207 / 5. В Windows unit дают 2068 / 29, integration — 212 / 5. Разбивка одинакова для Debug и Release своей ОС.

## Метод и границы

Подсчитаны только результаты внутри двух штатных команд: `cargo test --workspace --frozen` и `cargo test --workspace --release --frozen`. Границы взяты из фактических GitHub step groups и сверены с workflow из точного коммита. Для каждого harness сумма проверена тремя способами: итоговая строка `test result`, объявленное число `running N tests`, отдельные строки `test … ok/ignored`.

Точечные повторы не прибавлены. Отдельно зафиксированы шесть выполнений численных измерительных тестов на каждой ОС, а в Windows дополнительно один endpoint probe и шесть MP3/P09 проверок. Последующие Python-проверки и Clippy также не входят в workspace totals. Это количество выполнений Cargo по четырём отдельным конфигурациям; число уникальных логических тестов и объединённый итог не заявляются.

Исходные логи сохраняют переводы строк и декодированный UTF-8 текст, полученный через GitHub connector. Их SHA256 относятся к этому тексту, а не к ZIP артефакта. В `workspace-totals.json` есть полный список harness, номера строк и исключённые шаги. `read_workspace_logs.py` повторяет только чтение и подсчёт сохранённых логов.

## API и численный анализ

- [Linux job 156172382760](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50612689116/job/156172382760): completed / success.
- [Windows job 156172382999](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50612689116/job/156172382999): completed / success.
- [numeric-review job 156175836641](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50612689116/job/156175836641): completed / success; в логе прочитаны все четыре результирующих JSON.
- Format job 156172383040: success по API; его лог здесь не скачивался.

Численный анализ подтвердил точные входы и неизменность предыдущих нативных контролей. При этом он сохраняет зафиксированные различия между ОС; во всех четырёх отчётах `release_accepted=false`. Соответствующие проверки не заявляют нейросетевой вывод, доказанную первопричину всех численных различий или приёмку релиза. Полные значения находятся в `numeric-results.json`.

Сохранены `api-provenance.json`, три исходных job log, `log-hashes.json`, точный workflow и воспроизводимый локальный подсчёт. Новые тесты и приложение не запускались; артефакты CI не скачивались. Исходники проекта не изменены.
