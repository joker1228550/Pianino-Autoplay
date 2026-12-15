# M1.170–M1.175 · Dettato: подтверждённая память и масштабирование кластеризации

## M1.170 — реальные замеры grid-release

Original-weight jobs: [49419407751/job/152115537284](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419407751/job/152115537284) and [49419556831/job/152116062299](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419556831/job/152116062299), оба SUCCESS. Each pair uses one runner, same forced dense kernel, original model weights and pinned input. Four exact MIDI/trace/stitch comparisons.

| Run / материал | Retained RSS KiB | Released RSS KiB | Saved KiB | Retained wall s | Released wall s |
| --- | ---: | ---: | ---: | ---: | ---: |
| 49419407751 smoke | 333072 | 277916 | 55156 | 33.687793 | 33.690475 |
| 49419407751 sampled | 428256 | 373156 | 55100 | 90.388976 | 91.697529 |
| 49419556831 smoke | 332852 | 277696 | 55156 | 33.266877 | 33.153815 |
| 49419556831 sampled | 428492 | 373128 | 55364 | 90.382136 | 90.400412 |

Repeatable reduction ~53.8–54.1 MiB: ~16.6% smoke and ~12.9% sampled. This is measured whole-process high-water RSS for **grid-release** (release previous stem convolution tensors), not the older stem-stream or later profile-stream. No stable wall speed gain; one sampled run is ~1.45% slower. Keep current grid-release default and diagnostic fallback. SHA of both pinned MIDI matches earlier evidence.

## M1.171–172 — exact clustering

Dense labels are compacted in O(n), preserving ascending original-label ordering and allocating at most n machine words; sparse and extreme IDs use the prior sorted oracle. Once only one compacted group remains, refine/absorb cannot split it; skip those no-op passes. Full note validation precedes this decision. No instrument threshold changed.

New opt-in CLUSTER_PARALLEL=1 prepares the condensed F64 matrix on bounded workers using the existing parallel::blocks. Each worker writes exclusive contiguous pair ranges, resolves its initial triangular row by binary search, then advances i,j in original order. No parallel floating-point reduction, no change of individual distance arithmetic, linkage merges or tie order. Default remains serial. Dedicated tests compare exact bits and linkage output for 1–4 workers, irregular partitions, negative zero, ties, nonfinite rejection and cancellation. Independent local Python oracle actually run: 1009 triangle shapes × 1–4 workers, up to n=4096; 1006 compaction cases, up to n=200000; no failures. This validates the indexing and compaction logic, not the native binary.

Release benchmark for 512/1024/2048 rows and 128 coordinates compares actual serial/parallel fills in three alternating paired trials on the same runner, exact matrix bits. Original-weight cluster suite independently checks short pinned MIDI and config parity; sparse short inputs need not activate >1 worker and are not proof of large-matrix speed. Candidate not promoted without measured evidence.

## M1.173–174 — long composition resources

After prediction, drop the fully consumed window PCM/taps before folding owned predictions into song aggregates; release best-window score vector after the last visit. Mathematical order and results unchanged. Added 1800-second structural regression at 8kHz: engine reads 113 contexts, each no larger than 24 seconds, injects one owned note per 16-second core, verifies timestamps, final tail, duration, progress and repeat MIDI export. This is deterministic orchestration/stitch coverage, not an actual 30-minute trained-weight inference run.

## M1.175 — QA and unresolved work

| Gate | State |
| --- | --- |
| 382ef226 grid-release original weights | PASS 4/4 exact, reproducible RSS saving |
| 382ef226 integrated Windows 49419556960 | PASS |
| 382ef226 durable queue 49419556740 | PASS |
| 3408b07 dev format/offline/Linux | PASS |
| 3408b07 Windows full dev | PENDING at read |
| 3408b07 profile/global original-weight experiments | PENDING at read |
| New dense compaction/triangle/long engine Rust QA | PENDING |
| New large clustering performance and original-weight regression | PENDING |
| Independently annotated real multitrack materials | OPEN |
| Full T18/release | OPEN |

Existing original-weight profile-stream and global-probe suites continue independently on their existing commits; do not rerun them on every small exact optimization. Current original-weight push focus is cluster, including the new release benchmark. Consolidated Windows QA and queue acceptance preserved; explicit switches sanitized. No claim of instrument separation fix or new CPU speed until evidence. Stable/main unchanged.

**M1.175 · QA readback and immediate formatting fix.** b21e1e1 offline evaluator/local corpus/queue self-tests PASS ([49421786313/job/152123818370](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421786313/job/152123818370)). Rustfmt failed only on the logged layout changes in engine.rs and grouper_cluster.rs; applied exact patch, source blob SHAs 23b4e256/a6827dbe, verified destination d4486b87/95363006. Native tests, large-matrix benchmark, original-weight and integrated Windows acceptance still pending; no functional success claim for the new commit until completion.

Follow-up: exact 62f351bf [49421937111](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421937111) dev Linux/Windows Debug/Release/clippy/format SUCCESS; integrated [49421937013](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421937013) SUCCESS; source-equivalent queue [49421786333](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421786333) SUCCESS. Cluster A/B [49421786409](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421786409) and [49421937023](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421937023) SUCCESS, four short exact pairs and six independent large matrix measurements. See [M1.176–181](M1-13-Dettato-M1.176-181.md).
