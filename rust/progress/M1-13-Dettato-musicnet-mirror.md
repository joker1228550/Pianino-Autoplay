# Dettato · revision-pinned MusicNet corpus and fixed policy aggregation

15.12.2026. Parent `ec955e8086ff59c5e1ad3cfc309ba6932ff6b2ec`. T18 open.

## Reason for this block

Previous URMP study reproduced the guard improvement on Jupiter and exact nonregression on Spring. Both known dataset overlap. Strict guard acceptance remains rejected. The alternative explicit four-row lane kernel was slower on every measured shape in two runs; no production adoption. See [real and performance evidence](M1-13-Dettato-distinct-refinement.md). Broaden the actual recordings instead of tuning on Jupiter.

## Acquire a separate MusicNet test corpus

Official MusicNet record [Zenodo 5120004](https://zenodo.org/records/5120004) describes freely licensed WAV/CSV recordings; official complete archive is large. Public research repository [HPNN test mirror](https://github.com/brontosaurusJH/HPNN-multipitch-estimation/tree/459f23609ce043ea9c5d53924823cda20123a9b0/Datasets/musicnet) includes test WAV/CSV pairs. GitHub Contents API inspected at exact revision 459f23609ce043ea9c5d53924823cda20123a9b0. Select fixed tracks 2382 (strings), 2416 (winds), 2628 (piano and violin), based only on annotation program coverage and bounded duration. Six pinned file sizes and Git blob SHA-1 values, total 67,586,984 bytes; no NPY, pickle, code, or other repository assets downloaded. Verify size and Git object hash, record SHA-256. Up to three independent download workers; inference serial in same runner for timing isolation. No default automatic downloads in application.

Existing MusicNet parser/planner/importer and source verifier reused: target first clean annotated 28s window for each track, exact 44.1 kHz sample clock, reject cut-through notes, convert PCM to existing PCM16 staging without resampling/normalization, preserve unknown velocity, verify source and staged PCM again. Original mirror bytes retained only in temporary job directory. Official full archive equivalence and Dettato training holdout not established; source provenance explicitly identifies third-party mirror, not official archive download. No recognition-based excerpt selection.

## Complete fixed-cohort report

Run unchanged baseline and five already implemented replay variants from shared predictions on three recordings, reuse original graph and upstream gates. Existing verified recording summary plus new aggregation of source/strict GM/upstream metrics per policy (micro and recording macro), exact event identity, MIDI equality, per-recording score and existing strict candidate status. Validate evaluation model/source IDs, matching corpus and policy receipts, counts and velocity semantics; no aggregate on incomplete measurement. Before/after check pinned source hashes and source proof; no new acceptance threshold, no selection or promotion. Report even when original baseline diagnostic rejects measured results; Actions failure remains visible. Output JSON receipts only, no audio/CSV/MIDI/weights uploaded.

## QA

Six offline tests cover pinned sizes, mocked transfer and real existing staging round-trip on generated WAV/CSV, tampering, URL/path checks, partial/malformed replay and weighted metrics. Existing Windows/Linux matrix includes them, no separate Windows job and no Rust core changes. New Linux real-corpus workflow reuses one model/venv for three cases; stage must pass before model downloads, original recording fetch and full inference not yet verified. Main/stable unchanged.

## Initial CI readback · exact 0be664f

[MusicNet 49506896850/job 152411235597](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49506896850/job/152411235597): offline suite SUCCESS (26 tests in command, 20 existing + 6 new), source decoding dependencies SUCCESS, actual six pinned WAV/CSV downloads, three clean windows, independent PCM/CSV verification and staged source proof SUCCESS. This is actual MusicNet test-mirror material, not generated audio. Archive equivalence and model holdout remain unverified. Original weights/build step at read: not completed; measured inference status not completed; final report not completed. No actual recognition metric claimed.

[Development 49506896553](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49506896553): combined 50-test Python command Ubuntu success, Windows success; formatter success. Whole-job statuses Ubuntu in_progress/open, Windows in_progress/open. Actual logs of running jobs not yet read. Main/stable unchanged.

Next: check real measured per-track results and full cohort summary, compare guard with fixed minimums without relaxing existing candidate gates, then address demonstrated classification errors. Performance: prior ExplicitFour rejected; new projection alternatives require an exact scalar oracle and replicated component gain before costly inference A/B.

## Completed real MusicNet inference · exact 0be664f

[49506896850/job 152411235597](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49506896850/job/152411235597) completed SUCCESS including original graph check, all three actual source recordings, unchanged baseline full-composition gate, re-verification of original WAV/CSV pairs and final report. Artifact 16862368959, upload SHA256 07d39cd8cf844e7d8eb8f852da86abe64e8a72efa457dcd9389c411bbebbe00e. [49506896553](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49506896553) full Ubuntu/Windows Debug, Release, Clippy, format SUCCESS (50 Python tests per OS).

| Track | Seconds | Annotated | Native predicted | Native pitch F1 | Native strict GM F1 | Original strict GM F1 | Full upstream GM parity |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2382 | 27.9800 | 455 | 414 | .363636 | .292290 | .304147 | .926239 |
| 2416 | 27.9336 | 295 | 284 | .870466 | .721934 | .735751 | .961268 |
| 2628 | 28.0845 | 408 | 407 | .895706 | .890798 | .882861 | .985185 |

Total 1158 truth notes, 1105 native predictions, 699 strict GM matches. Native strict GM micro F1 .617764, recording macro .635007; upstream .622675/.640920. Full upstream strict GM micro parity .956916. All five replay policies byte-identical to baseline on every MusicNet recording (15/15), event identity exact, no improved or worsened individual labels. All existing candidate gates false; no selection/promotion. This is parity with original software, not high accuracy on every real performance. Independent archive equivalence and training holdout remain unverified.

Track 2382 missed all 79 annotated GM41 viola notes (0 predictions) and has low pitch accuracy in both engines despite passing upstream parity. Do not tune min_notes again: the tested policies made no changes. Independent offline comparison of pinned CSV sample onsets and native pitch/onset receipts from raw logs reproduced exact official matches 158/455, 252/295, 365/408. Fixed diagnostic shift grid and affine drift grid (not official scoring): for 2382 whole-window -60 ms gives 283 matches, affine -120 ms/+3000 ppm gives 327; fit first half then evaluate fixed second-half cohort 134→193, fit second then test first 24→121. For 2416 full constant +5 ms gives 258 vs 252, but affine cross-half transfer regresses 128→81 and 124→110; for 2628 full best 370 vs365, held-half transforms regress 187→181 and 178→171. This supports investigating source/annotation timing or common model timing on 2382; does not establish that annotation or audio is wrong, and no source, MIDI or official metric has been shifted.
