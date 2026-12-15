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
