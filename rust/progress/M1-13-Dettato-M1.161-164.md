# M1.161–M1.164 · Dettato — lifetime, независимые малые группы и регрессия

## Уже подтверждённое

- M1.156–157: [original weights 49416755853](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49416755853) SUCCESS. Третье повторение, те же pinned MIDI:
  - pitched-smoke: retained 332840 KiB / 33.633130327 s, stream 332972 KiB / 33.594668010 s, экономия −132 KiB.
  - sampled-dusk: retained 428372 KiB / 90.021219715 s, stream 428248 KiB / 89.749275002 s, экономия +124 KiB.
  - Совпадение MIDI, trace и stitch 2/2; суммарно 6/6. Выигрыш high-water RSS не воспроизводится; прежнюю stream-оптимизацию оставляем как exact устранение дублирования, не как подтверждённую экономию RSS.
- [Integrated Windows 49416756003](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49416756003) SUCCESS.
- M1.158–160 (1c4dfa5): [49417916647](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49417916647), format + Linux/Windows Debug, Release, clippy SUCCESS. Индекс polyphony дополнительно независимо проверен локально: 1000 seeded random boundary fixtures + 2×3000 нот, совпадение с quadratic oracle. Не выдавать Python cross-check за Rust-тест; нативная проверка подтверждается CI.
- [49417916619](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49417916619) (lane-plan, instruments), [49417916587](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49417916587) (Windows integrated) и [49417916815](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49417916815) (queue) ещё не завершены в момент чтения.

## Реализация

**M1.161–162 — рабочий набор памяти.** В LaneNet Stem заменены shadowed Grid на последовательное присваивание. Rust освобождает прежний Vec после завершения очередного convolution, до следующего; только один input/output пары одновременно нужен для каждого слоя. Все операции, порядок, параметры и активации сохранены. Working branch использует exact early-release; GRID_RELEASE=0 включает прежнюю функцию для сравнения. Отдельные тесты битового совпадения 1×1, чётных/нечётных кадров, 288 bins, signed zero, cancel. Original-weight suite grid-release сравнивает отдельные процессы на одном runner, forced kernel, одинаковые CPU switches и MIDI/trace/stitch, RSS и wall + stem profile. Фактическое снижение RSS ещё не измерено, не гарантировано.

**M1.163 — локальная инструментальная классификация.** Известный upstream refine принудительно присоединяет группы ниже min_notes к более крупным, даже при независимых эмбеддингах. Сохранение малых групп — гипотеза, не доказанная причина конкретных real-source failures. В диагностическом режиме PARTITION_PROBE=1 только min_notes=1, остальные параметры прежние; switch действует лишь при explicit instrument study, не при обычной обработке или durable queue. Controlled unit test с двумя ортогональными инструментальными представлениями: обычный min_notes=3 ожидаемо объединяет 3+1, probe сохраняет 2 группы. Внешний evaluator повторно запускает полный состав с оригинальными весами и forced kernel, сохраняет отдельный MIDI и stage-counts-v2, проверяет неизменность upstream stages/segment ownership/drum router, note multiset без GM, неизменность ударных, точную аннотированную разбивку и полную upstream GM nonregression. Результат может быть отвергнут даже если визуально стало больше групп. Никакого ослабления прежней V2/GM/T18 приёмки.

**M1.164 — контроль качества.** Две независимые Linux original-weight suites в одном workflow matrix. Совместимые Windows dev и integrated QA в существующих jobs, durable queue сохраняет отдельную обязательную проверку с очисткой новых switches. Offline tests включают положительный пример и отказ при изменении нот, ухудшении upstream GM, ложном/неполном stage receipt. Все проверки нового коммита ожидаются; точные результаты фиксируются по завершённым job, не прогнозируются.

| Область | Статус |
| --- | --- |
| Exact stream A/B (предыдущий) | PASS 6/6 |
| Устойчивый peak RSS от stream | NOT CONFIRMED |
| M1.158–160 native dev OS | PASS |
| M1.158–160 lane-plan & instrument original-weight | PENDING |
| M1.158–160 integrated Windows / durable queue | PENDING |
| Grid-release lifetime | IMPLEMENTED, QA/measurement PENDING |
| Small-partition probe | IMPLEMENTED, QA/measurement PENDING |
| Независимые реальные инструменты | OPEN |
| T18 / release | OPEN |

Stable/main unchanged. Нет утверждения о новом измеренном ускорении, полном разделении инструментов или release acceptance.

**M1.164 · Immediate QA correction.** First exact commit 3d09a61 offline evaluator failed before runtime ([49419286085](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419286085), job 152115110268) due to Python reserved keyword `global` in a test fixture's dict keyword arguments; independent grid/probe jobs failed at the same initial self-test. Replaced fixture with explicit string keys and made the malformed global-count test target the actual key. No recognition code or acceptance thresholds changed. New exact CI required.

**M1.164 · QA readback and format correction.** On 312308a, job [152115537276](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419407740/job/152115537276) emitted PASS for evaluator, local corpus and queue self-tests after the syntax fix. Rustfmt failed on exactly two whitespace hunks; applied its logged patch, checked source blob SHAs 2ab5ea5c and 9cd14546; expected targets 2909cdff and 3e0c041e. Prior queue job 152115111393 failed on the same imported evaluator syntax error; added evaluator to durable queue workflow path filter so dependency edits cannot bypass the acceptance run. New exact Rust/weight/Windows QA remains pending.

Follow-up: exact 382ef226 dev QA [49419556980](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419556980) all SUCCESS (offline tests, rustfmt, Debug/Release/clippy Linux+Windows). Original-weight grid-release and min-notes probe plus integrated Windows and queue still active at read. New stage localization from M1.158–160 shows collapse before small-group refinement; isolated global probe added in [M1.165–169](M1-13-Dettato-M1.165-169.md).

Follow-up: independently replicated original-weight grid-release [49419407751/job/152115537284](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419407751/job/152115537284) and [49419556831/job/152116062299](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419556831/job/152116062299) SUCCESS; four exact comparisons, actual peak RSS reduction ~54 MiB on two inputs, no consistent wall gain. 382ef226 integrated Windows and durable queue SUCCESS. See [M1.170–175](M1-13-Dettato-M1.170-175.md) for measured rows. Min-notes probe still active at read.
