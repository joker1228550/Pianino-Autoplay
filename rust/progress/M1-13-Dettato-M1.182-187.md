# M1.182–M1.187 · Dettato: Repairer, naming и независимая разметка

## M1.182 — принятые предыдущие проверки

Exact 083c6d7363d46d8f4989884184f86feb9de87c1b:
- [Development 49425036711](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036711) — format, offline evaluator/importer/queue harness, Linux and Windows Debug/Release/clippy SUCCESS.
- [Integrated Windows 49425036718](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036718) — SUCCESS.
- [Original-weight durable queue 49425036730](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036730) — SUCCESS.
- [Original-weight cluster 49425036774](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49425036774) — SUCCESS: promoted bounded policy and serial fallback exact on both pinned short inputs. Third independent matrix preparation benchmark (four workers, 128 dimensions):

| Rows | Serial µs | Parallel µs | Speedup |
| ---: | ---: | ---: | ---: |
| 512 | 5800 | 2158 | 2.69x |
| 1024 | 23244 | 8707 | 2.67x |
| 2048 | 92806 | 34896 | 2.66x |

No inference-wide acceleration claim from short sparse cases. Prior confirmed grid lifetime ~54 MiB RSS reduction preserved.

## M1.183–184 — global bypass rejected; naming isolated

Both [global-probe 152120865437](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49420939116/job/152120865437) and [152120391142](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49420800779/job/152120391142) complete: all three cases measured, same exact output hashes and quality metrics, unchanged baseline full GM gate FAIL.

| Material | Baseline → bypass upstream GM onset F1 | Baseline → bypass merged pairs | Baseline → bypass split pairs |
| --- | ---: | ---: | ---: |
| three-segments (one source) | .42857 → .14286 | 0 → 0 | 15 → 17 |
| disjoint-timbres | 1 → 1 | 9 → 9 | 0 → 0 |
| dual-timbres | 1 → 1 | 36 → 36 | 0 → 0 |

All bypass cases preserve note-event identity. In disjoint first context and dual both contexts, chain/global/refine/absorb remain 2/2/2/2 with bypass, but GM naming still yields one group. Thus disabling global merge is not a solution. Min-notes only [152116062827](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419556831/job/152116062827) also measured 3/3, exact unchanged MIDI, no partition gain and full gate FAIL. Neither hypothesis promoted.

New pre-merge-v1 instrument naming receipt within explicit observation path: note count, chosen program, argmax selection and expected-credit selection using the same original learned log posterior. Ordinary decode unchanged; study output uses the identical chosen selection. Validator checks coverage of rows, group count and actual coalescing. Next original-weight global probe uses the same fixtures, now records this evidence; distinguishes collapse due to shared posterior label from family-credit selection. Counts are not physical source identity. No threshold changes, no arbitrary forced relabeling.

## M1.185 — bounded parallel Repairer

Opt-in PIANINO_DETTATO_REPAIR_PARALLEL=1:
- Query/key/value projections remain serial and immutable for attention; only independent query rows use exclusive slices via existing parallel::blocks. The dot products, softmax order, value sum, output projection, residual remain identical for each row.
- Feed-forward rows are independent after attention barrier. Each worker owns bounded temporary buffers. No nested worker pools or parallel arithmetic reductions. Actual dispatch workers (1–4) logged per attention/FF phase; small operations remain serial.
- Unit comparisons of forced worker combinations, boundary sizes, signed zero, invalid shapes and cancellation. Release microbenchmark: 128/256/512 tokens, actual architecture width 192, heads 6, FF hidden 576, deterministic synthetic weights, three alternating trials and exact bits. It measures one block, not full inference.
- Original weights smoke and sampled A/B isolates the switch, checks pinned MIDI, trace/stitch, per-phase workload, actual workers, wall and peak RSS. Serial remains default until measurement and replication.

## M1.186 — local MusicNet source path

Official source: https://zenodo.org/records/5120004 (330 classical recordings, aligned note annotation, official PCM WAV/CSV train/test archive, 11.1 GB). Original CSV header and sample clock checked against public examples. No download or redistribution of the archive attempted in this block. Use a locally acquired authorized original test pair.

```sh
python -B rust/baseline/tools/dettato_corpus.py import-musicnet --piece /local/musicnet --track 1819 --first-frame 0 --last-frame <clean-end-sample> --work /local/musicnet-case
python -B rust/baseline/tools/dettato_corpus.py prepare --long --models /local/verified-models --manifest /local/musicnet-case/corpus.json --work /local/musicnet-eval
python -B rust/baseline/tools/dettato_eval.py graph --work /local/musicnet-eval --host /local/pianino-recognize
python -B rust/baseline/tools/dettato_eval.py evaluate-long --compare-instruments --work /local/musicnet-eval --host /local/pianino-recognize --source /local/pinned-upstream
```

Track and paths above are examples; choose verified clean sample boundaries (16–128 seconds, at least two distinct annotated GM programs). Import accepts 44.1 kHz mono/stereo PCM or float WAV through existing soundfile/numpy dependencies. It rejects clipped note spans, changes no sample rate or gain, converts PCM/float deterministically to PCM16, validates full source/label hashes. GM values 1–128 map to MIDI 0–127. Unknown velocity is schema placeholder only; score reports exclude it. Offline fixture is generated, not a real recording. Model exposure provenance explicit: URMP dataset overlap known (pinned upstream README), MusicNet exposure unverified. Neither is automatically claimed heldout. Strict source metrics preserve original GM program values; report unsupported labels against the 73-program native vocabulary rather than silently remap.

## M1.187 — current QA state

| Gate | State |
| --- | --- |
| 083c6d7 all dev, integrated Windows, durable queue | PASS |
| Promoted cluster original-weight exact regression | PASS |
| Global bypass and min-notes hypothesis | REJECT, replicated |
| New repair parallel implementation and naming receipts | PENDING |
| MusicNet offline fixture/importer | PENDING |
| New original-weight repair/global diagnostics and combined Windows gates | PENDING |
| Actual independently annotated real music inference | OPEN |
| T18/release | OPEN |

The source implementation prepared in the preceding block is published with this journal. No new performance claim, local Rust execution, real corpus result or T18 acceptance. Stable/main unchanged.

**M1.187 · QA readback and exact formatting correction.** 4565539 [49429207809/job/152149611956](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429207809/job/152149611956) emitted evaluator, local corpus and queue self-test PASS; URMP generated fixture imported 4 notes, MusicNet generated PCM/CSV fixture imported 2 notes in a 17s excerpt. No original recording acquired. Rustfmt failed on layout only in grouper_decode, repair_model and repair_model/tests; applied exact logged hunks and verified target blob hashes bd900d9b / 89572f71 / b47c0133. New native tests and original-weight repair/global-probe and Windows acceptance remain open.

Follow-up: exact d0abaea6 [49429379479](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429379479) all development checks PASS, integrated [49429379663](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429379663) PASS; source-equivalent 4565539 queue [49429207845](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49429207845) PASS. Both repair-parallel original-weight jobs PASS (4/4 exact pairs, replicated block-level acceleration); both global-probe jobs measured 3/3 and FAIL unchanged full GM gate. All preserved control groups choose program 80 for both expected credit and raw argmax. See [M1.188–193](M1-13-Dettato-M1.188-193.md).
