# Rust69: точное чтение Debug, Release и численных результатов

Дата: 20 декабря 2026 года. Проверяемый commit: `69d6383245a256201604f4cf366a566170e8d400`.

**Результат: все четыре jobs Rust run `50615684450`, attempt 1, завершились успешно.** Независимый разбор сохранённых логов подтверждает приведённые ниже суммы workspace. Это проверка фактического CI первого commit с owner bridge; она не заменяет исполнение маршрута owner handoff в Windows и не закрывает T18.

## Источник и происхождение

[Исходный run](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684450) относится к `.github/workflows/pianino-rust3187.yml`, ветке `implementation/neon-studio-20261207` и точному SHA выше. API сообщает `completed/success`. Run создан 20 декабря в 13:51:54 МСК; последнее обновление — 14:05:21 МСК.

| Job | ID и фактический результат | Сохранённое подтверждение |
|---|---|---|
| Linux, Ubuntu 24.04 | [156181826018](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684450/job/156181826018), SUCCESS | API и полный лог |
| Windows Server 2022 | [156181826244](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684450/job/156181826244), SUCCESS | API и полный лог |
| Format | [156181826306](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684450/job/156181826306), SUCCESS | Только API; лог отдельно не скачивался |
| Numeric review | [156185746708](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684450/job/156185746708), SUCCESS | API, полный лог и четыре исходных JSON |

Компактный каталог: [studio-3187-20261220-rust-owner-readback](studio-3187-20261220-rust-owner-readback/manifest.json). Он содержит API provenance, точный workflow из git-объекта этого commit, три лога в детерминированном gzip, их размеры и SHA-256, воспроизводимый reader, полные результаты по каждому harness и численные JSON. Код приложения, EXE и ZIP артефактов сюда не копировались.

Логи получены через GitHub connector один раз. Сохранён UTF-8 текст, возвращённый connector, с исходными окончаниями строк; gzip ничего не исключает из этого текста. Хеши относятся именно к этим сохранённым байтам, а не к неизвестным внутренним ZIP GitHub. Новых тестов, сборок и native запусков при readback не выполнялось.

## Workspace: Debug и Release отдельно

| Платформа | Профиль | Passed | Failed | Ignored | Measured / filtered | Harnesses |
|---|---|---:|---:|---:|---:|---:|
| Linux | Debug | **2043** | 0 | 30 | 0 / 0 | 50 |
| Linux | Release | **2043** | 0 | 30 | 0 / 0 | 50 |
| Windows | Debug | **2305** | 0 | 34 | 0 / 0 | 50 |
| Windows | Release | **2305** | 0 | 34 | 0 / 0 | 50 |

Учитываются только полные команды `cargo test --workspace --frozen` и `cargo test --workspace --release --frozen` в их собственных шагах. Суммы не объединяются в число уникальных логических тестов: часть исходников исполняется в нескольких harness, профилях и ОС.

В каждом профиле Linux: 10 unit harness дают 1836 passed / 25 ignored; 34 integration harness — 207 / 5; шесть doc-test harness пусты. В каждом профиле Windows: 10 unit harness — 2093 / 29; 34 integration harness — 212 / 5; шесть doc-test harness также пусты.

Reader сопоставляет каждое `running N tests` с итоговой строкой и отдельно считает индивидуальные `ok`, `FAILED`, `ignored`. Все 200 harness в четырёх полных прогонах совпали по этим независимым счётчикам. В Linux Release заголовок `Doc-tests pianino_assist` пришёл через stderr раньше последних stdout-строк `writer_ulp`. Reader сохраняет FIFO заголовков и связывает их при следующем `running N tests`; этот единственный случай записан в `merged_stream_early_headers`. Требования к числу объявленных и завершённых тестов не ослаблены.

Границы полных групп в сохранённых логах: Linux Debug 527–3333, Release 3334–6557; Windows Debug 517–3591, Release 4078–7569. Подробные привязки каждого результата находятся в [workspace-totals.json](studio-3187-20261220-rust-owner-readback/workspace-totals.json).

**Focused исполнения не прибавлены:** шесть дополнительных численных/измерительных тестовых исполнений на каждой ОС; ещё семь Windows-исполнений endpoint, MP3 и P09. Их фактические шаги и строки результата сохранены отдельно в `excluded_focused_steps`. Наличие этих запусков не уменьшает число ignored в полном workspace.

## Численные результаты

В numeric-review найдены ровно четыре ожидаемых JSON в штатном порядке. Все привязаны к `69d6383…`, и во всех `release_accepted=false`. Полный исходный payload сохранён в [numeric-results.json](studio-3187-20261220-rust-owner-readback/numeric-results.json).

| Отчёт | Что фактически подтверждено | Сохраняющееся ограничение |
|---|---|---|
| `M1_NUMERIC_REVIEW` | `inputs_exact=true`; зафиксированы совпадающие и различающиеся компоненты и этапы frontend | Штатный frontend остаётся различным между ОС; `root_cause_proven=false`, production dispatch не менялся |
| `M1_FRONTEND_MATH_REVIEW` | Кандидат `all_portable` даёт одинаковые `log` и `group` в двух предусмотренных случаях | Кандидат отличается от штатных значений, требует музыкального A/B; inference и promotion не выполнялись |
| `M1_TUNING_REVIEW` | `portable_all_exact=true` во всех пяти случаях; `native_historical_controls_exact=true` для сохранённых controls | Это не проверка исторического MIDI: `historical_midi_verified=false`; production math не менялась |
| `M1_ARITHMETIC_REVIEW` | Кандидаты `split` и `fused` для log совпадают между ОС и со штатным Linux на проверенном наборе | Штатный Windows сохраняет различия до 1 ULP; inference, historical MIDI, promotion и release acceptance не заявлены |

Измерения tuning-plan также сохранены без распространения на пользовательскую производительность: по семь trials на ОС, `exact=true`; отношение медиан fresh/cached примерно 1,245 на Linux и 1,452 на Windows. Это отдельные ограниченные CI-измерения, не новая гарантия скорости приложения.

## Воспроизводимость и границы

Из корня репозитория достаточно выполнить:

```text
python -B rust/progress/studio-3187-20261220-rust-owner-readback/read_workspace_logs.py
```

Команда только читает три уже сохранённых лога, проверяет их размеры/хеши, exact run/job identities, границы workspace и numeric markers, затем пересоздаёт два производных JSON. Тесты и приложение она не запускает.

`manifest.json` перечисляет каждый сохранённый файл с размером и SHA-256; `summary.json` содержит компактный машинный итог и явные ограничения. Этот результат подтверждает Rust CI данного SHA. Полный native owner handoff, два различных Portable для полного upgrade, общая UI-приёмка и T18 остаются отдельными задачами.
