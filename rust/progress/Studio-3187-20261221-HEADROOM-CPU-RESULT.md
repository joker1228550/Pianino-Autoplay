# Pianino Studio 3.18.7 — measured headroom and CPU panel disposition

21 December 2026. Exact source binding: development ccc97009380206aec1081415f0c4135f72966358. Development and validation only, no release.

## Explicit headroom — PASS

Source [010bf1b9](https://github.com/joker1228550/Pianino-Autoplay/commit/010bf1b9145df1bf2f889c941222024ca905b54b). Initial [50801259704](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50801259704) failed pinned rustfmt before compilation; corrected only four formatting hunks. Repeat [50801781830](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50801781830): SUCCESS both Windows and Linux. Six native integration tests each Debug/Release, formatter and Clippy passed. Same stock bank and exact two archived real MIDI sources.

| Recording | Tone | Unity clipped stereo samples | Explicit headroom clips | Gain | Peak PCM16 | Seek probes |
|---|---|---:|---:|---:|---:|---:|
| 2382 | Classic | 0 | 0 | 1 | 17576 | 39 |
| 2382 | Expressive | 0 | 0 | 1 | 17576 | 39 |
| 2628 | Classic | 658 | 0 | 0.7159042 | 29490 | 33 |
| 2628 | Expressive | 252 | 0 | 0.76776654 | 29490 | 33 |

Identical reported results on both OS. No shortened tails or held layers; all 144 probe windows per OS sample-exact against their own full render. Archive hash, notes, routes, and duration preserved. The previous unity failure remains evidence. These are offline render results, not a listening/physical/external-player acceptance. Explicit gain only; ordinary preview still unchanged.

Artifact receipts reported by GitHub (not independently rehashed by this chat): Windows 17438027732 SHA-256 d84eb858fdf5db881e648b137ec5b391089ff47a08fd04414013c11082e118ee; Linux 17438093305 SHA-256 a5aec0c8b967a4591c5de60c8ac5e25bd08bce35fcce9233fa8d3dc376108c57.

## CPU cache panel — measured, rejected for promotion

Source [5d483ef8](https://github.com/joker1228550/Pianino-Autoplay/commit/5d483ef8b2726727d48b02e879d1569c2e6c3f99). First [50800198395](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800198395) formatter FAIL corrected exactly. [50800904690](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800904690) SUCCESS: offline contracts both OS, exact scalar Debug/Release, original-weight 8 processes and independent readback PASS. Same-binary two-worker comparison, fixed synthetic smoke, no retries.

| Kernel | Median wall seconds | Median user+system CPU seconds | Peak RSS range KiB |
|---|---:|---:|---:|
| Wide | 36.173925 | 69.385 | 275716–275748 |
| Split | 38.574767 | 74.265 | 275728–275808 |
| Pair | 36.244738 | 69.570 | 275724–275748 |
| Pair-panel | 36.444799 | 70.010 | 275652–275904 |

Pair-panel is about 0.75% slower in wall time and 0.90% more CPU time than Wide, not at least 3% faster than every control in each round. No speedup promotion, no production default change. Do not substitute results across different CI hosts. Artifact 17438416794 SHA-256 e5a5b207acc865a6d0d8fa4c0300dec02864f893ab5c56d19244e893864ab7d4 (GitHub reported).

## Next functional direction

Explicit lossless instrument-scope archive candidate [130ebe8d](https://github.com/joker1228550/Pianino-Autoplay/commit/130ebe8da63b237e8141c4b10a718b65abf23487) is implemented in its own branch; actual archive transport and historical reference/corpus bindings; no loosened quality gate. Initial two formatter failures corrected; [50802751326](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50802751326) running. No candidate-quality outcome claimed.

At recording, development integration CI 50800763007 / M0 50800762973 / original-weight 50800763026 still running. The confirmed headroom source is deliberately left in its tested branch so a new code push does not cancel the existing long checks. This commit is documentation only. Overall T acceptance OPEN, Ordinary UNCONFIGURED, no physical or release promotion.
