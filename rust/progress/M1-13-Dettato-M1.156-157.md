# M1.156–M1.157 · Dettato / функциональная приёмка

Дата: 15.12.2026. Рабочая ветка `implementation/neon-studio-20261207`.
Основа: `7e443cad` и эквивалентный по вычислениям форматированный `d38cb9e1`.
Измерения: [49414588044](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49414588044)
(job 152098698597), [49414826505](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49414826505)
(job 152099501914), оба SUCCESS. Пары — отдельные процессы одного runner,
принудительно одинаковый dense kernel, GNU time peak RSS (KiB), включая загрузку.
Не сравнивать абсолютную скорость между runner.

| Run / материал | RSS retained → stream, KiB | Экономия KiB | Wall retained → stream, s | MIDI/trace/stitch |
| --- | ---: | ---: | ---: | --- |
| 49414588044 / pitched-smoke | 332892 → 332884 | +8 | 35.932927 → 35.599114 | exact |
| 49414588044 / sampled-dusk | 428356 → 428508 | −152 | 96.152265 → 95.792138 | exact |
| 49414826505 / pitched-smoke | 333008 → 333156 | −148 | 33.518950 → 33.375157 | exact |
| 49414826505 / sampled-dusk | 428388 → 428336 | +52 | 90.705986 → 89.867511 | exact |

Устойчивой экономии пикового RSS нет. Удаление дублирующего тензора
не эквивалентно снижению high-water RSS всего процесса.
Четыре пары немного быстрее (0.37–0.93% по сокращению wall time),
но эффект мал и не доказывает существенного ускорения.
Сохраняем exact stream и escape hatch `PIANINO_DETTATO_STEM_STREAM=0`,
не заявляем экономию RSS. SHA MIDI: pitched
`21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a`,
sampled
`85c9bb119fb53e054df0f4062a68a5fe6e80b5f2f52239a0b9f6e04d63d3cffd`.

## Профиль CPU

| Run / материал | Transcriber, ms | lane_post_depthwise inclusive, ms | Calls |
| --- | ---: | ---: | ---: |
| 49414588044 / pitched | 33693 | 18866.399 | 57 |
| 49414588044 / sampled | 90834 | 49562.802 | 142 |
| 49414826505 / pitched | 31531 | 17444.524 | 57 |
| 49414826505 / sampled | 85049 | 45893.080 | 142 |

`lane_post_depthwise` — крупнейшая измеренная inclusive-группа; в ней
смешивание высот, нормализация и два dense projection + GELU.
Нельзя суммировать вложенные таймеры и выдавать за wall time.
Кандидат pitch-route plan исключает повторный расчёт границ/смещений,
сохраняя точный порядок float операций. По умолчанию прежний путь;
добавлены сравнения 1/2/4 workers, batch/layer norm, края, повторяющиеся
taps, signed zero. До измерения и QA кандидат не продвигается.

## Матрица

| Область | Статус | Подтверждение или блокер |
| --- | --- | --- |
| 8 pinned assets / 4 native graphs | PASS (diagnostic) | Оба original-weight run SUCCESS |
| Smoke pitch/program onset/offset | PASS | F1 1.0 / 1.0 |
| Sampled Dusk pitch/program | PASS (diagnostic) | F1 .965517 / .965517, 2 лишних атаки, ноль пропусков |
| Drum router, short inputs | PASS | Оба run, оба входа |
| Exact stem stream | PASS | 4/4 MIDI/trace/stitch; известные хэши совпали |
| Stable peak RSS reduction | NOT CONFIRMED | 2 положительных и 2 отрицательных дельты |
| Lane pitch-route candidate | PENDING | Новые тесты, отдельные замеры необходимы, default unchanged |
| Long annotated timing / seam proxy | PASS (proxy) | M1.154: 25/25 attacks+offsets, 4/4 crossings |
| Full upstream GM parity | FAIL | [49410327609](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49410327609), instrument job 152083512940 |
| Distinct instrument groups | FAIL | 2/2 controls collapsed baseline/candidate/upstream, 9/36 merged pairs |
| V2 program hypothesis | NOT PROMOTED | Positive .42857→1.0, controls fail; stricter pairwise gate |
| Global drum margins | REJECTED | M1.154: 3/3 lose timing-matched hits; unchanged defaults |
| Source mixer validation | PASS (offline) | [49414588061](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49414588061), 2 stems/2 annotations; no real source corpus |
| Linux/Windows unit/lint/format | PASS on d38cb9e1 | [49414826557](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49414826557) |
| Integrated Windows | PASS on 7e443cad | [49414588011](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49414588011); exact d38 run pending at observation |
| Durable queue original weights | PASS on 7e443cad | [49414588237](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49414588237) |
| New M1.156–157 changes | PENDING | Requires CI of new exact commit; not local Windows/Rust execution |
| Independent real multitrack recordings | OPEN | No real separately annotated sources supplied |
| Full T18 / release | OPEN | All previous unresolved requirements remain; no release approval |

Evaluator now records paired stem summary, inclusive layer ranking and
explicit replication requirement; never derives stable RSS claim from one run.
Instrument evaluator indexes note identities/onsets, retains original absolute
tolerance; rejects two-group partitions with any merged/split pairs, including
unchanged incorrect partitions. Actual musical defaults and thresholds unchanged.

Follow-up: [M1.158–160](M1-13-Dettato-M1.158-160.md). Exact d38 integrated Windows 49414826504 SUCCESS; M1.156–157 format/offline job 152106226671 SUCCESS.

Третий независимый прогон [49416755853](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49416755853) SUCCESS: smoke 332840→332972 KiB, 33.633130327→33.594668010 s, RSS −132 KiB; sampled 428372→428248 KiB, 90.021219715→89.749275002 s, RSS +124 KiB. MIDI/trace/stitch exact 2/2. Итого 6/6 exact, пиковый RSS по-прежнему неустойчив. Integrated Windows [49416756003](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49416756003) SUCCESS.
