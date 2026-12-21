# Pianino Studio 3.18.7 · recorded instrument-scope development result · 21.12.2026

## Verdict

The fixed five-recording measurement on [de99e691](https://github.com/joker1228550/Pianino-Autoplay/commit/de99e69119b7883b597e0b1031f16eecf9f45e81) is **COMPLETE (5/5)**. [Run 50733848855](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50733848855): native and measure jobs SUCCESS; candidate-quality job **FAILURE**. All eleven planned full inference child processes exited 0; no timeout or retry. The native ordinary path is unchanged, and the candidate is not promoted. This is a development cohort, not independent holdout or acceptance under §13.4.

## Actual results

GM onset F1 is measured separately against the whole-source upstream model and against the annotated instruments. A dash means no candidate was produced; it does not mean zero score.

| Case | Annotated / ordinary notes | Scope status | GM F1 vs annotation, before → candidate | GM F1 vs upstream, before → candidate |
|---|---:|---|---:|---:|
| URMP Jupiter | 146 / 143 | mixed-tuning-ratios | .588235 → — | .597222 → — |
| URMP Spring | 204 / 203 | candidate, 1 changed program | .889435 → .884521 | .980296 → .975369 |
| MusicNet 2382 | 455 / 414 | mixed-tuning-ratios | .292290 → — | .933495 → — |
| MusicNet 2416 | 295 / 284 | candidate, 7 changed programs | .708475 → .735751 | .961268 → .982394 |
| MusicNet 2628 | 408 / 407 | midi-pairing-ambiguity | .890798 → — | .985185 → — |

There are 1508 annotated events and 1451 ordinary predicted events (these are counts, not a recall measurement). Both produced candidates preserve all 487 note events on canonical 9600 Hz ticks, including multiplicity, pitch, duration, velocity and drum status. Both pass the upstream strict F1 thresholds but both fail independent nonregression and observed partition gates. Spring loses one correct annotation GM assignment; MusicNet 2416 has five improved, one worsened and one ambiguous annotation attribution. Spring's mutually unique matched subset is 180/204 annotated notes: erroneous merged pairs 433→522 and split pairs 442→522. For 2416 the subset is 246/295: merges 2497→2249, splits 1787→1809. Neither is complete partition coverage. Annotation velocity is unobserved; no invented velocity error is reported.

The refusal receipts for Jupiter/2382 have no source decision and retain mixed-tuning-ratios. The 2628 receipt has zero source decisions and midi-pairing-ambiguity; no candidate MIDI is present. These boundaries were intentionally retained, not disabled. The receipt does not prove a particular arithmetic root cause or a safe way to relabel overlapping same-pitch events. The ordinary Jupiter control is byte-identical to the ordinary result from scope inference. Baseline strict gate is false overall; all five cases remain in the summary. The synthetic parity result from 6c7b031e is still separately valid but does not supersede these failures.

## Performance (observed on this Linux runner)

| Case | Source seconds | Native wall seconds / peak RSS KiB | Upstream wall seconds / peak RSS KiB |
|---|---:|---:|---:|
| Jupiter | 62.663 | 1029.591 / 531924 | 235.009 / 2117492 |
| Spring | 35.035 | 619.568 / 520284 | 137.033 / 1834020 |
| 2382 | 27.980 | 467.276 / 467496 | 119.003 / 1771712 |
| 2416 | 27.934 | 430.070 / 463420 | 112.632 / 1763824 |
| 2628 | 28.085 | 448.136 / 463312 | 116.791 / 1784508 |
| Total / max | 181.696 | 2994.640 / 531924 | 720.468 / 2117492 |

RTF 16.482 vs 3.965. These are full processes including model load/diagnostics, different execution policies, not normalized CPU benchmarking. Peak process RSS is distinct from capture budget. Ordinary extra control is outside the five-case native total. No speedup, real-time inference, physical Windows, cooperative cancellation or production acceptance is established.

## Independent artifact readback

[Measurement artifact 17412823736](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50733848855/artifacts/17412823736): 340130 bytes; SHA-256 aaf1e7788a14d04da556a5a994dd19210ec4e01337f63cc4286160ca6b557a5d; 101 members, 2921282 uncompressed bytes. Checked ZIP CRC, relative paths, regular file/directory types and casefold uniqueness. The complete evaluation JSON is 393927 bytes, SHA-256 7ff4f0e872f26dee34916cd2b1210e67a4505edb76b97b81603783a6d6ce0c86. Actual [same-run host archive 17409815606](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50733848855/artifacts/17409815606) rehashed: 1221025 bytes, SHA-256 b4b03753be40976907f13a9795f611e6c083dc3f30c53caa0d8ba90db74f463b. Its executable (3061832 bytes) SHA-256 04f1929724c0c0230296518ff86fd8c689de30bfb1d88e71181ccb53de3683f3 matches the measurement, plan, host and workflow receipts and the earlier 6c7 Linux executable. All five per-case reports equal their aggregate records; all 56 distinct declared process/MIDI/reference file receipts were checked by size and SHA-256.

Independent mido reading with FIFO note pairing parsed all eight actual SMFs; fixed 4800 PPQ/500000 µs conductor, source end ticks and track routes checked. Recomputed 38 pitch/program metric sets using the existing 50 ms onset and max(50 ms, 20% annotated duration) offset tolerances; matched stored metrics including both candidate partitions. Checked both candidate lineage multisets against actual serialized baseline/candidate events and exact candidate hex against files. Confirmed three refused candidates have no MIDI and the Jupiter ordinary file equals baseline byte-for-byte. No new inference, no external audio/model files rehashed locally; weight and source hashes were verified during CI staging, and readback verified recorded bindings. No raw source audio, weights or original annotations copied into Git.

[Workspace matrix 50734241641](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50734241641) on the same source is SUCCESS: Linux debug/release each 2344 passed, 0 failed, 33 ignored; Windows each 2636 passed, 0 failed, 38 ignored. All 28 newly added offline contracts passed on both systems. Focused native job with pinned Python dependencies ran all 103 Python contracts, 195 recognition Rust tests per debug/release profile, and real CLI preflight. These are separate runs/overlapping test sets; ignored or skipped tests are not accepted. No new product Portable claim is made.

## Next development decision

Keep production behavior unchanged. Work on mixed tuning provenance and safe time-coordinate projection, and on label/partition quality without weakening refusal or nonregression predicates. The 2628 baseline pairing ambiguity needs a separately witnessed native writer/lineage diagnosis; do not change timing or grouping to manufacture a pass. Use the previously frozen five-case cohort for development only. Full §13.4 (minimum 30 annotated fragments including reserved independent final material, all classes, long/nonzero-start/boundary/interruption cases, both engines, listening, performance and actual device checks) remains OPEN. Full release/ordinary publisher remains UNCONFIGURED; existing personal/physical acceptance boundaries remain unchanged.
