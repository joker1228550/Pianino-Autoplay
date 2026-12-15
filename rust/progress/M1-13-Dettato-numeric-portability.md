# Dettato · fixed-input numeric portability and specialized queue confirmation

15.12.2026. Parent `2c58b6e620287629c8f07c73802303d99f99e405`. T18 OPEN.

## Completed evidence

Exact 684b6f1 [49523386567](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49523386567): full Windows/Linux development matrix and formatter SUCCESS, including actual synthetic frontend release proof on both OS. Previous de0b7da both native jobs SUCCESS; its format-only failure already corrected.

Downloaded actual de0b7da synthetic artifacts 16870066594 (Linux) and 16871325352 (Windows). The two generated WAV SHA-256 and decoded/resampled PCM digests match exactly for both rates and all three contexts. First differing field is tuning_bits in all three contexts; active retuning then changes retuned PCM, HCQT log/power, and grouper fingerprints. The 44.1 kHz input's original conversion to 16 kHz is exact. This identifies a reproducible numerical boundary independently of weights; it does not prove which primitive causes it, nor explain real MusicNet's drift when retuning is inactive. Fixed-input controls must separate tuning from downstream operations.

[49520125298/job 152457105307](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49520125298/job/152457105307) exact fe20724 final logs and artifact 16870218563: actual AVX2 worker executed, forced interruption, restoration of one segment and computation of one segment, four notes, exact historical synthetic MIDI, same synthetic seam, separate CPU-specific checkpoint hashes, both route checks and reverse-target refusal PASS. The workflow remains FAILURE at historical real MIDI gate. Repeated Windows performance on this runner:

| Input | Portable s | AVX2 s | Speedup | Peak working set KiB portable / AVX2 |
|---|---:|---:|---:|---:|
| pitched-smoke | 45.141 | 24.516 | 1.841 | 251816 / 251024 |
| MusicNet 2628 | 350.265 | 193.656 | 1.809 | 436868 / 436880 |

Same-machine exact MIDI, configurations, segments and stitch; historical real Windows MIDI still differs. No auto-dispatch.

## New combined numeric diagnosis

- Test-only native control uses actual FFT plan/window/transform, tuning estimator, fixed-ratio resampling, HCQT long and short bands, and grouper frontend. Separately runs actual PCEN and standardisation on identical independently generated log tensor, isolating these operations from any earlier divergent audio.
- Standalone rational input controls fingerprint platform math sin_cos, log2, powf, atan2, hypot, ln/exp/powf32, harmonic powi and PCEN tail. Bounded ordered magnitude and integer-power alternatives are measured only; no production arithmetic changed and no approximation is accepted as exact.
- Strict collector requires every component exactly once and exact commit/source identity. Existing Windows/Linux development matrix runs these controls together with existing tests. Short downstream Linux review compares the same-run artifacts and existing synthetic proofs; no second Windows runner, audio/model downloads or neural inference.
- Acceptance registry T18 updated to reflect completed actual real recording diagnostics and queue evidence, but retains historical MIDI, full GM, 30-minute and complete user-flow gates OPEN. Existing release/dispatch unchanged.

## New QA

Code staged via GitHub connector; local environment has no Rust compiler or accessible Git remote. New exact development, component and aggregate comparison pending. Use measured first differing stage on fixed inputs, then consider a bounded numerical correction only if it preserves historical musical outputs and quality; do not promote candidate math based on this test alone.
