# Dettato · expanded historical MIDI and source-clock calibration

15.12.2026 · Development-only `implementation/neon-studio-20261207`. T18 OPEN, no stable release, no default engine tuning or automatic CPU dispatch changes.

## Completed source and UI acceptance before next direction

- **6e7e56a**: [original-recording tuning 49565978698](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49565978698) all three jobs SUCCESS, 27/27 cross-platform exact portable tuning/retuned PCM controls, 15/18 derived controls active. Original source pair and PCM hashes revalidated, mirrors are not independent heldout and not verified against official archive.
- Exact [Linux/Windows full Rust 49565978785](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49565978785) all four jobs SUCCESS (both native Debug/Release, formatter, numeric review). [Windows integrated 49565978630](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49565978630) SUCCESS. This confirms completed stage **on exact 6e7e56a**, not yet any subsequent new code.
- **c5b1384**: [historical original-weight 49560459016](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49560459016) Linux/Windows and comparison SUCCESS. Candidate LaneNet table-split exactly reproduces historical Linux MIDI for both prior cases (short smoke, MusicNet 2628), and OS candidate bytes identical. **Existing strict MusicNet 2628 quality nonregression is still FALSE** because the Windows historical candidate's offset MAE is higher than Windows native for the same annotation. This cannot be waived by one-tick MIDI parity, corpus size, a tolerance, or reduced metrics.

## New direction A · verified original-weight historical results on more recordings

Reusing existing pinned and observed MusicNet 2382/2416 original WAVs and annotation (455 / 295 notes), verified model lock and research-only frontend executable, run same-host Native vs historical LaneNet table-log with original weights on Windows and Linux. Original 2628 is **rechecked from the previous c5b1384 original-weight artifact**, not silently represented as new same-commit measurements. Historical source, model, clock and executable SHA-256 are checked before/after inference; individual MIDI is parsed by the independent canonical SMF reader and **discarded**. Persist only immutable per-process diagnostic aggregates, with an unrecoverable incomplete receipt on interruption (not a resume token).

Strict acceptance: source and annotation identity; original pinned historical hash for every case; exact Windows/Linux MIDI event and label fingerprints when bytes match; same-host note identity and offset differences; strict pitch/GM onset/offset F1 and error nonregression, including measured exact offset MAE with **no tolerances**. New refusal witness identifies the precise metric and numeric value responsible for any regression; report cannot override original predicate. Keep separate 2382/2416 matched-commit status versus prior 2628 independent-commit control. No production math, weight, tuning, queue, signed release or default-policy change. One OS pair of existing research matrix runners, one final independent comparator; no redundant original 2628 inference. New CI and exact 3-recording result: **pending**.

## New direction B · offline relative pitch-shift calibration

Consume already verified source-clock receipts from the 49565978698 artifacts, **without** downloading WAVs, models or starting a second Windows runner. For each 8s original window compare 16000→15750 and 16000→16250 derived sample-rate shifts to the baseline tuning estimate using modulo-semitone cents, detect residual bias and show the three inactive derived controls explicitly. Exact source proof / OS comparisons are pinned, the 27-case reviewer is recomputed in-process, and a changed prior artifact or score fails closed.

The mathematical conversion ratios are **diagnostic proxies**, not independent pitch annotations or a benchmark of musical sound quality. No experimental tuning activation or MIDI acceptance even if the relative residual is small. Four new negative oracles plus existing underlying seven validation tests. New offline Linux-only audit and exact QA: **pending**.

## Large-stage acceptance guardrails

T18 OPEN; full MusicNet/URMP/heldout/GM acceptance, live original-weight runtime behavior, AVX2 CPU admission, signing and stable release are still required. Prior cross-OS portable tuning equivalence is valuable numerical evidence but does not authorize activation. Each new workflow will be read back by exact commit, OS job, complete artifacts and independent quality gates before this milestone can be considered closed.
