# Dettato: область доказанного расхождения программ

Read-only разбор сохранённого
[run 50675560049, global-probe job 156369184043](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50675560049/job/156369184043).
Исходник: **`e8ff2553f0e67f61fad9674262c27dc403b0f54f`**. Прогон остаётся
**FAILURE**. Новый inference не запускался; алгоритм, пороги и маркировка
результатов не изменялись. Полные hashes и извлечённые показатели — в
[Studio-3187-20261221-DETTATO-SCOPE.json](Studio-3187-20261221-DETTATO-SCOPE.json).

## Что именно означает 3/7

Это совпадение программы GM у сопоставленных нот с независимым upstream
`097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a`:

| Случай | Совпали pitch/onset | Совпала программа с upstream |
|---|---:|---:|
| three-segments-22k | 7/7 | 3/7 |
| disjoint-timbres-22k | 6/6 | 6/6 |
| dual-timbres-22k | 12/12 | 12/12 |

У первого синтетического примера annotation задаёт **program 0** всем семи
нотам. И native, и upstream имеют **0/7** совпадений программы с этой truth:
upstream назначает program 68 всем нотам. Поэтому 3/7 измеряет переносимость
результата upstream; качество определения исходного инструмента оценивается
отдельно. `heldout_confirmed=false`, реальные записи не приняты.

## Расхождение существует до MIDI writer

Сохранённый `pre-merge-v1` trace содержит:

| Контекст исходного WAV, секунды | Строки Grouper | Выбранная программа | Ноты, оставшиеся после ownership/stitch |
|---|---:|---:|---:|
| 0–20 | 4 | 71 | 3 |
| 12–33,5 | 5 | 68 | 3 |
| 28–33,5 | 2 | 80 | 1 |

Те же программы уже присутствуют перед `render_tracks` в
[grouper_decode.rs](https://github.com/joker1228550/Pianino-Autoplay/blob/e8ff2553f0e67f61fad9674262c27dc403b0f54f/rust/crates/recognition/src/dettato/grouper_decode.rs).
[engine.rs](https://github.com/joker1228550/Pianino-Autoplay/blob/e8ff2553f0e67f61fad9674262c27dc403b0f54f/rust/crates/recognition/src/dettato/engine.rs)
вызывает pitched inference отдельно для каждого сохранённого контекста.
Stitch сохраняет семь атак, без дубликатов и continuations; seam gate проходит.
Данные локализуют различие в контекстном именовании Grouper до сериализации.

Одной сменой expected-credit объяснить результат нельзя: для первого контекста
raw argmax равен 73, выбранная expected-credit программа — 71; оба отличаются
от full-upstream 68. Для третьего контекста и note posterior, и track-head
имеют top-1 program 80. Их величины не объявлены калиброванной вероятностью
правильного физического инструмента.

## Чего пока не хватает

`context_reference_available=false` и `per_segment_router_parity_verified=false`.
Сохранённого upstream reference на **тех же** трёх контекстах нет. Поэтому
нельзя установить, какая часть расхождения вызвана областью контекста, а какая
— конкретной численной или логической ошибкой native реализации. Следующий
предмет сравнения — одинаковые context inputs и Grouper posteriors/partition
до writer. В этом разборе недостающие данные не создавались.

Уже сохранённые альтернативы не приняты:

- `min_notes=1` не меняет ноты или программы: остаётся 3/7.
- Дополнительный skip-global probe ухудшает parity до 1/7 и увеличивает
  split pairs с 15 до 17.
- Instrument candidate изменяет четыре программы и даёт 7/7 против upstream
  на этом примере, но corpus `program_partition_controls_verified=false`.
  Сводные `candidate_for_further_validation` и `promoted` остаются false;
  исходная truth program 0 этим не подтверждается.

## Привязка источников

Артефакт **17388161145**, 167 353 байта, скачан и сверён по SHA256
`35693f6d7725316f9ba7886f93af0991250fabd068e13f83467671cb9de6602a`.
Его `long-evaluation.json` имеет SHA256
`b4fce1c774f14f94dea08da9332c92f158dbf9c661175f2bb8f6973d6898bed1`.
Исходный WAV: `c8c5bb677b9518a5e64d667e99e24532dc565227e92e33ebb58fbf1ed5f20733`.

Байтовое сравнение Git-источников подтвердило, что четыре файла
`dettato_eval.py`, `dettato/grouper_decode.rs`, `dettato/engine.rs` и
`dettato/instrument_study.rs` **не изменились** между указанным e8ff2553 и
`b45877bc698e0f39061944a00f3ed63ff872cb31`. Их отдельные SHA256, model-lock hash
и native binary hash из исходного receipt сохранены в JSON. Детальная
численная приёмка Dettato, реальные записи и release acceptance остаются OPEN.
