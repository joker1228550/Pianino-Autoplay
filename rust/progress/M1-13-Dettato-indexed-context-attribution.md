# Dettato · индексированный Repairer context и независимая атрибуция GM

15.12.2026. Родитель `c62e8cbf31ed41996998e197dde2fe0cef5947a7`. Номера M1.194–198 ранее сообщались, но соответствующие исходные изменения отсутствовали в проверенном HEAD. Это новый проверяемый патч к фактическому дереву, а не утверждение о восстановлении байтов исчезнувшего кандидата.

## Repairer: O(n²) → O(n log n), O(n) память

Предыдущий `context()` обходил весь список нот для каждой из максимум 4096 строк. Новый ContextIndex строится один раз по уже отсортированным onset и 128 pitch buckets. Число соседей для chord/density/same-note, предыдущая и следующая ноты вычисляются двоичным поиском исходного f32 subtraction predicate. Сохраняется строгость границ 35/250/500 ms, самонали­чие в chord/density и исключение себя из same-note, simultaneous notes, первый источник при равном округлённом delta, signed zero, исходный prev_off и overlap, порядок арифметики signed_log. Оригинальный scan оставлен под cfg(test) как oracle. Не меняются веса, beat grid, Fourier, thresholds, repair insertions и MIDI ownership. Проверка входного порядка и cancellation сохранена.

В обязательной Rust матрице добавлены 202 оконных набора (200 seeded, 4096 последовательных, 4096 simultaneous) с bitwise сравнением 8 f32 признаков каждой ноты и отдельный boundary/cancellation test, включая ±0 и соседние f32 значения. Ignored component benchmark 128/512/4096 с median трех повторов и bitwise gate включён в существующий original-weight repair suite, без отдельного Windows job. До реального CI не считать ни точность, ни выигрыш по времени подтверждёнными; whole-inference timing оценивается отдельно.

## GM: атрибуция только взаимно однозначных атак

В существующий `source_instrument_quality` добавлен `unique_program_attribution`. Для каждого truth pitched event раздельно классифицируются native/upstream: absent (нет кандидата), ambiguous (несколько или обратная неоднозначность), correct/wrong (только взаимооднозначное pitch/onset сопоставление). Inclusive ±50 ms как в исходном match_notes; двоичный поиск по исходному subtraction, без ошибочного округления абсолютных границ. Отчёт: 4×4 joint counts, раздельно по GM программе, mutually-unique confusion, одинаковые/различные неверные метки обоих движков, predictions без onset-кандидата. Ни одно неоднозначное совпадение не считается доказанной ошибкой инструмента. Данные не доказывают причинность или физические источники одного GM. Ordered metrics, strict GM, partition и все acceptance thresholds неизменны. Self-test содержит конкретный смешанный случай, перестановку входа и 200 seeded brute-force comparisons на пограничных временах. Старые отчёты совместимы; новая информация добавляется только при новых оценках.

## QA readback и план

- Предыдущие [49490160835](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49490160835) и [49490474056](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49490474056): полные Linux/Windows Debug/Release/Clippy/format SUCCESS. Успех относится к исходным URMP/MusicNet tools, не к новому Rust патчу.
- [49490474099](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49490474099): real URMP source, pinned original assets, graph check, native release build и pinned upstream setup SUCCESS, real inference in progress при чтении. Не дублировать этот эксперимент немедленно.
- Новый exact commit: существующая combined OS/Windows integration/original-weight/queue матрица; в original-weight paths добавлен repair_features.rs и component benchmark. Никаких fake результатов, T18/real MusicNet/release OPEN, main/stable unchanged.

Следующий шаг: получить результаты оригинального real URMP run, сверить новые exact test/format/weight receipts, при необходимости исправить формат/дефекты; лишь затем применять measured classifier changes. Не объявлять M1 полностью принятым.

## Немедленная QA-коррекция

Exact `ba02d56` [49492720389/job 152363084552](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49492720389/job/152363084552): raw log содержит PASS для evaluator (включая 200 direct-scan GM comparisons), corpus, queue self-tests. Rustfmt job FAILURE, только два layout hunks в repair_features.rs; применены буквально, исходный blob 125946c51d8beba07f6027bb70cbfc185bc9aab1 → проверенный target a1055d368ca7bdb5e61247b12ee18f78a0a29ac4. Изменений алгоритма нет.

Независимая математическая проверка в текущей Linux-среде Python/NumPy: 204 окна, 28 336 строк, 0 отличий raw f32 neighbor/overlap values и counts относительно прямого перебора, включая 4096 sequential, 4096 simultaneous и два boundary/signed-zero fixtures. Это не исполнение Rust, не полная bitwise inference и не измерение ускорения. Native Rust QA и original-weight tests продолжаются. 

## Native QA and replicated component measurement · fe69cb3

[Development 49492890032](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49492890032) SUCCESS: format, Ubuntu/Windows Debug, Release, Clippy. Raw OS logs confirm 202-window bitwise oracle and boundary/signed-zero test passed in both profiles on both OS, and 31 Python source tests each. [Integrated Windows 49492890092](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49492890092) SUCCESS. Source-equivalent `ba02d56` [durable queue 49492720514](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49492720514) SUCCESS. [Repair original weights job 152363084122](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49492720398/job/152363084122) and [corrected format exact 152363653169](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49492889963/job/152363653169) both SUCCESS with original pinned assets/graphs and diagnostic CPU gate. Context benchmark measured three paired medians in each independent run:

| Notes | Old scan A ns | Index A ns | Old scan B ns | Index B ns |
| ---: | ---: | ---: | ---: | ---: |
| 128 | 32603 | 18943 | 32917 | 19066 |
| 512 | 434835 | 102128 | 451727 | 94621 |
| 4096 | 26246425 | 1131163 | 26436679 | 1154361 |

All exact bits, ~1.72×, 4.26–4.77×, 22.90–23.20× component speed. No whole-inference acceleration claim. Retain indexed production context. Global-probe suites still running at read, no full T18 closure. Real URMP result exposed separate refinement collapse and transcriber bottleneck; [see controlled next experiment](M1-13-Dettato-real-urmp.md).
