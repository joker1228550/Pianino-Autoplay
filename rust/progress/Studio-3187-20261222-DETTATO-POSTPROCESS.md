# T18 / §16 — точная оптимизация группировки и признаков коррекции Dettato

База `b1ca8553423c02e2b4898b70039fdbe4d21f917e`. Один новый функциональный блок: 
- Вместо проходов по колонкам спектра для каждой из 176 серий кандидат читает непрерывные кадры одного канала. Накапливает те же F64 суммы и F32 квадраты, округляет оба префикса до F32 на каждом кадре, сохраняет только моменты в начале/конце каждой ноты. Даже неиспользуемые полосы проверяются на переполнение. Порядок callback и идентичность нот сохранены.
- Независимые каналы, occupancy prefixes, 72 полные beat hypotheses и строки repair делятся на непересекающиеся работы. Никаких параллельных редукций, вложенных worker pools, уменьшения контекста, разрядности, смены модели или пропуска инструментов. Общий worker cap <=4, мелкие работы serial. Память дополнительных scratch измеряется, не предполагается выигрыш.
- Отдельный диагностический opt-in PIANINO_DETTATO_POSTPROCESS=1; штатный режим остаётся прежним до доказанной приёмки. Прежние retained/streamed профили доступны. Новые тесты сравнивают каждый FP32 бит, 1/2/4 workers, границы и 4096 нот, signed zero, пустой вход профилей, overflow и отмену. Пять paired component timings на 128/4096 нот, реальные исходные четыре графа на двух предварительно закреплённых MusicNet отрывках на каждой ОС, точные MIDI/segment/stitch, OS CPU/RSS/wall и actual stage/worker receipts. Не утверждать результат до завершения CI. Не публиковать EXE или release.

PR #17 отдельно принят на объединённую verification ветку после двух точных SUCCESS на 01731d9c; диагностический owner-close и общий T24 остаются OPEN. Это не включение postprocessing в production.

## Реальные компонентные результаты

Exact 2d3a0db2 [51068832752](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51068832752): Linux 192+8 functional executions, Windows 192+8 functional executions, оба Clippy SUCCESS, каждый бит профилей и repair features совпал. Пять парных замеров, median, 2400 спектральных кадров / 9 channels, 4 workers:

| OS / operation | Notes | Serial ms | Candidate ms |
|---|---:|---:|---:|
| Linux profiles | 128 | 31.214139 | 4.268026 |
| Linux profiles | 4096 | 30.087381 | 4.659012 |
| Windows profiles | 128 | 10.474900 | 4.373100 |
| Windows profiles | 4096 | 12.336900 | 5.162600 |
| Linux repair | 4096 | 4.545258 | 2.159657 |
| Windows repair | 4096 | 8.970200 | 4.368300 |

Принудительные 4 workers для 128 нот repair медленнее (Linux .161176→.201857 ms; Windows .269800→.951500 ms), поэтому runtime threshold 100000 operations оставляет такие окна serial. Component wall times, not total inference, CPU or memory reduction. Initial formatter FAIL only formatting; exact output verified for four files. Do not cancel the first original-weight jobs on a formatting-only push. Both original-model jobs still OPEN; candidate remains opt-in.
