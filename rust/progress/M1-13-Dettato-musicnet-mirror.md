# Dettato · revision-pinned MusicNet corpus and fixed policy aggregation

15.12.2026. Parent `ec955e8086ff59c5e1ad3cfc309ba6932ff6b2ec`. T18 open.

## Reason for this block

Previous URMP study reproduced the guard improvement on Jupiter and exact nonregression on Spring. Both known dataset overlap. Strict guard acceptance remains rejected. The alternative explicit four-row lane kernel was slower on every measured shape in two runs; no production adoption. See [real and performance evidence](M1-13-Dettato-distinct-refinement.md). Broaden the actual recordings instead of tuning on Jupiter.

## Acquire a separate MusicNet test corpus

Official MusicNet record [Zenodo 5120004](https://zenodo.org/records/5120004) describes freely licensed WAV/CSV recordings; official complete archive is large. Public research repository [HPNN test mirror](https://github.com/brontosaurusJH/HPNN-multipitch-estimation/tree/459f23609ce043ea9c5d53924823cda20123a9b0/Datasets/musicnet) includes test WAV/CSV pairs. GitHub Contents API inspected at exact revision 459f23609ce043ea9c5d53924823cda20123a9b0. Select fixed tracks 2382 (strings), 2416 (winds), 2628 (piano and violin), based only on annotation program coverage and bounded duration. Six pinned file sizes and Git blob SHA-1 values, total 67,587,004 bytes; no NPY, pickle, code, or other repository assets downloaded. Verify size and Git object hash, record SHA-256. Up to three independent download workers; inference serial in same runner for timing isolation. No default automatic downloads in application.

Existing MusicNet parser/planner/importer and source verifier reused: target first clean annotated 28s window for each track, exact 44.1 kHz sample clock, reject cut-through notes, convert PCM to existing PCM16 staging without resampling/normalization, preserve unknown velocity, verify source and staged PCM again. Original mirror bytes retained only in temporary job directory. Official full archive equivalence and Dettato training holdout not established; source provenance explicitly identifies third-party mirror, not official archive download. No recognition-based excerpt selection.

## Complete fixed-cohort report

Run unchanged baseline and five already implemented replay variants from shared predictions on three recordings, reuse original graph and upstream gates. Existing verified recording summary plus new aggregation of source/strict GM/upstream metrics per policy (micro and recording macro), exact event identity, MIDI equality, per-recording score and existing strict candidate status. Validate evaluation model/source IDs, matching corpus and policy receipts, counts and velocity semantics; no aggregate on incomplete measurement. Before/after check pinned source hashes and source proof; no new acceptance threshold, no selection or promotion. Report even when original baseline diagnostic rejects measured results; Actions failure remains visible. Output JSON receipts only, no audio/CSV/MIDI/weights uploaded.

## QA

Six offline tests cover pinned sizes, mocked transfer and real existing staging round-trip on generated WAV/CSV, tampering, URL/path checks, partial/malformed replay and weighted metrics. Existing Windows/Linux matrix includes them, no separate Windows job and no Rust core changes. New Linux real-corpus workflow reuses one model/venv for three cases; stage must pass before model downloads, original recording fetch and full inference not yet verified. Main/stable unchanged.
