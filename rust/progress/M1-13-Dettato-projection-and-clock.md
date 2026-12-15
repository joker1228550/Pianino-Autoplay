# Dettato · projection lab and offline real-corpus quality diagnosis

15.12.2026. Parent `4d6df39e02a8886439ffd5f50765b04f9bf22ddc`. T18 OPEN.

## Decisions from real evidence

See [MusicNet completion](M1-13-Dettato-musicnet-mirror.md): three measured real cases, all five policies byte-identical, no guard promotion. Jupiter improvement still rejected under strict candidate gate; Spring unchanged. One MusicNet string trio has low pitch F1 in both engines and viola absent; raw-log CSV comparison suggests systematic time offset/drift. The original score remains unchanged. Next investigate actual audio against source annotation and model attacks; don't relabel evidence to inflate accuracy.

Prior explicit four-row kernel was exact but slower. Reuse the actual production packing/Wide source in a standalone Rust research executable, not a production module. Two interleaved-input candidates (2 or 4 rows): transpose input rows once per panel, reuse across output blocks, preserve bias, per-channel FP32 order and ordinary tail/partial-output fallback. No unsafe/FMA/extra dependency. Check 11 shapes against existing Wide and independent scalar oracle, signed zero, overflow, malformed shapes and cancellation. Bounded 128-row panels, scratch capacity reported. Existing Windows/Linux matrix runs paired medians on four representative shapes, all six orderings, two repetitions per build. Generic compiler and optionally AVX2/no-FMA specialization compiled separately with pinned rustc; generic binary checks hardware before executing specialization. Exact binary float output compared across builds. Not a shipped target or runtime dispatch. No claim of acceleration until actual measured results.

## Offline quality tools

Add fixed-cohort policy audit: validate count/GM coverage, independent strict annotation/upstream metrics, transitions and existing candidate gate consistency; expose individual instrument regressions, false drums, historical exact MIDI comparison for the five actual sources, mixed-build marker. No automatic selection. Add clock diagnostic on pinned CSV and existing native onset receipts: preserve original one-to-one onset predicate; constant shift and affine drift fixed grids, cross-half transfer using fixed event cohorts. Re-download only CSV, verify old source proof, explicitly do not claim fresh WAV check. Report timing hypotheses, not a corrected quality score.

New lightweight review job uses exact prior URMP/MusicNet artifacts (no model download/inference); verifies prior commit IDs and runs real policy and clock tools. Artifact download pinned action, read-only Actions permission, outputs aggregate JSON only. Prior artifacts have finite retention; expired/missing input must fail, not reconstruct fake results. Nine Python unit tests (five policy, four timing) plus projection receipt self-test in combined OS matrix. The research binary is outside production. No Rust core change, no new original-weight inference triggered by this patch. New QA pending.

## Previous exact QA

[49506896553](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49506896553) full Windows/Linux/format PASS; real MusicNet diagnostic PASS. Prior global probe [49501519582/job 152392900540](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49501519582/job/152392900540) measured three synthetic cases, full GM gate FAIL: three-segments .428571→.142857 after global bypass; two distinct timbre controls unchanged, no promotion. Do not repeat that expensive hypothesis. Main/stable/release unchanged.
