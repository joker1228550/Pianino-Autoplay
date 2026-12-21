# Explicit lossless source-wide instrument scope — 21 December 2026

The real FIFO archives are already verified (414 + 407 exact intervals). The previous source-wide instrument decision refused MusicNet 2382 and 2628 before decoding because the ordinary writer cannot preserve their nested intervals.

- Add explicit `--dettato-native-instrument-scope-archive` mode. The baseline and candidate use the verified interval writer; the original scope mode still refuses ordinary FIFO ambiguity. Raw events, lineage, source clocks, owner coverage, decoder and model thresholds stay unchanged. Invalid drum or route-cap cases refuse.
- Independent canonical and mido readers accept repeated GM only on different routes in this mode, not by default. Baseline hash must equal the previous real archive and ordinary bytes must equal the historical baseline; candidate may change only program assignment. Same fixed two recordings, two fresh native passes, no repeated reference inference; exact historical upstream receipt reused. Existing strict/nonregression/partition gates unchanged.
- New nested-interval unit test preserves ordinary refusal, exact archived intervals and non-bijection/ambiguous-drum refusals. Separate quality job does not hide a measured failure.
- Implementation isolated pending CI. No claim of improved instrument accuracy, holdout, default change, physical playback, or release acceptance.

Preflight readback correction: use the historical `annotation_truth_sha256` binding (the actual recorded schema field), canonical JSON comparison, and pinned Python 3.12 environments in both readback jobs.
