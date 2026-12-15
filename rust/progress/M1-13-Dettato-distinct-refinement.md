# Dettato · selective refinement guard, diverse real validation and projection candidate

15.12.2026. Parent `8c1808ba0cead52c11f5fb99a660c145226001a7`. T18 open.

## Evidence and decision

See [completed real replay evidence](M1-13-Dettato-shared-replay.md). min1/8/16 all exact same MIDI, strict source GM F1 .892734 vs baseline .588235, full upstream .986111 vs .597222, no event loss, but three wrong-way labels and ambiguous changes. min24 worsens aggregate vs lower values. Same-scope upstream reproduces the original collapse. Do not choose a global threshold from one known training-overlap recording; no classifier weights changed.

## Selective evidence guard (diagnostic only)

Keep the ordinary minimum 30. At each refinement seed selection, retain a small group only if it has >=8 notes, top mean learned note mass >=.8, margin >=.4, and top class distinct from all selected seeds. If no normal large seed, use the previous largest-group fallback as anchor. Process candidates largest first, stable ID ties, max one protected group per additional top label. Preserve ordinary global merge, distance, refine arithmetic, absorption and classifier naming. Re-evaluate protection at each refinement iteration; does not force a label or forbid subsequent absorb. These uncalibrated cutoffs are a fixed experimental hypothesis, not a learned or calibrated probability and not tuned after new real results. Ordinary config/queue remains unchanged. Fifth shared-prediction replay slot min30 + explicit distinct-evidence-v1 policy; v2 receipt validation ensures it cannot be confused with ordinary min30. Existing min1/8/16/24 and strict gates retained. Tests cover weak mass, too-small group, same-class duplicates, fallback, distinct two-group integration, and ordinary unchanged. All five variants share expensive predictions.

## Diverse additional real control

Previous source only strings (Jupiter). Add bounded pinned HF catalogue selection of one non-string/mixed ensemble, prefer >=3 distinct supported GM labels, no duplicate instruments, max16 directory queries, short 16–65s PCM byte budget. Catalogue metadata, not scores, chooses first eligible item deterministically. Require published LFS SHA-256 for audio and exact Git blob SHA-1 for original text annotations, bounded transfer, same URMP importer and model graph checks. This is still third-party mirror and known URMP training overlap, not heldout. No invented second piece ID: actual metadata has to pass on runner. Current local DNS unavailable, public catalogue web request unavailable. Four offline selection/pin/budget tests. Existing real-source workflow runs Jupiter and diverse as parallel cases with isolated artifacts; manual scope mode remains Jupiter-only. Failure to acquire diverse source visible rather than silently substituting generated input.

## Projection candidate

Real lane measured pw1+pw2 83.28% of summed worker elapsed. Add test-only safe Rust explicit four-row / 16-output accumulator candidate. Same weights, order and exact FP arithmetic, no FMA, unsafe or dependency; no production dispatch. Compare scalar and existing wide including actual shapes 368x736/736x368, partial rows/output blocks, signed zero, overflow rejection and cancellation. Release microbenchmark 4 shapes, alternating five paired trials, median of eight repeated panel runs. Run within existing original-weight repair job, no separate Windows job. Only if a material component gain is measured proceed to production opt-in and whole-inference A/B; never claim actual speedup yet.

## QA and next action

Prior exact development, integrated Windows, durable queue and repair jobs confirmed. New combined OS matrix includes four extra Python tests plus native guard and packed kernel tests; same original-weight and real-source gates. New results pending. Main/stable/release unchanged.

## Initial exact QA and immediate correction

Exact 954ef7e [development 49501519684/job 152392900245](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49501519684/job/152392900245): raw logs confirm evaluator/corpus/queue self-tests PASS. Combined Python checks on Ubuntu/Windows SUCCESS (44 tests in command, including four additional catalogue tests). Formatter reported layout-only hunks in grouper_decode/tests, packed, and main; applied exact patch, verified target blobs a968e16a, a484365c, 5b773620. No arithmetic or policy changes. [Real 49501519774](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49501519774) both Jupiter and metadata-selected diverse jobs completed bounded offline tests and **actual pinned source acquisition/staging** successfully; independent model/build steps in progress at observation. The new piece ID/raw receipt, guard metrics and projection timings have not been read yet. Native/Windows matrix and real inference remain open. 
