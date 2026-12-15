# M1.176–M1.181 · Dettato: подтверждённая кластеризация и путь реальной приёмки

## M1.176 — фактические измерения матрицы расстояний

Оба original-weight cluster jobs SUCCESS:
- [49421786409 / 152123818419](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421786409/job/152123818419)
- [49421937023 / 152124339261](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421937023/job/152124339261)

128 coordinates, four workers, medians of three paired release trials, exact matrix bits. These are measurements of distance preparation, not full linkage or end-to-end inference.

| Rows | Run 1 serial/parallel µs | Speedup | Run 2 serial/parallel µs | Speedup |
| ---: | ---: | ---: | ---: | ---: |
| 512 | 13137 / 4128 | 3.18x | 10292 / 3602 | 2.86x |
| 1024 | 52651 / 15900 | 3.31x | 41102 / 17467 | 2.35x |
| 2048 | 210551 / 63453 | 3.32x | 164567 / 56933 | 2.89x |

All four original-weight smoke/sample process pairs exact MIDI/trace/stitch and pinned SHA. Sparse music did not exercise multiple workers: matrix fill 0/0 or 27/27 and 36/36 µs; whole recognition timing essentially unchanged. Promote only the measured matrix preparation policy with conservative threshold >=512 rows, cap 1–4 workers, no parallel reductions or change to linkage ties. Serial fallback CLUSTER_PARALLEL=0. New dispatch unit boundary checks and reversed A/B against fallback.

## M1.177 — профиль памяти и классификация

Profile-stream [152120390819](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49420800779/job/152120390819), [152120865043](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49420939116/job/152120865043): both SUCCESS, 4/4 exact pairs. Cache speedup 1.44756/1.49689 and 1.36199/1.45133. RSS saved -248/+200 and -300/+168 KiB. Whole-process wall speedup 0.99579/0.99831 and 1.00318/1.00863. Keep exact streamed cache and fallback; component improvement is reproducible, process-wide RAM/speed improvement is not.

Min-notes-only [49419407751 / 152115536958](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419407751/job/152115536958) measured all three compositions but full GM gate FAIL. All note multisets unchanged, no relabels. Positive single-source still split into 3 GM groups; disjoint/dual controls remain one group with 9/36 merged pairs. Do not promote min_notes=1. Global bypass results still pending at read; no new blind threshold change.

## M1.178–M1.180 — independent annotation pipeline

Source candidate: University of Rochester Multi-Modal Music Performance (URMP), 44 pieces assembled from individually recorded human performances, original note-level annotations per track. Official project https://labsites.rochester.edu/air/projects/URMP.html and documentation https://labsites.rochester.edu/air/projects/URMP/URMP_doc.pdf (sections 4.1–4.3). Official sample ZIP link could not be accessed via the web retrieval tool; no audio was acquired and no registration/download terms were bypassed.

New **local-only** importer in dettato_corpus.py:
```sh
python -B rust/baseline/tools/dettato_corpus.py import-urmp --piece /local/URMP/01_Jupiter_vn_vc --work /local/pianino-urmp-01
python -B rust/baseline/tools/dettato_corpus.py prepare --long --models /local/verified-models --manifest /local/pianino-urmp-01/corpus.json --work /local/urmp-evaluation
python -B rust/baseline/tools/dettato_eval.py graph --work /local/urmp-evaluation --host /local/pianino-recognize
python -B rust/baseline/tools/dettato_eval.py evaluate-long --compare-instruments --work /local/urmp-evaluation --host /local/pianino-recognize --source /local/pinned-upstream
```
Requires Python with PCM WAV support, locally obtained authorized source, and existing pinned native host/models/upstream environment. No auto-download, no upload. Example directories are placeholders, not actual obtained files.

- Validate exact URMP filenames and original 48 kHz mono PCM24 mix, 16–128 seconds, 2–5 distinct mapped GM programs. Same-program physical sources and unspecified saxophone subtype excluded instead of guessing. Notes use original onset / Hz / duration; convert frequency to nearest MIDI pitch. Clock unchanged.
- PCM16 conversion retains signed high 16 bits of each 24-bit sample, no normalization or resampling. Source mixture and annotation SHA receipts and derived WAV SHA; verify all inputs remain unchanged. Unknown velocity uses placeholder 64 only for schema; source annotation velocity error is explicitly null, not a measured velocity.
- New report compares native and upstream independently against source truth, per-program attack/release F1, ordered onset GM confusion, strict unique-pair partition and coverage. Does not treat upstream agreement as instrument accuracy or same-GM track identity. Existing full parity gate unchanged; no automatic real-recording/release acceptance.
- Offline fixtures validate format, note conversion, clock, signed PCM extremes, hash receipts, missing/invalid/out-of-order annotations and unknown velocity reporting. Generated test WAV is only an importer fixture, not human recording evidence.

## M1.181 — quality

| Gate | State at read |
| --- | --- |
| Exact 62f351bf [49421937111](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421937111) | PASS format, Linux/Windows Debug/Release/clippy |
| Exact 62f351bf integrated Windows [49421937013](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421937013) | PASS |
| Source-equivalent b21e1e1 durable queue [49421786333](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49421786333) | PASS |
| Previous 1800s structural orchestration test | PASS in native dev suite |
| Cluster replicated performance and short parity | PASS, bounded policy selected |
| Profile-stream component and exactness | PASS |
| Small-group only hypothesis | REJECT |
| Global probe | PENDING |
| New dispatch/importer/quality report exact QA | PENDING |
| Independently annotated actual recording inference | OPEN |
| T18/release | OPEN |

All evidence above comes from actual completed GitHub jobs or inspected public documentation, not a claim of local Rust execution. Stable/main unchanged.

**M1.181 · Offline QA readback.** Exact 083c6d7 [49425036711/job/152135053145](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036711/job/152135053145) SUCCESS: rustfmt, evaluator self-test, local corpus self-test (URMP-format generated fixture: 2 instrument groups, 4 annotated notes; not real performance), queue harness self-test. No formatter correction needed. Native Windows/Linux, original-weight [cluster 49425036774](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036774), integrated [Windows 49425036718](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036718) and [queue 49425036730](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036730) active at observation. Full real T18 unchanged.

Follow-up: exact 083c6d7 [49425036711](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036711) all dev gates SUCCESS; integrated Windows [49425036718](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036718), durable queue [49425036730](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036730), promoted cluster policy [49425036774](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036774) SUCCESS. Important source qualification: pinned Dettato README states URMP solo recordings were used for training, so URMP is not independent dataset holdout; MusicNet exposure unverified. No actual real recordings imported. [M1.182–187](M1-13-Dettato-M1.182-187.md).
