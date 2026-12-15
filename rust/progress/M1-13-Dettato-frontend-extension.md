# Dettato · replicated cross-platform MIDI and extended branch study

15.12.2026. Parent `ac3f542cee50df2335adeee6b2e9cebe7e3266bb`. T18 OPEN.

## Actual completed original-weight results

Exact corrected d6350d6 [49531367558](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49531367558) all three jobs SUCCESS. Earlier 8267d21 [49531114632](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49531114632) independently reproduced the same decisions. Actual corrected artifacts Linux 16877485806, Windows 16877426205, aggregate 16875681903 downloaded/read (aggregate log also inspected). Original default full matrix [49531367489](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49531367489) all four jobs SUCCESS; integrated Windows [49531367470](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49531367470) SUCCESS. A/B tests ran all four pinned graphs. Native controls reproduced historical Linux and observed Windows hashes exactly. All-portable candidate: **identical final MIDI bytes and unrounded stitched identity/onsets/offsets across both OS on both controls**, 407 real notes. Short MIDI unchanged on all builds. Real candidate on both OS equals historical Windows hash `092a3413e1f08ea1c32d01883f609f9aa655ca7c8059b3f6a32f03d2cf56c4ec`, NOT historical Linux `6d3916024685452d3170a48fe376f29f480c4fa488096efa64f684304a1d9322`. Exactly one real note's offset differs from Linux native by 1 tick (0.1041667 ms), 0 ambiguous identity groups; no other event fields or routing changed. Windows native identical to candidate. Candidate gate therefore remains FAIL, despite cross-platform final MIDI success.

Annotated MusicNet 2628: 408 truth notes, 407 predicted; pitch onset F1 0.8957055215, offset F1 0.5791411043, strict GM onset F1 0.8907975460, strict GM offset F1 0.5766871166 unchanged. Pitch offset MAE Linux native 50.42502446 ms → candidate 50.42473907 ms; no per-program regression under existing strict metric. Synthetic short notes pitch/offset F1 1.0, strict GM F1 remains 0 (existing error). No claim of overall musical acceptance or heldout independence. Intermediate transcriber/Evidence/lineage/confidence fingerprints still differ across OS; only stitched result exact. On Linux native vs portable segment 1 Evidence and GrouperInput offsets differ, segment 2 offsets equal. This directs research to branch isolation instead of MIDI-rounding or a fixture-specific adjustment.

| OS/input | Native s | Portable s | Peak KiB native / portable |
| --- | ---: | ---: | ---: |
| Linux smoke | 33.323 | 34.448 | 277464 / 277528 |
| Linux 2628 | 257.461 | 260.935 | 462948 / 462824 |
| Windows smoke | 35.453 | 37.485 | 251456 / 251772 |
| Windows 2628 | 274.609 | 280.031 | 436752 / 436748 |

Research-only combined arithmetic overhead in this measurement ~1.35% Linux real, ~1.97% Windows real. These are matched native/candidate timings, not AVX2 measurements.

## New functional block

Feature-only explicit policy enum now selects the LaneNet and Grouper frontend independently: native, portable, lane-only, grouper-only. Consuming Engine path and original model/queue boundaries unchanged; no ambient switch, no checkpoint, no runtime/default package changes. Old V1 capability and ordinary two-case control remain supported; explicit V2 policy receipt and branch mapping/refusal test added.

Use one combined original-weight research job per OS. On 2628 run only lane-only and grouper-only; reuse exact completed d6350d6 native/portable artifacts as earlier diagnostic references, binding source proof and artifact hashes and marking old commit. Compare all pre-MIDI stages, chosen LaneNet upstream consistency, historical final hash, same-machine and cross-OS identity and quality. No old raw real notes retained; hybrid offset counts are not inferred from hashes. This cannot close a same-commit full A/B; any promising hybrid requires fresh matching controls later.

Additional preselected original MusicNet windows (2382 strings, 2416 winds; 455 and 295 truth notes), source/corpus SHA-256 and historical MIDI pins from existing evaluation, native vs combined-portable in the same new executable on each OS. Independent source and exact SMF parser, complete program metrics and offset multiset counts/ambiguity, same-run performance/memory and cross-OS traces. Unknown annotation velocity remains unknown. Previous 2628/control results reused, not repeated. Six actual inference processes per OS, shared model acquisition. Existing research workflow defaults to extension on push; manual control remains available. Format check is now a precondition before model downloads/inference, preventing an expensive run on a known formatting failure. No extra Windows runner for separate branches or recordings.

Five additional Python oracle tests and one feature-only policy test. Verify source geometry, actual proof/reference commit and file hashes, annotation identity, note counts, process memory scope, contradictory MIDI/offset claims. No tolerance or historical SHA change. All results are research-only; never enable automatic dispatch or claim T18 closure.

## Acceptance

New code/CI pending. Candidate's exact cross-platform output is a replicated positive result, but historical exactness still fails. Extended source corpus is not confirmed heldout. No fixture-specific correction, no numerical rebaseline, no changes to stable release, signed package or default math. Continue from measured hybrid and additional-recording results.

## In-cycle QA correction

Exact 08cd046 [49535863558](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49535863558) Linux combined 110 tests: one new fixture error, three existing skips. Windows combined step also failed at initial observation. The test's .401 s offset is 3849.6 ticks at 9600 Hz; the existing strict MIDI reader correctly rejects noncanonical events. Correct the generated test to exactly 3841/9600 s (one tick after .4), not the reader or gate. Formatter logged two layout hunks (engine.rs target bd2ae0c9d9d699a90666575db6e7fc07446b5c9e, frontend_research_main.rs target f7d56a247c7a5a58f8cb94384fd41b24a90acb03). New research [49535863305](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49535863305) both OS preflight stopped at formatting before any expensive inference or source/weight downloads, as intended. Move commit/compiler evidence before preflight to retain a useful failure artifact. Corrected source needs exact CI; no result or musical acceptance claimed.

## Corrected preflight readback

Exact 6bbb357 [49536104053](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49536104053) completed both combined Python steps successfully and exact formatter SUCCESS. Native regression and feature-only policy execution still active. Exact corrected [49536103998](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49536103998) new research job pair started, preflight active at observation. Earlier 08cd046 [49535863305](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49535863305) both preflights failed before source/model acquisition; both expensive inference steps skipped. No duplicate heavy extension measurement was run for the invalid fixture. Previous completed combined candidate remains cross-OS exact on both controls but one historical Linux release tick differs. Do not treat diagnostic workflow SUCCESS as historical gate acceptance or change old MIDI hashes. T18 OPEN.

## Actual extension readback

Exact 6bbb357 [49536103998](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49536103998) completed all three jobs SUCCESS; aggregate artifact 16880931783. Both added excerpts candidate/native identical historical MIDI on both OS (2382 414 predicted/455 truth, 2416 284/295); measured note/GM quality unchanged. Lane-only matches combined portable on 2628 both OS, including all six earlier intermediate trace batches on each host; grouper-only matches native. Lane-only cross-OS MIDI exact but historical Linux offset mismatch persists. This is branch isolation, not complete neural root cause. Full 6bbb357 [49536104053](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49536104053) all jobs PASS; 08cd046 integrated Windows [49535863320](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49535863320) SUCCESS. Continue active-retune and historical control work in [tuning plan journal](M1-13-Dettato-tuning-plan.md). T18 OPEN.
