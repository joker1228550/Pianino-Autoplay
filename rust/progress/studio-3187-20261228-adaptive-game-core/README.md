# Adaptive Game Assist: child-owned coordinator core

Дата: 2026-12-28. Это завершённый слой исполнения и проверки на synthetic fixtures; ordinary Adaptive UI, новый wire и архив следующей версии в этот срез не входят.

## Что реализовано

`PreparedGameAdaptive` сохраняет исходную Session с адаптивным потолком и заранее проверяет все пять вариантов каждой фразы на точном source sample clock. Проверяются две непустые партии, физическая раскладка, Shift/retrigger ограничения, неизменная source identity, 100% tempo, максимум 100 000 исходных нот, отмена и bounded horizon. Перевод в канонические кадры не запускает повторное распределение нот. Непомеренный baseline не получает вымышленный measured Skill identity.

Новый child-owned `AdaptiveScoreOwner` принимает целые фактические capture batches и сначала проверяет их целиком через GameClock. Реальные атаки поступают в существующий Rhythm/Session scorer; родитель не передаёт оценки, strength или выбранные уровни. Clock учитывает последнюю возможную Human-атаку среди всех проверенных вариантов и общий release tail. Старые fixed admission и clock сохраняются.

Координатор сохраняет неизменяемый префикс уже показанных фраз, отдельный журнал revisions и точный program-event ledger. Не более 256 commits и 256 revisions. Начальное обязательство имеет `observed_source_frame=None`, поэтому подготовка не выдаётся за фактическое наблюдение. Уровни выбирает только существующая Session по фактической игре и заданному ceiling. Подготовленный display horizon дополнен 8 ms защитой физического Shift lead.

`Driver::replace_future` заменяет только проверенный будущий suffix атомарно. Timeline, Timing, уже потреблённые события, включительный prefix до `max(frozen_through,last_frame)` и held-key state должны совпадать. Cursor, ACK/deadline, sequence, held/down/up, logical shift, pending restoration и failure latch не сбрасываются. Все fallible construction/allocation завершаются до изменения Driver. Если новая атака обнаруживает изменение из capture callback во время `advance_clocked`, `pending_cut` не позволяет отправить старое событие изменённой фразы до внешней синхронизации.

Native wrapper использует тот же retained child Owner/target/Endpoint и явную авторизацию, что fixed-путь. Отдельный тип adaptive `Closed` не допускает выдачи adaptive результата за fixed `G9F3`.

## Проверки

Все команды выполнялись из `rust/`, Rust 1.88.0, с `CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`. Команды воспроизведения, SHA-256 исходников и логов находятся в `local/manifest.json`.

| Проверка | Результат | Факт, который проверен |
| --- | --- | --- |
| Adaptive preview bridge | 3 passed | Все пять масок на точном sample clock; свежесть/источник/tempo/cancel/horizon; signed pre-roll |
| Adaptive coordinator | 6 passed | Реальные capture batches, слабая/сильная игра, ceiling, точные итоговые program edges, malformed batch, cancel, capture loss при удержании, stale mutable suffix, 8 ms boundary |
| Neon game regressions | 152 passed | Fixed и adaptive game core/clock/receipt/admission tests |
| Preview Session regressions | 54 passed | Существующие fixed/fragment/session правила |
| Assist game-plan regressions | 19 passed | Физическая preflight и variants |
| Scheduler | 35 passed | 7 новых atomic-suffix tests, 3 adaptive builders и 25 существующих scheduler tests |
| Windows MSVC Neon all-targets Clippy | exit 0 | `--target x86_64-pc-windows-msvc -- -D warnings`; компиляция native wrapper, не физический запуск |

Финальная synthetic fixture содержит 8 фраз по 12 атак с интервалом 500 ms и расстоянием 12 s между фразами. Первые две слабые фразы понижают уровень, последующие сильные возвращают его в пределах ceiling. Детерминированный fake clock продвигается шагами 10 ms; реальные ожидания и внешние музыкальные материалы не используются. Проверка независимо сверяет фактически отправленные program edges с final ownership.

Начальные неуспешные логи сохранены в `local/initial/`. Они выявили ошибочные ожидания теста, а не основание ослабить требования: короткая Easy-партия имела только три атаки и корректно классифицировалась Short; clean cancel и capture loss при удержании имеют разную receipt семантику; текущий legacy архив не принимает adaptive virtual mode. Fixture расширена до четырёх и более Easy-атак, assertions разделены по реальным terminal условиям. Неверное предположение о том, что первая нота fixture обязательно Program Shift, заменено проверкой настоящей границы фразы/8 ms; shifted tail и held prefix отдельно покрывает scheduler. Windows compilation исправила повторный Boundary impl и lexical lifetime sampler без изменения guards.

## Границы этого среза

- Этот срез не включает ordinary Adaptive preparation/start, G9A payload/progress/final, adaptive Guide или versioned archive. Fixed G9P1/G9F3 и PNREVIEW1/2/3 не ослаблены.
- Существующий архив намеренно отклоняет adaptive virtual snapshot. Core возвращает явный `archive_error`; успешное completed исполнение сохраняет Session journal в памяти. Legacy cancel очищает interrupted journal. Snapshot-before-cancel и отдельный GameAdaptive archival contract являются следующим слоем, а не доказанным свойством этого среза.
- При изменении уровня координатор собирает весь выбранный event vector и seek index заново. Это bounded O(N), но не измеренная realtime характеристика. Нет заявления о соблюдении latency/performance budget на предельном размере.
- Native wrapper проверен компилятором; реальный target, физические клавиши, long-run capture и end-to-end ordinary Adaptive acceptance остаются открытыми.
- Общий Linux workspace gate выполняет интегратор отдельной командой после source freeze; приведённые focused gates не подменяют этот результат.

Начало разработки: базовый bundle `bf45b1e8afcf35fa983cab4a2076a993bd904e2f`. HEAD при freeze-manifest: `b71dedc4e57b6bcfa6901bf6fd43f0a5fa19e9a8`. Изменения внутри рабочего дерева фиксируются manifest по содержимому, а не объявляются уже опубликованным коммитом.
