# Pianino Studio 3.18.7 · повтор общего Rust CI после исправлений

Дата: 20 декабря 2026. Точный исходник:
`8e0a05c98b56e9a619f29ed9d7d14486ffe1bd33`.
[Run 50612689116, attempt 1](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50612689116)
завершился SUCCESS. Linux, Windows, format и numeric-review подтверждены API.

| Стенд | Профиль | Passed | Failed | Ignored | Harness |
| --- | --- | ---: | ---: | ---: | ---: |
| Ubuntu 24.04 | Debug | 2024 | 0 | 30 | 50 |
| Ubuntu 24.04 | Release | 2024 | 0 | 30 | 50 |
| Windows Server 2022 | Debug | 2280 | 0 | 34 | 50 |
| Windows Server 2022 | Release | 2280 | 0 | 34 | 50 |

Это суммы только двух полных workspace-команд каждого job. В каждой секции
10 unit harness, 34 integration harness и шесть пустых doc-test. Числа отдельно
сверены по итоговым строкам, объявлениям количества тестов и строкам ok/ignored.
Measured и filtered во всех четырёх секциях равны нулю. Повторные focused
endpoint/MP3/P09 и численные проверки не прибавлены к workspace totals.
Сумма конфигураций не объявляется числом уникальных логических тестов.

Полная сверка: [workspace-totals.json](studio-3187-20261220-rust-readback/workspace-totals.json).
Источник API и точные job: [api-provenance.json](studio-3187-20261220-rust-readback/api-provenance.json).
Исходные декодированные GitHub job logs, их SHA-256, точный workflow и
воспроизводимый скрипт удержаны в том же каталоге. Это API-логи с временными
метками, а не заявление о байтовом тождестве исходным stdout-файлам runner.

Повтор подтверждает исправления Windows parent-path и Linux re-export lint.
Новые owner-протокол и геометрия Return/HUD ещё не входят в `8e0a05c`:
их результаты компиляции и будущие native проверки учитываются отдельно.

Numeric-review прочитан в четырёх фактических JSON. Точные входы и прежние
контроли сохранены; межплатформенные численные различия присутствуют.
Во всех этих отчётах `release_accepted=false`:
[numeric-results.json](studio-3187-20261220-rust-readback/numeric-results.json).
T18 по качеству Dettato 2382/2628 этим повтором не закрывается.
