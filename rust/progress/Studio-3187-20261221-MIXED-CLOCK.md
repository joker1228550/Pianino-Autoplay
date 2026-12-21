# Pianino 3.18.7 · mixed-tuning source clock and MIDI refusal evidence

## Scope and previous result

Development source `d9bfa4d8f830c8c1f77ba73a4f146ee860c73677`, parent work `15266011e1c7e98155afe2ea89e6d88cc1391a92`.
The previous [full Linux/Windows matrix 50745984741](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50745984741)
finished SUCCESS (all four jobs). The corpus freeze tool remains a structure validator,
not a real 30-fragment corpus or heldout acceptance.

[Recorded development measurement 50733848855](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50733848855)
on de99e691 completed 5/5, candidate quality FAIL. The downloaded original ZIP
17412823736 (340130 bytes, SHA-256
aaf1e7788a14d04da556a5a994dd19210ec4e01337f63cc4286160ca6b557a5d)
was re-read for the following work. Jupiter and 2382 refused mixed-tuning-ratios;
2628 refused midi-pairing-ambiguity before global decision. Spring and 2416 produced
notes-preserving candidates but failed quality/nonregression. The historical report's
2416 baseline annotation GM F1 table cell is corrected from .708475 to .721934,
matching its machine report and the original archive. This is a transcription
correction, not a change of inference, reference or acceptance.

## Mixed clock, explicit experimental mode

Each retained fragment now keeps its actual finite tuning ratio in [0.9,1.1].
For identical bitwise ratios the previous projection remains: source note
times / common ratio; origin = context_start / ratio + local_origin;
original uniform window length. The v1 receipt remains unchanged in shape.

For mixed ratios the explicit scope projects to physical source seconds.
Origin = context_start_seconds + local_origin * local_ratio;
window length = base_window_seconds * local_ratio. The decoder associates
each original window with its length even after sorting the windows.
It validates finite lengths and exact count. This preserves the local
relative window coordinate mathematically (subject to existing f32 row
rounding). It does not claim identical whole-source learned features or
floating-point equivalence. The track head receives the common physical
time axis; local probabilities, embeddings and hidden rows are retained.
There is no additional neural inference, retiming of final notes,
change of ordinary threshold/configuration, or automatic release activation.
The candidate still passes the original exact event and MIDI FIFO guards.

The distinct mixed receipt is `context-features/source-clock-decision-v2`.
Its ratio_bits is exactly 1.0; each context retains its own ratio_bits,
and the receipt adds base_window_seconds plus local_origin/seconds for each
projected window. Python independently verifies the clock transformations,
distinct ratios, context ownership, baseline/candidate lineage and note
identity. Old v1 uniform ratio checks and archived refusal reasons remain
supported. An early refusal has no invented projected clock.
Post-projection refusal still has its retained lineage checked.

## FIFO conflict evidence

The old boolean guard is factored into a structured result: preserved,
invalid geometry, or first conflicting adjacent pair in canonical writer
ordering. When the ordinary baseline has the actual descending release
pair, the explicit study emits a separate `instrument_scope_pairing`
receipt `baseline-fifo-conflict-v1` with drum, program, pitch and two
[attack tick, release tick, velocity] triples. The v1 scope receipt and
refusal behavior remain. An invalid geometry is not falsely described as
an observed nested pair. The new unit test checks the exact first witness
against a known SMF FIFO counterexample. This does not recover note IDs
from archived ordinary MIDI or claim that MusicNet 2628's raw conflict
has now been observed; that requires the new real run. Candidate-side
ambiguity remains refused, not repaired by changing timing or dropping notes.

## Archived CPU audit

The original five native process logs contain monotonic stage elapsed_ms,
layer_profile elapsed_us and segment geometry/tuning cents. All profile
rows checked were successful and nonnegative. Stage interval totals were
computed from adjacent timestamps; layer profiles are nested and must
not be added to the enclosing stage or interpreted as process CPU.

| Case | Native wall s | Transcriber interval s | lane_post_depthwise s | Lane calls | Source / processed context frames |
|---|---:|---:|---:|---:|---:|
| Jupiter | 1029.590848 | 982.435 | 537.686148 | 925 | 3007804 / 4159804 |
| Spring | 619.567984 | 590.991 | 323.844638 | 562 | 1681680 / 2403360 |
| 2382 | 467.275748 | 446.364 | 243.790357 | 420 | 1233920 / 1586720 |
| 2416 | 430.069585 | 409.579 | 224.067446 | 386 | 1231872 / 1584672 |
| 2628 | 448.135912 | 427.364 | 233.670753 | 403 | 1238528 / 1591328 |
| Total | 2994.640076 | 2856.733 | 1563.059342 | 2696 | see per-case rows |

The transcriber stage intervals comprise ~95.4% of the measured native wall;
lane_post_depthwise nested timings are ~52.2% of total wall. These observations
do not establish exclusive CPU or a normalized benchmark. The five logs have
no lane_worker_* breakdown. Existing 64-row/unplanned route remains default:
earlier panel/pitch-plan A/B did not show a material repeatable speedup.
Next performance investigation should measure the existing optional worker
breakdown (mix/norm, pw1, GELU, pw2, residual) and compare exact MIDI and
per-stage output with a bounded same-runner control. No speedup claimed
by this code change.

Tuning cents by context (rounded only for display):
Jupiter 6.505614 / 8.922034 / 11.450640 / 5.399554;
2382 32.267756 / 33.699375. Estimator uses correction when abs(cents)>=10
and strength>=.12. Archived segment receipt does not record strength or
exact discarded ratio bits, so no fabricated ratio is assigned. Mixed
refusal is independently recorded by the old scope receipt.

## Verified tests and remaining gates

First candidate df978ee9 [50784869786](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50784869786)
failed pinned Rust formatting. Four exact formatter patches applied and their
target Git blob SHAs matched. Its Linux native steps completed; job was
cancelled when superseded, not counted as overall success.
The final source d9bfa4d8 [50785150463](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50785150463)
has completed format and both native jobs SUCCESS:
Linux and Windows each 198 passed / 0 failed / 15 ignored per debug/release
recognition profile (six test targets), 46 Python tests (27 scope + 10 context
+ 9 partition), three actual CLI preflight processes on each OS,
and strict Clippy of the full workspace. The three added Rust tests and two
added Python tests are included in those totals. Existing baseline FIFO
witness test was extended; no ignored test counted. No local Rust compiler
available in current environment; native execution evidence is CI.

Two model measurements are separate: the existing fixed-three synthetic
run 50785150463 and [fixed-five recorded run 50785724933](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50785724933)
on exact d9bfa4d8. Both were started, but their inference results are not
accepted at publication. The recorded study retains all five, existing
thresholds, explicit refusals and separate quality verdict. Do not infer
success from native test results. Full workspace matrix of the new
implementation revision and native UI/Portable are separate gates.
The new clock remains explicit experimental scope only.
Full §13.4, independent 30+ corpus, real music quality, speed, physical device
and game tests, selected personal Windows settings, YouTube, production
publisher/feed and Release remain OPEN. Ordinary update channel UNCONFIGURED.
