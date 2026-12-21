# Explicit lossless source-wide instrument scope — 21 December 2026

The real FIFO archives are already verified (414 + 407 exact intervals). The previous source-wide instrument decision refused MusicNet 2382 and 2628 before decoding because the ordinary writer cannot preserve their nested intervals.

- Add explicit `--dettato-native-instrument-scope-archive` mode. The baseline and candidate use the verified interval writer; the original scope mode still refuses ordinary FIFO ambiguity. Raw events, lineage, source clocks, owner coverage, decoder and model thresholds stay unchanged. Invalid drum or route-cap cases refuse.
- Independent canonical and mido readers accept repeated GM only on different routes in this mode, not by default. Baseline hash must equal the previous real archive and ordinary bytes must equal the historical baseline; candidate may change only program assignment. Same fixed two recordings, two fresh native passes, no repeated reference inference; exact historical upstream receipt reused. Existing strict/nonregression/partition gates unchanged.
- New nested-interval unit test preserves ordinary refusal, exact archived intervals and non-bijection/ambiguous-drum refusals. Separate quality job does not hide a measured failure.
- Implementation isolated pending CI. No claim of improved instrument accuracy, holdout, default change, physical playback, or release acceptance.

Preflight readback correction: use the historical `annotation_truth_sha256` binding (the actual recorded schema field), canonical JSON comparison, and pinned Python 3.12 environments in both readback jobs.

Initial CI [50802449018](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50802449018) and repeat [50802526325](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50802526325) failed before compilation at three formatter hunks in the new unit test; no inference. Exact pinned blob 0d8cf7be8bdb942b0d48b33b321a372431e51602 applied. No test assertions changed.

## Actual measured result and readback repair

[50802751326](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50802751326) measure SUCCESS: both fixed records produced candidates without FIFO refusal, 414/407 exact intervals and 24/1 relabelings; previous ordinary/archive hashes unchanged. Strict upstream scores pass, but annotation nonregression and partition gates fail for both. 2382 GM onset F1 vs truth .292290→.287687 (upstream .933495→.943168); 2628 truth .890798→.888344 (upstream .985185 unchanged). Candidate quality false, no promotion. Original independent readback job failed because sparse checkout excluded `instruments.rs`, not an observed numerical disagreement. Correct the sparse checkout in future runs and start a separate readback-only workflow on exact original commit `130ebe8da63b237e8141c4b10a718b65abf23487`, fixed artifact 17439253365 from run 50802751326; zero new model inference, preserve every raw file hash before/after and require both candidate bytes. Final independent readback pending.
