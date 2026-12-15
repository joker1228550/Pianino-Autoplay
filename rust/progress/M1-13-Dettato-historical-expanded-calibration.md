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

## Exact completed baseline and offline calibration QA

[Linux/Windows full workspace 49565978785](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49565978785) completed **SUCCESS** in all four jobs, including both Rust Debug/Release, formatter, numeric/tuning review and strict Clippy; [integrated Windows M0 49565978630](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49565978630) completed **SUCCESS** for the preceding original-recording tuning commit 6e7e56a.

New exact [offline calibration 49569133706](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49569133706) completed **SUCCESS**, including four independent negative oracles. Original 6e7e56a source/Windows/Linux receipts and the 27-case frozen reviewer were revalidated without downloading audio or weights and without starting another Windows runner. Results: 3 recordings, 9 original 8-second windows, 18 derived windows / 36 native+portable policy comparisons; 15 active and 3 inactive portable derived tuning decisions. Expected relative shifts from sampling ratios: +27.26409180010014 and -26.84137563414531 cents. Measured candidate absolute relative-shift residuals: median **0.1613049168175138 cents**, max **0.6199732557644637 cents**. They are synthetic derived shifts from original audio and cannot serve as independent tuning truth; no GM musical acceptance inferred and no production activation.

New [original-weight expanded 49569134020](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49569134020) and [full native 49569133603](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49569133603) were active at this readback; they belong to b154055 and do **not** inherit completed 6e7e56a acceptance. The 2628 prior strict offset nonregression gate remains FAILED. T18 OPEN.

## Follow-up: immutable historical MIDI versus strict original Windows quality

After the 2628 original-weight experiment the table-split candidate reproduces the pinned historical MIDI on both OS, but the Windows native source was previously measured with a different one-tick offset. These are distinct acceptance conditions: exact historical MIDI and strict nonregression against each platform's native quality. New offline `dettato_historical_conflict.py` rechecks the **same pinned original-weight receipts** and source/model hashes, then reports the precise strict GM/pitch/individual-program quality witness responsible for rejection. A one-tick offset difference with immutable MIDI and unchanged annotation can make both conditions simultaneously unsatisfiable on this fixed case. This is a **conditional logical diagnosis**, not a recommendation to lower the gate, a proved floating-point root cause, or permission to alter the MIDI. Four negative test cases detect forged MIDI/quality, incorrect offset count, unverified source, and false nonregression. Original threshold and stable behavior are unchanged. New Linux-only workflow reuses existing Windows/Linux artifact receipts without model downloads or another Windows runner; CI for this new readback pending.

## Exact 841f217 historical conflict readback · completed

[49571055309](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49571055309) completed **SUCCESS** on Linux-only offline reanalysis: all four immutable-artifact/tamper tests PASS; actual c5b1384 Windows and Linux original-weight receipts reread and compared. The 2628 historical candidate produces the pinned SHA on both systems, but **Windows native** differs by exactly one end tick among 407 notes (0 ambiguous keys), and its strict annotation offset error is *smaller*. Exact failure witnesses from the unchanged scoring code, in milliseconds:

| Scope | Windows native offset MAE | Historical candidate offset MAE | Gate |
| --- | ---: | ---: | --- |
| Pitch | 50.42473907371171 | 50.42502446183957 | FAIL |
| GM program aggregate | 50.458242755320704 | 50.45852971583494 | FAIL |
| GM program 0 | 50.36376964578933 | 50.36412884119163 | FAIL |

**Conditional incompatibility on the same source and annotations:** reproducing the identical historical MIDI bytes fixes this note-level score, while unchanged same-host strict nonregression against Windows native requires no increase in any measured offset MAE. Both constraints cannot simultaneously pass for this 2628 history. No threshold adjustment, relabeling, source modification or special-case MIDI output was attempted. This audit does **not** identify the internal numerical root cause or justify a stable promotion. Existing main and production tuning remain untouched. Separate b154055 expanded MusicNet and 841f217 full Rust matrix outcomes must still be checked independently before stage closure.
