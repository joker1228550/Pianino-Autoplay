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

## Independent T18 research evidence ledger · implementation awaiting exact expanded readback

New `dettato_t18_research_ledger.py` does not run or alter the neural engine. It cross-validates the **already measured** original tuning A/B `6e7e56a` (27 windows, 15 active derived), b154055 independent relative-cents audit (36 policy comparisons), c5b1384 original-weight Windows/Linux historical conflict, and the separately measured b154055 two-recording original-weight historical expansion when that review artifact completes. An exact-commit and immutable-source binder refuses missing cases, wrong OS provenance, forged historical acceptance and any relaxation, while exposing per-recording historical MIDI and strict score gates individually. The full three-recording same-commit acceptance remains **false**, since one 2628 receipt is from an older exact commit. New self-tests cover partial evidence, source mismatch, forged promotion and strict-score refusal. One **Linux-only** aggregation job, with no media/models, no new Windows runner and no duplicate original-weight inference. The large T18 milestone cannot close from this diagnostic success. All new ledger QA and measured convergence results remain pending until the expanded historical review exists.

## Immediate evidence-ledger preflight repair

Exact `66bc150` [development 49572111168](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49572111168) logged 142 Python suite cases including the new T18 ledger, with 3 existing skips and one **import failure**: `ORIGINAL` was imported from the tuning-recording collector instead of its actual immutable definition in the calibration module. Formatting and unrelated tests passed; this is not a musical model or Rust arithmetic result. Corrected the import path in `cc98700` without changing any acceptance, source, inference, package or score. New exact [development 49572219947](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49572219947) Python preflight on **both** Linux and Windows and formatter had completed SUCCESS at observation; Rust Debug/Release and aggregate review still active. The independent T18 ledger has not been assembled from the expanded original-weight data yet, so full milestone QA remains OPEN.

## Actual original-weight expanded A/B and separate reviewer recovery

Exact source `b154055d`, [49569134020](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49569134020): **both original-weight inference jobs SUCCESS** on Ubuntu and Windows, with verified original MusicNet 2382/2416 recordings, pinned 8 models, actual native/historical-log modes and complete per-process archive receipts. Linux exact log confirms 2382 (414 predicted), 2416 (284 predicted), both native and candidate historical MIDI SHA exact, zero changed offsets, unchanged strict source quality. The old downstream cross-OS reviewer job **FAILED before producing the aggregate**: it compared raw SHA-256 bytes of the *generated source-proof JSON* across operating systems and claimed the original recordings differ. The original source and canonical corpus SHA requirements were not changed; generated JSON bytes can differ in platform-native newline encoding. Do not infer proof equivalence from this error.

Recovery: independently verify **each host's generated JSON file SHA against its own measured receipt**, parse and require **all source-proof fields identical**, and retain the exact pinned original WAV/CSV/source/corpus/model locks and strict musical gates. Keep an explicit `generated_proof_bytes_identical` diagnostic separate from `cross_os_original_source_proof_exact`. Add an actual two-host differing-newline test, per-host digest tamper rejection and semantic source-proof mismatch rejection. The new lightweight Linux readback downloads immutable successful 49569134020 Windows/Linux artifacts and older c5b1384 2628 controls, without rerunning any original-weight inference or starting another Windows runner. The heavy workflow now triggers from graph/arithmetic source changes or explicit manual request, not Python reviewer-only fixes. The complete expanded acceptance result and all T18 gates remain **OPEN until that new readback passes**.

Exact [49572219947](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49572219947): completed **all four Linux/Windows Rust Debug/Release/strict Clippy/formatter/numeric review jobs SUCCESS** for the corrected evidence-ledger import `cc98700`; this confirms the source and its combined Python oracles before the current cross-OS reviewer patch. Stable/main, thresholds, weight lock and runtime frontend/tuning remain unchanged.

## Exact two-original-recording historical A/B review · d8eada8

The expensive original-weight [49569134020](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49569134020) **both Linux and Windows model/inference jobs SUCCESS** at exact `b154055d`; its first downstream Python reviewer failed on byte SHA mismatch between *generated* source-proof JSON. The corrected readback, using those **same immutable two-host inference artifacts** and previous `c5b1384` 2628 controls, [49575402346](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49575402346), completed **SUCCESS** on one Linux job including 8 negative oracles. Each host's generated proof byte SHA matches that host's recorded digest; **all parsed source-proof fields are identical**; only text-line-ending bytes differ (`generated_proof_bytes_identical=false`). Neither original WAV/CSV, SHA, pinned annotation, model lock, nor quality comparison was normalized or waived.

