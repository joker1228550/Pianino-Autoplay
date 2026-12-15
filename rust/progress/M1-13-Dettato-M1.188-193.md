# M1.188–M1.193 · Dettato: закрепление Repairer и раздельная диагностика тембра

## M1.188 — результаты, подтверждённые по GitHub Actions

- Exact d0abaea6: [development 49429379479](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429379479) format/offline/Linux/Windows Debug/Release/clippy SUCCESS; [Windows integrated 49429379663](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429379663) SUCCESS.
- Source-equivalent 4565539: [durable queue 49429207845](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429207845) SUCCESS.
- Original-weight repair [152149610873](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429207872/job/152149610873) and [152150211743](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429379592/job/152150211743) SUCCESS.

| Rows / width 192 | Run A serial/parallel µs | Speedup | Run B serial/parallel µs | Speedup |
| ---: | ---: | ---: | ---: | ---: |
| 128 | 9671 / 5795 | 1.67x | 11561 / 5132 | 2.25x |
| 256 | 27667 / 13747 | 2.01x | 41116 / 18061 | 2.28x |
| 512 | 89892 / 42819 | 2.10x | 163231 / 58023 | 2.81x |

Four workers; exact block bits. Four original-weight short A/B pairs exact, pinned MIDI/trace/stitch. Actual sampled feed-forward receipt mixed 1/4 workers: 9630→7631 and 8382→5710 µs; attention remained serial. Wall ratios 1.00560/0.99765 and 1.00155/1.00114, peak RSS deltas -52/+284 and +216/-68 KiB. No reproducible material process-wide speed or RSS gain.

## M1.189 — measured default policy

Enable only independent Repairer rows at >=128 note tokens (the smallest replicated block measurement), cap at available 1–4 workers. Smaller windows serial, explicit REPAIR_PARALLEL=0 restores serial. The prior experimental size heuristic is replaced with this conservative threshold. All query/key/value projection arithmetic, attention reductions, activation and residual order are unchanged; no parallel reductions. Unit boundary checks and reversed exact original-weight A/B added. This promotion is component-scoped, not release approval. New exact CI still required.

## M1.190–191 — classification: discriminate between two learned sources

Both previous global-probe jobs [152149611230](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429207872/job/152149611230) and [152150212130](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429379592/job/152150212130) measured all three compositions, reproduced MIDI and partition errors, failed unchanged full GM gate.

| Synthetic control | Pre-merge groups retained by bypass | Raw argmax / family-credit | Outcome |
| --- | --- | --- | --- |
| disjoint-timbres | 3+3 in first context | 80/80 for both | one program, 9 merged pairs |
| dual-timbres | 6+6 then 5+5 | 80/80 for all | one program, 36 merged pairs |
| three-segments | split 3+1 / 3+2 | different programs | split pairs 15→17 |

The family credit alone cannot explain those two controls. Synthetic timbre proxies are not reliable physical timbres. Do not disable global merge or relabel forcibly. Isolate the original pooled note log mass and the track classifier log posterior, then reproduce the exact previous alpha blend. Within explicit instrument study, emit posterior-top2-v1 for note/head/blended: two distinct labels, normalized masses, matching note count, alpha. Python checks shape, bounds, ordering, sum, blended top label vs original argmax; reports distinct top labels and head disagreements. Normal decode keeps its learned labels. Test original blend bits, deterministic ties, invalid/cancel and malformed evidence. These are uncalibrated mass scores, not physical identity or correctness. No model retraining, no classifier change promoted.

## M1.192 — independent annotated source staging

MusicNet official source https://zenodo.org/records/5120004, freely licensed/PD recordings and aligned CSV. Official archive is large; no original audio pair obtained in this environment. No permission to infer real results from generated fixtures. Existing local importer reused. New command:

```sh
python -B rust/baseline/tools/dettato_corpus.py plan-musicnet --piece /local/musicnet --track 1819 --target-seconds 48 --max-windows 8 --work /local/musicnet-plan
```

Requires authorized original test_data/test_labels pair. Parser shared with importer; checks original sample clock and bounds. Strict-overlap union ensures endpoints do not cut annotated notes (equal endpoints safe). Greedy nonoverlapping intervals 16–128s, at least two annotated GM programs, bounded note count, exact first_frame/last_frame and per-program counts; nearest available end to target. Deterministic annotation-only selection, not exhaustive. Can produce zero windows if no suitable cuts exist; no silence, labels or audio invented. Hash receipts verify unchanged input. Offline fixture plans and reimports a window and checks note count; long overlapping source without legal cuts rejected by planner. Independent real inference remains open; training exposure not proven.

## M1.193 — current QA

Existing combined Windows/dev/integrated/queue gates preserved. Original-weight repair and global-probe independent suites use new defaults and receipts; no added paid dependency. All new code/QA awaits exact commit results at time of staging.

| Gate | State |
| --- | --- |
| d0abaea6 dev and integrated Windows | PASS |
| Source-equivalent 4565539 durable queue | PASS |
| Prior repair original-weight exact and component benchmark | PASS, 4/4 exact |
| Prior global-probe full GM acceptance | FAIL, hypothesis rejected |
| New dispatch, posterior components and MusicNet planner | IMPLEMENTED, QA PENDING |
| Original-weight new-source recognition | OPEN |
| Full T18 | OPEN |

Stable/main untouched. No claim of full recognition acceleration, correction of instrument separation, actual independent real-corpus inference or release acceptance.

**M1.193 · Offline QA readback.** Exact 69b0d95 [49482800875/job/152330198653](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49482800875/job/152330198653) emitted PASS for evaluator, local corpus, and queue harness. MusicNet generated fixture: one clean window planned, reimported three annotated notes; not a real source. Rustfmt reported only the exact layout hunks in grouper_decode and grouper_predictions/tests. Applied those hunks and verified target blob hashes 32e14444 and c7dcb877. Native Linux/Windows, repair/global original weights, integrated Windows and durable queue still pending at read.
