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

## Immediate CI readback

[49525353262](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49525353262) exact 7b868c3: both combined Python steps SUCCESS, including four new numeric audit tests. Formatter reported one import-only change in numeric_proof.rs; apply exact target blob 3257c9026c21e495ba4e6dd289d829c51c53e389, no logic changes. Native numeric component execution and same-commit aggregate review not yet complete. No release acceptance.

Previous instrumented Linux original-weight [49523044633/job 152467320513](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49523044633/job/152467320513) completed SUCCESS, artifact 16870836687 downloaded and inspected. Both binaries produced exact historical MIDI on pitched-smoke (2 notes) and MusicNet 2628 (407 notes, two segments), exact configuration/segment/stitch and short trace, and identical real unpadded frontend proof. Times 33.288→21.691 s and 257.714→168.219 s (1.535x and 1.532x); peak RSS 277940/277988 and 463568/463456 KiB. Previous Windows artifact 16870218563 independently confirms both Windows builds still produce the same nonhistorical real MIDI 092a3413e1f08ea1c32d01883f609f9aa655ca7c8059b3f6a32f03d2cf56c4ec, while Linux matches 6d3916024685452d3170a48fe376f29f480c4fa488096efa64f684304a1d9322. The new instrumented Windows A/B remains pending. No historical gate relaxation or automatic activation.

## Replicated fixed-input readback and deeper component replay

**Dettato · tuning / PCEN stage isolation.** Exact 32afe4e [49525604805](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49525604805) all four jobs SUCCESS (Windows/Linux Rust, format, aggregate). Independent repeat confirms 14/27 components exact; 13 differ, including tuning, HCQT log and PCEN. Fixed HCQT power, short bands, resampling and standardisation exact. Ordered hypot alternative cross-OS exact but changes Linux output; rejected for promotion. Add bounded test-only tuning plan/spectrum/salience/peaks/circular reduction and 240-frame PCEN replay with bit-exact same-host native output assertion, versioned receipts and ordered stage differences. Preserve V1 historical comparisons; reject mixed versions and changed input. Reuse existing OS matrix, no weights/inference rerun; new CI pending. No production math, dispatch or release changes. [Journal](rust/progress/M1-13-Dettato-numeric-portability.md). T18 OPEN.

The aggregate log for [49525353262/job 152479244912](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49525353262/job/152479244912) and the corrected 32afe4e aggregate both report the same lists. Different: FFT roots and first complex frame (first f32 magnitude exact), tuning, HCQT and grouper log, fixed PCEN, sin_cos, atan2, hypot, log2, f32 ln and both powf. Same: source PCM, both windows, fixed-ratio resample, HCQT power and short bands, fixed log input, standardisation, exp32, harmonic powi and ordered candidate, PCEN tail and ordered hypot candidate. Three synthetic contexts first diverge at tuning; root cause and historical real MIDI still open.

V2 adds nine tuning intermediates and six PCEN rows, including the fixed input and a >200-frame recurrence. The replay must match the actual local estimator/PCEN exactly before emitting receipts. Stage order localizes differences, not causality: plan and frame branches can diverge independently. No changes to production estimator, frontend, optimizer dispatch or musical thresholds. Two new Python contract tests (legacy/mixed version, ordered stage and fixed input). The existing release-only lab and native dev matrix exercise the code; results not yet confirmed for this new commit. No new model acquisition or expensive inference requested. Next: read actual stage receipts, investigate isolated differences with a numerical candidate only after validating historical MIDI, GM and source clock. M0/M1/T18 remain open.

## V2 immediate CI readback

**df7c913 · Immediate QA.** Both Windows/Linux combined Python steps and offline checks SUCCESS in [49527020296](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49527020296). The formatter failed on two layout hunks in numeric_proof.rs; exact logged patch applied, target blob 0d223afbd239cc20962487982a367c55ef184570 checked before advancing ref. Native V2 component replay, aggregate and integrated Windows pending. T18 OPEN.

## Corrected commit and Windows regression readback

**142ff02 · Readback.** Corrected exact [49527157981](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49527157981): format SUCCESS, combined Python SUCCESS on both OS. Native Debug/Release, V2 numeric stage receipt and aggregate still pending at observation. Previous exact 32afe4e integrated [Windows 49525604765](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49525604765) completed SUCCESS: 265 client frames, 13 HUD frames, 133 clean exits, 128 stock scores, packaging of the tested internal binary. Real original-weight Windows 49523044723 still pending after both portable and specialized queue interruption/resume checks passed; no new historical MIDI result. Next: read V2 stage chains, use earliest differing boundary for isolated candidate; retain T18 and M0/M1 OPEN. No release/feed changes.
