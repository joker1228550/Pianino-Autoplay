# Dettato · cross-platform MIDI drift and frontend localization

15.12.2026. Parent `c3d124adee016d920bce39421405725fcc684b96`. T18 OPEN.

## Actual completed evidence

[49520125345](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49520125345) exact fe20724: all development jobs SUCCESS, Windows/Linux Debug/Release, Clippy, format, actual portable CLI and combined Python suite. [49520125298](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49520125298) original-weight specialized queue still active at read; portable source/queue, dual inventory and cross-target refusal already PASS. Do not close specialized execution prematurely.

[49518089208/job 152449972985](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49518089208/job/152449972985) exact 5c026ee completed FAILURE only at historical real MIDI gate. Downloaded and inspected actual artifact 16869296347, compared with completed Linux artifact 16867430862 (52c7ecd). Entire pinned MusicNet mirror/source-proof JSON identical, historical corpus SHA unchanged. Within Windows both binaries produced the same actual MIDI, graph configuration, segment and stitch receipts, and synthetic short trace. Across Windows/Linux:

| Input | Windows generic / AVX2 s | Speedup | Windows peak KiB generic / AVX2 | Historical MIDI |
| --- | ---: | ---: | ---: | --- |
| pitched-smoke | 37.282 / 24.968 | 1.493 | 251172 / 251388 | exact |
| MusicNet 2628 | 288.453 / 193.172 | 1.493 | 436584 / 436812 | FAIL, both Windows builds identical to each other |

Real Linux historical MIDI `6d3916024685452d3170a48fe376f29f480c4fa488096efa64f684304a1d9322`, both Windows builds `092a3413e1f08ea1c32d01883f609f9aa655ca7c8059b3f6a32f03d2cf56c4ec`. Same 407 notes, two segments, same counts and stitch; only tuning_cents differs in segment receipts (7.153746987992186 vs 7.153746837336456; 7.47651300807113 vs 7.4765130429070865). Both below retuning threshold of 10 cents, so these observed differences alone do not explain MIDI. Short trace differs across OS even with same MIDI. Long pre-MIDI trace and individual real notes were not retained. Root cause not yet proven; do not attribute this to AVX2 or accept cross-platform parity.

Found a separate concrete evidence defect: Windows workflow wrote rustc -Vv from repository root, reporting runner default 1.100.1. Build working directory rust has pinned 1.88.0 (actual job log shows installation); Linux identity 1.88.0. Not evidence of a compiler mismatch in built executables. Correct receipt location and explicitly record active toolchain and compiler before compilation.

## New diagnostic block

- Native explicit `--dettato-frontend-proof INPUT.wav [MODELS]`: bounded 0.1–32 s, exact source contexts, existing PCM digest chain and native resampling/tuning/frontend components; hashes decoded PCM, 16 kHz PCM, tuning bits, retuned PCM, LaneNet log/extended power and grouper PCEN/log/extended power. Optional exact pinned LaneNet config read without loading model weights. This is unpadded context research, not a full production neural trace. No source edits, model inference, MIDI or files.
- Python strict source/context/shape/tuning validation and first-different-stage comparison; canonical exact MIDI tick multiset fingerprints, field-omitted and marginal hashes and routing hash (no individual notes retained). Explicitly separate same-machine exactness from strict historical MIDI gate. Existing host A/B now retains these fingerprints and real frontend proofs using already-staged source and already-verified config on both builds, after measured inference, even when historical parity fails; additional frontend failure cannot pass the gate.
- Historical report comparator reuses exact source proof and recorded Linux/Windows receipts without inference. Five generated diagnostic tests and actual synthetic release CLI repeatability on both OS in existing development matrix. No separate Windows runner; existing original-weight Windows and Linux A/B are the only real neural runs, now with additional evidence. Old run is not cancelled. No recognition arithmetic, thresholds, release or automatic dispatch changes.

## Acceptance

Actual Windows same-machine acceleration observed, historical cross-OS gate FAIL. New diagnostic code and additional evidence pending exact CI. If frontend divergence appears, use first differing boundary to construct a bounded component oracle; if frontend matches, continue to neural/stitch/writer stage isolation. Preserve original gate, T18 OPEN.

## Immediate QA and historical-review hardening

Exact de0b7da [49523044614](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49523044614): combined Python suite PASS on both OS; formatter reported only two layout changes in frontend_proof.rs and main.rs. Apply exact formatter patch, expected target blobs 2e3da72d495530d2867ed539c1c8b9215ea43c4c and e90de7f404f5ec08bb800a9f7cda6865e6418f96. Actual native proof/Clippy pending. Tighten historical review: fixed case/source mapping, source-proof binding to exact real interval, recompute gate checks from each pair, two more refusal/diagnostic tests. Integrate actual prior artifact readback into existing short offline real-review workflow, no inference, no additional Windows job. Source proofs and commit IDs pinned. This diagnostic must report historical failure, not erase it.

Prior fe20724 [49520125298/job 152457105307](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49520125298/job/152457105307): **actual specialized checkpoint route interruption/resume/export step SUCCESS**, after verified portable queue/dual inventory/cross-target refusal. Whole-host A/B still active; raw completed logs and final workflow remain pending. This is step-level success, not release acceptance. New instrumented Windows and Linux A/B launched at de0b7da; retain exact results before any automatic dispatch decision.

## Exact historical offline audit · completed

[49523386694/job 152468504311](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49523386694/job/152468504311) exact 684b6f1 SUCCESS, 16 offline unit tests and actual old Linux/Windows artifact comparison. Output artifact 16870620646. Raw M1_CROSS_PLATFORM_REVIEW reverified complete identical MusicNet source proof; real case status/stitch identical, same-machine MIDI exact on both OS, historical/cross-OS MIDI FAIL on Windows; only tuning_cents differs in segment receipts. Short case historical MIDI exact on both, pre-MIDI trace differs across OS. No old individual-note or frontend data, both projections null. Root cause remains unproven, no promotion. Existing policy/clock offline diagnostics also completed.

Formatter target blob identities verified after correction: 2e3da72d495530d2867ed539c1c8b9215ea43c4c and e90de7f404f5ec08bb800a9f7cda6865e6418f96. Exact corrected [49523386567](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49523386567) formatter and combined Python both OS SUCCESS; native build and new real/synthetic boundary proof still in progress at observation. Original de0b7da Debug unit/integration/doc steps both OS SUCCESS. Original-weight instrumented runs [Windows 49523044723](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49523044723), [Linux 49523044633](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49523044633) started. Preserve exact historical gate and collect first differing stage and note-projection receipts before altering arithmetic; T18 OPEN.
