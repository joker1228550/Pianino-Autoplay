# Dettato · historical MIDI completion and tuning on original MusicNet recordings

15.12.2026. Development-only work on `implementation/neon-studio-20261207`. T18 and stable gates remain unchanged.

## Completed historical original-weight readback

Exact source `c5b1384f31c9887af099d48688522869bfc74ebc`:
- [49560459016](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49560459016), Linux `152598438104`, Windows `152598438594`, independent comparator `152607832466`: all **SUCCESS**, original model weights used. The table-split historical LaneNet log reproduces the pinned historical MIDI on both hosts for the short smoke and real MusicNet 2628 controls. Both hosts produce the same candidate MIDI SHA-256 `6d3916024685452d3170a48fe376f29f480c4fa488096efa64f684304a1d9322` for the real 407-note recording; raw MIDI was not retained.
- Linux and Windows native baselines both reproduced independently. Native cross-OS MIDI remains different by a single release tick; candidate is cross-OS identical on this cohort. Linux candidate trace and pre-MIDI stitched fingerprints match Linux native exactly, while some candidate intermediate Windows/Linux trace hashes still diverge. This is bounded historical **MIDI identity**, not universal arithmetic or root-cause proof.
- **Crucial refusal:** `quality_nonregression_both=false` on the real 2628 cohort, from the unchanged strict source annotation metrics including offset MAE. Consequently `candidate_for_further_validation=false`, `root_cause_proven=false`, `heldout_confirmed=false`, `full_T18_accepted=false`, `promoted=false`, `release_accepted=false`. No thresholds or scores have been adjusted. The smoke control meets quality nonregression.
- [49560459068](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49560459068): all four integrated Linux/Windows/formatter/numeric-review jobs **SUCCESS** on the same source.

## New independent real-recording tuning coverage

- Reuse verified immutable 2382/2416/2628 MusicNet WAV excerpts and exact source/annotation proof; their mirror is explicitly **not** confirmed equivalent to official archives or an independent holdout.
- Test-only Rust estimator runs on three disjoint 8-second original windows of each recording, with both Native and Portable plans, immutable source/time receipts and repeat checks. Separate controls explicitly derive frequency shifts by `16000→15750` and `16000→16250` sample-rate conversion; these are *not* original recordings. Report source/mono/retuned PCM hashes, native/portable f64 decision bits and exact source clocks. No neural graphs, MIDI, queues, checkpoint persistence or main-engine tuning activation.
- One existing Windows/Linux comparison pair runs source checks, pinned model-free downloads and Rust measurement; one downstream cross-OS aggregate compares all 27 test windows (9 original + 18 derived), strict presence/source identity/geometry and fail-closed checks. Existing full Rust matrix and CI checks remain in place.
- New CLI+offline unit tests refuse cross-platform source discrepancies, missing controls, contradictions, invalid clocks, fake activation and weakened acceptance. **Real recording QA remains pending until the new exact Actions jobs return measured receipts.**

## Acceptance

Historical two-case MIDI reproduction: **CONFIRMED**; original-weight quality nonregression on 2628: **FAILED**. Global MIDI parity, full GM/holdout, long-form acceptance, AVX2 admission, signed supply, T18: **OPEN**. Active portable tuning and experimental historical arithmetic remain **OFF** in default engine. Stable releases and main remain unchanged.

## Exact measured three-recording tuning outcome · 6e7e56a

[Original-recording tuning 49565978698](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49565978698) **all three jobs SUCCESS**: native Rust model-free measurement on Ubuntu and Windows, plus independent Linux cross-platform reviewer. Exact current source commit `6e7e56af332891c5b5764a9230c27f5508c2ef61`; original corpus SHA `64001825123e2c84c56325b23f75c57c0eae6614062948715d089720b61907e7` and pinned source pair/PCM proof were revalidated on each host; all three original MusicNet recordings and their 455/295/408 annotations retained. The 7 local Python refusal tests and pinned test-only Native-plan reuse ran in both runner preflights. Previously discovered rustfmt-only digest-chain failure on `66b43f9` was corrected before expensive inference in `6e7e56a`, without changing any calculation or acceptance rule.

**Actual downstream receipt:** `recordings=3`, `original_windows=9`, `derived_controls=18`, `portable_all_exact=true` (exact candidate f64 tuning decision bits, retuned PCM and frames on **all 27** controls across both operating systems), `active_derived_controls=15` of 18, `candidate_for_further_validation=true`. This allows additional isolated investigation, **not** production inclusion. `actual_music_quality_verified=false`, `historical_midi_verified=false` for this tuning-only test, `heldout_confirmed=false`, `production_dispatch_changed=false`, `promoted=false`, `release_accepted=false`. The independent historical original-weight GM/offset quality refusal remains binding.

Full workspace development matrix [49565978785](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49565978785) and integrated Windows [49565978630](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49565978630) remained running at this exact journal readback, so milestone/full-stage QA is **OPEN** until inspected final results. Default engine, stable release, AVX2 dispatch and model weights unchanged.
