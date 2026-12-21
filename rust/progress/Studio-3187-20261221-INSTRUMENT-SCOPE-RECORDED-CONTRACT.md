# Dettato: fixed recorded-development source-decision study

## Purpose and source boundary

This contract is frozen before new recorded inference. It extends the
[source-decision diagnostic](Studio-3187-20261221-INSTRUMENT-SCOPE-CONTRACT.md)
to the five real excerpts already used in development. The starting repository
commit is `f87057daeb1a05badacda082d2b2f15807aa3e9e`; the application code is
the previously tested `6c7b031ecc8f96963fa233a53a7d81e9fb2ad0aa`.

The new work supplies a separate corpus preparation/evaluation route and CI.
The existing fixed synthetic evaluator, its archived baseline MIDI identities
and strict thresholds remain independent. Allowing an explicitly checked frame
count in its shared native-result reader does not expand that synthetic cohort.
No Rust inference behavior, model weights, decoder thresholds or production
defaults change in this study.

## Cohort fixed before inference

| Case ID | Material | Annotated notes | Staged WAV SHA-256 |
|---|---|---:|---|
| `urmp-01-jupiter` | URMP `01_Jupiter_vn_vc` | 146 | `9601d025768ef1e41c0eecc7492c82b93d276febe9f40f6270061ba1fad8c962` |
| `urmp-08-spring` | URMP `08_Spring_fl_vn` | 204 | `c84afbc6b2c4c989229697844045a0eb202fabeff07b3ad9c92cf451917fec61` |
| `musicnet-2382-10206-1244126` | MusicNet 2382, frames 10206–1244126 | 455 | `a14340b3a3c055780af1867ec7756f48b569791b1713190d97223b0679dfda08` |
| `musicnet-2416-10206-1242078` | MusicNet 2416, frames 10206–1242078 | 295 | `ce74cea8c56d1b38ed7b30572a376e2867e0984c4bce8dd344d46cec3a2a3e37` |
| `musicnet-2628-10718-1249246` | MusicNet 2628, frames 10718–1249246 | 408 | `1c95c433cba47e4ead7719871c3875fc83c02e728efca665026eb4d2c9fdb45e` |

The hash identifies the complete staged WAV file. It is not called a raw PCM
hash. Actual rates, frame counts, durations, annotation identities and source
receipts are checked and retained during preparation, before any measurement.
URMP geometry is read from its pinned WAV bytes, not reconstructed from a
rounded historical duration. Annotation counts are not predicted note counts.

Preparation reuses the existing pinned staging tools. URMP mirror revision is
`6ee250182da43717feb9f8c053ef7ff2cd71cb9c`; MusicNet mirror revision is
`459f23609ce043ea9c5d53924823cda20123a9b0`. The metadata-selected second URMP
piece must be exactly Spring. Source/annotation receipts are checked against
the fixed revision and the material from which the staged truth was generated.
MusicNet source pairs, intervals, decoded PCM and annotation multiplicity are
checked while the source files are still present. A changed, missing, duplicate,
reordered or alternative excerpt is a preparation failure. There is no
selection by the new candidate's scores.

All five excerpts are development material. URMP has
`training_exposure="known-dataset-overlap"`; MusicNet exposure is `unverified`.
`heldout_confirmed` remains false. Pinned mirror bytes do not establish
equivalence with an entire official archive or establish an independent test
set. These annotations do not provide velocity ground truth; annotation
velocity error must remain null.

## One bounded measurement plan

For each excerpt, run one fresh whole-source upstream reference and one native
`--dettato-native-instrument-scope` process. The native process writes the
ordinary baseline and returns either a separately serialized candidate or an
explicit refusal. It does not run the transcriber or Grouper network a second
time for the candidate.

Run one additional ordinary `--dettato-native` control on Jupiter. It must use
the native kernel actually selected by the corresponding scope process and
produce exactly the same baseline MIDI bytes, source geometry, stitching
receipts and applicable configuration. This control verifies one real source;
it is not five independent ordinary executions.

The planned heavy inference count is **5 upstream + 5 native scope + 1 ordinary
control = 11**. Graph verification, compilation and unit tests are separate
checks. No context-reference, global-probe, partition-probe, policy grid or
automatic repeat is part of this run. A per-process timeout of 1800 seconds
bounds those 11 processes to 330 minutes; the measurement job reserves up to
350 minutes including preparation and evidence. These are timeout ceilings,
not measured performance or expected duration.