Actual measurements (same source `b154055d`, original weights, 28-second excerpts, each platform native reproduced its own pinned historical MIDI):

| Original MusicNet | Truth / produced | Linux historical-log vs native | Windows historical-log vs native | Cross-OS historical-log MIDI | Strict quality |
| --- | ---: | --- | --- | --- | --- |
| 2382 | 455 / 414 | Exact MIDI; zero changed offsets | **Not exact**; musical identity differs beyond comparable release offsets (offset multiset unavailable) | **Not exact** | **FAIL** for original-weight Windows candidate |
| 2416 | 295 / 284 | Exact MIDI; zero changed offsets | Exact MIDI; zero changed offsets | Exact | Unchanged, PASS |

The 2382 failure is distinct from the 2628 one-tick/offset-MAE incompatibility: no conclusion about the number or pitches of changed 2382 events can be drawn from missing unique matching. Do not attribute the 2382 failure to a release-only rounding difference. The measured `wall_ratio=candidate/native`: 2382 Linux 0.9993507 / Windows 0.9948327; 2416 Linux 1.0001196 / Windows 0.9980261. These are same-host original-weight runs, **not** a whole-engine speedup claim.

The independent existing 2628 historical MIDI parity remains exact on both OS but fails strict Windows-native annotation offset-MAE nonregression (see prior conflict report); it is an *older commit* and cannot be silently counted as a same-commit three-recording experiment. `additional_strict_gate=false`, `full_three_recording_quality_accepted=false`, `full_T18_accepted=false`. No research arithmetic or tuning activation. New T18 ledger combines these measured failures and the previously green 27-case portable tuning/relative-cents controls, but never accepts T18 from a diagnostic pass.

Exact full previous development [49572219947](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49572219947) **all four jobs SUCCESS**, including both Linux/Windows Debug/Release, strict Clippy, formatter and native numeric review. Subsequent code changes require their own exact CI result; stable/main remains untouched.

## Exact fail-closed T18 convergence and localization next

[Converged immutable evidence 49575978903](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49575978903) at `b8709335` completed **SUCCESS**: eight Python negative/admission tests, both pinned original-weight cases, corrected exact source proof, historical 2628 Windows contradiction, and original-recording tuning/relative-cent controls. A successful *diagnostic* ledger is explicitly **NOT** a successful T18 quality gate. Actual ledger flags: `additional_native_reproduced=true`, `additional_historical_midi_exact=false`, `additional_strict_gate=false`, `historical_three_recording_quality_gate=false`, `portable_tuning_27_cross_os_exact=true`, `full_T18_accepted=false`, `promoted=false`.

**Exact 2382 Windows quality refusal is localized to GM program 42 (zero-based cello):**

| Strict program-42 metric | Windows native | Historical-log candidate | Verdict |
| --- | ---: | ---: | --- |
| Onset F1 | 0.22707423580786026 | 0.22429906542056074 | Regression |
| Offset F1 | 0.13973799126637554 | 0.1308411214953271 | Regression |
| Offset MAE, ms | 85.46343537414961 | 91.90862977135276 | Regression |

These actual original-weight metrics and the non-comparable native/candidate offset multiset on Windows are material failures; unchanged source/annotation, previous Linux parity and the separate complete 2416 parity cannot waive them. Historical 2628 still has its distinct one-tick Windows offset-MAE refusal. Full GM and independent holdout are not established.

**Next independent forensic block:** reuse *the same successful expensive 49569134020 original-weight artifacts* and [cross-platform readback 49575402346](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49575402346) to compare per-segment hashed Transcriber, Evidence and GrouperInput stages, unrounded stitched event digests, and independent MIDI fingerprints for 2382/2416 on both OS. Report the **first observed divergence**, not a mathematical or learned-classifier root cause; no new model downloads, inference or Windows runner. Add negative tests for trace/projection source tamper and wrong prior review. Production default, historical gate and release unchanged. Full new forensic QA pending.
