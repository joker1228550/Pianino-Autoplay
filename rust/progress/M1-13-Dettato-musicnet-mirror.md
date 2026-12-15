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