The upstream source remains
`097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a`, and the eight original model/config
assets retain lock
`c351993f0a9e176d96cb8c3d6eb2660a19c07f75018ec2f6129c87b0ca7d9605`.
The fresh native executable is built from the workflow commit and bound by
actual size and SHA-256 before execution. The pinned reference environment,
the listed evaluation-helper hashes, model identities and original corpus receipts accompany
the measurement. Source or executable mutation during the study is an error.

Actual process wall time and peak RSS are recorded, with model load and
diagnostics included. The reference uses two CPU threads; native policy and
thread information are reported from the native receipts. Their timings do
not establish a normalized CPU benchmark or a production speedup. Killing a
process at its timeout does not verify cooperative cancellation.

## Refusals and integrity

The diagnostic remains `context-features/source-decision-v1`: context features
and a source-wide decoder decision. Whole-source feature equivalence is not
claimed. The existing limits remain 128 seconds, eight contexts, 16,384
captured rows, 8,192 owned pitched events, 32,768 window visits, 65,536 trace
observations and 64 MiB of retained diagnostic capture. The capture budget is
not a process RSS cap. The ordinary 1800-second source contract is unchanged.

A valid dynamic refusal, including `mixed-tuning-ratios` or
`midi-pairing-ambiguity`, is a measured result with its ordinary baseline kept.
It cannot pass a candidate gate. It is not omitted, replaced by another source,
converted to local fallback or described as a successful candidate. A missing
or invalid receipt, timeout or empty `no-result` does not become a complete
comparison; diagnostic output is retained and the other fixed cases are still
attempted.

For produced candidates, readers check actual MIDI bytes and canonical 9600 Hz
note ticks, pitch, velocity, multiplicity and drum labels. These checks are
separate from tolerance-based musical matching. They do not externally prove
unexported float or tensor bits. New GM grouping can change SMF tracks and
pitched channel routing, so preservation of every container event is not
claimed.

## Frozen verdicts

Measurement completeness and candidate quality are separate verdicts. A
complete measurement requires all five valid recorded results, valid source
and executable bindings, and the Jupiter ordinary byte control. An honest
dynamic refusal can satisfy measurement completeness while failing quality.

The recorded candidate gate requires a produced candidate on every case and
all of the following for every candidate:

1. Exact note identity and unchanged drum events in actual serialized MIDI.
2. The existing whole-source upstream parity thresholds: pitch-onset F1 at
   least 0.95, pitch-offset F1 at least 0.90 and GM-onset F1 at least 0.90.
3. Independent program nonregression against annotation and against upstream.
   Reuse the existing fixed unique-note attribution: no worsened, ambiguous or
   otherwise unsupported changed label, and no decrease of onset/offset F1
   beyond its existing `1e-9` comparison tolerance.
4. `observed_partition_nonregression`: at least one mutually unique annotated
   pitched-note match, and no increase in either merged or split note pairs
   on that same fixed matched subset. The matched count and total annotation
   count must be visible. This is not full partition correctness when coverage
   is incomplete, and the existing complete-partition predicate is not renamed
   or weakened.

Per-case absolute scores, per-program scores, group merges/splits, coverage,
program confusion and refusals remain in the report. A separate CI quality job
applies this frozen gate without rerunning inference. Its failure is retained
even when the measurement job succeeds. There is no promotion based on a
workflow's overall color or on agreement with an imperfect upstream model.

`accepted`, `promoted`, `real_recordings_accepted`, `release_accepted`,
`heldout_confirmed` and `production_default_changed` remain false regardless
of this diagnostic gate's outcome.

## Evidence and remaining acceptance

Actions artifacts retain raw logs, receipts, measured JSON and actual
baseline/candidate/control MIDI for independent readback. A small same-run
native executable artifact identifies the binary used. The source repository
receives reports and evidence summaries; original audio, source annotations,
model weights and the reference environment are not retained there.

The original three-case synthetic gate and all prior failures remain recorded.
A new recorded result does not retroactively pass the ordinary synthetic GM
failure, the historical MusicNet arithmetic regressions or earlier release
checks.

Full specification §13.4 remains open: at least 30 annotated excerpts with
multiple examples of every required class, a frozen independent final subset,
30-minute/nonzero-start/boundary/interruption cases, timing, memory, cache and
listening checks. Five reused development excerpts do not establish that
acceptance. Physical Windows, devices, game input, accessibility and the
production release retain their separately recorded status.
