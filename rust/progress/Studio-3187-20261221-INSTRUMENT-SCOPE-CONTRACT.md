# Dettato: source-wide instrument decision over context predictions

## Status and evidence boundary

This block implements an **explicit diagnostic candidate**, originally based on
repository `d8803b0486bc6155f72c0add51e6730e0cbdcc52`. The implementation-time
test plan below is preserved as a contract. The subsequent
[measured result](Studio-3187-20261221-INSTRUMENT-SCOPE-RESULT.md) records the
final application source `6c7b031ecc8f96963fa233a53a7d81e9fb2ad0aa`, actual
native runs, model measurement, artifacts and independent readbacks. Historical
observations below are not substituted for those new measurements.

The preceding verified result remains unchanged: on the three-segment fixture,
whole-source upstream program parity was 3/7 while reference inference on the
same native contexts reproduced all 7/7 owned native programs. See
`Studio-3187-20261221-DETTATO-CONTEXT-PARITY.{json,md}` for source, artifact and
independent readback bindings. Those results motivate this implementation; they
are not results of the new candidate.

The trained model, upstream pin, model lock, numeric thresholds and production
default are unchanged. Pinned upstream is KobiMusic/dettato
`097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a`, especially
[`grouper/core.py`](https://github.com/kobimusic/dettato/blob/097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a/src/dettato/grouper/core.py)
and
[`grouper/decode.py`](https://github.com/kobimusic/dettato/blob/097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a/src/dettato/grouper/decode.py).
Upstream builds a song-wide prediction reduction and then partitions and names
the song. The existing native engine instead completed that decision inside
each bounded context before stitching.

## Contract

```text
pianino-recognize --dettato-native-instrument-scope MODELS INPUT.wav NEW.mid [--cancel-file FLAG]
```

The mode has two distinct refusal stages:

1. **Known-invalid preflight:** an empty/invalid source, a source longer than
   128 seconds, or incompatible active partition/global/replay/context-trace
   parameters are rejected before `Engine::open` and inference. There is no
   `NEW.mid`, candidate, or successful measurement receipt. The pure preflight
   helper also guards direct calls to the new engine method before inference.
2. **Dynamic candidate refusal:** after normal inference, a mixed tuning ratio,
   exhausted capture budget, invalid owner mapping, unsupported sparse window
   remap, decoder failure, or diagnostic MIDI transport failure preserves the
   ordinary baseline in `NEW.mid`. A separate `status:"refused"` receipt has an
   explicit reason and `midi_hex:null`. This is not a candidate PASS or a local
   fallback. Cancellation remains cooperative cancellation and does not publish
   a partial result.

An empty ordinary baseline is a separate `no-result` refusal. The ordinary
writer produces no SMF in that case, so the candidate must not claim success
with an empty hexadecimal string. Ordinary `no_notes`/exit-code-3/no-output
semantics remain unchanged; this is not a successful measured comparison.

For a valid source, the command performs one ordinary native model pass. Its
output path receives the **ordinary baseline**, not the candidate. A candidate
is transported only through its bounded diagnostic receipt. Ordinary
`--dettato-native`, existing worker entry points, and their 1800-second source
contract remain unchanged.

The receipt identifies the method as
`context-features/source-decision-v1`, with `feature_scope:"context"` and
`decision_scope:"source"`. This is **not whole-source Grouper feature parity**.
Local tuning, note evidence, attention contexts and per-window predictions are
still those actually computed by the bounded native pass.

## Data flow and event preservation

The optional capture retains local note metadata, actual reduced probabilities,
embeddings, selected FP16 hidden rows, and FP16 window observations. It does not
pool local instrument names or local track logits, and it does not call the
transcriber or Grouper network again.

The local render observer derives retained source-row IDs through the original
ordering and deduplication, checking the rendered values bit for bit. The
optional stitch observer then records the exact initial owner
`(segment, track, row)` for every created final event and transports those IDs
through the unchanged final ordering. Duplicate and continuation observations
do not create another owner. Raw-row accounting preserves the ordinary
duplicate/continuation totals; continuation observations are included in the
dropped-observation count because they did not create a new attack.

After stitching, each pitched final event contributes exactly **one initial
owner's learned prediction**. Context overlap never doubles its statistical
weight. Drums retain their baseline events and labels. All contexts must have
the same `ratio.to_bits()`; differing ratios cause an explicit candidate refusal.

Projected metadata uses the frozen final event times on this common retuned
clock. Projected windows retain only initial-owner rows, translating the origin
onto the common timeline. Paired `(local index, global ID)` entries are sorted
together, so FP16 values follow their original row. A permutation covering a
contiguous global range is accepted. Gaps, duplicate IDs, foreign owners or
missing coverage are refused; the existing `Range` representation never silently
includes an unrelated event. The normal bounded Grouper schedule is not widened.

The existing global grouping and learned track head then run once over the
projected owned sequence. The original configuration includes `min_notes=30`,
global merge, refinement, absorption, `alpha=0.5`, expected credit and name merge.
There is no majority vote, hand-selected GM label or threshold change.
The incompatible-parameter preflight covers the existing capture/probe/replay
switches. `alpha`, `merge` and expected credit are read from the pinned model
configuration; the current decoder has no environment override for them. The
independent reader requires all original decoder constants, including
`protect_distinct=false`, and the fresh CI evaluator clears experimental
`PIANINO_DETTATO_*` settings before choosing its explicitly recorded CPU policy.

The resulting learned groups assign only program and name through a complete
bijection of final event IDs. They **do not call `render_tracks` or stitch again**.
The candidate preserves event order, multiplicity, pitch, start/end `f64` bits,
velocity, drum identity, duration, and original duplicate/continuation counts.
In particular, simultaneous unisons and attacks within the renderer's 30 ms
dedup distance cannot disappear merely because they receive the same new GM
program. The MIDI writer is used only to serialize the separate frozen-event
candidate. This preserves note identity, not every SMF container event or route:
grouping by the new GM programs can change the number of SMF tracks and the
writer-assigned pitched channels. The measured three-segments case changes
four MTrk chunks to two and pitched channels 0/1/2 to 0 while retaining the
note ticks, pitch, velocity and multiplicity.

SMF note-off events do not contain an event ID. Before a candidate is accepted,
a scope-only representability guard checks both baseline and candidate on the
writer's exact 9600 Hz ticks, including ties-to-even rounding, the one-tick
minimum and source-end clamp. Within each `(drum, program, pitch)` group, attacks
are ordered by `(on_tick, velocity, end_tick)` and release ticks must be
nondecreasing. This matches the writer's note-on ordering and FIFO readback;
identical attacks remain a multiset. Nested same-key intervals created by a GM
merge, or incompatible velocity order after attacks coalesce onto one tick,
produce `midi-pairing-ambiguity`. No notes are removed, shifted or merged to make
the candidate pass. An ambiguous baseline is refused before publishing raw
lineage; an ambiguity introduced only by candidate labels retains the valid
baseline lineage in its post-projection refusal. Ordinary writer behavior is
unchanged.

## Memory and time limits

| Diagnostic quantity | Limit |
|---|---:|
| Source duration / contexts | 128 seconds / 8 |
| Captured context rows | 16,384 |
| Final owned pitched events | 8,192 |
| Captured/projected window visits | 32,768 |
| Raw stitch observations before owner-storage refusal | 65,536 |
| Retained capture and reserved stitch-owner accounting | 64 MiB |

The cumulative capture budget is checked with checked products/sums **before**
diagnostic row/index copies. Vector capacities are included; 4 MiB of the budget
is reserved for owner storage and the simultaneous sorting permutation. The
capture uses compact metadata rather than retaining full transcriber maps or
taps. The original context predictions are moved, not cloned.

The 64 MiB number is not a process RSS limit. The ordinary model and reducer
working sets already exist. The bounded global projection, final-event copy and
receipt serialization allocate additional storage; their sizes are constrained
by the row, visit and event caps above. Captured context predictions are released
before the global decoder creates its distance matrices/centres. Existing
per-window 4096-row, global 600-tracklet, reducer 384 MiB and centre 128 MiB guards
remain in force. Allocator overhead and retained allocator pages are not presented
as independently measured memory.

The added model work is decoder/head work, with no second AMT/Grouper network
pass. This is an architectural statement, not a measured speed or RSS claim.
Actual CPU wall time and process RSS require the new CI run.

## Verification prepared

Thirteen focused Rust controls cover:

- Preflight exact-limit/limit-plus-one, invalid rates, `usize::MAX`, incompatible
  parameters, and the unchanged ordinary 1800-second source bound.
- Observer versus ordinary stitch equality, including exact MIDI bytes, event
  order, same-pitch unisons, source ownership, dropped rows, continuation,
  duplicate handling and drums.
- Exact local retained-row lineage through render ordering, dedup, tuning ratio
  and a one-bit mutation refusal.
- One initial owner per event and unchanged copied prediction/FP16 observations.
- Sparse, duplicate, missing and cross-core mapping refusal.
- A real row-order permutation caused by negative attacks clamped to source zero,
  proving that paired FP16 payloads move with their global IDs.
- GM-only application preserving close unisons and exact `f64` times, with missing
  and duplicated assignments refused.
- Checked arithmetic overflow, independent row/visit/byte budget exhaustion,
  exact-bit mixed tuning ratio refusal and bounded trace storage.
- Cooperative cancellation in stitch, projection, owner sorting and assignment.
- Empty-result serialization absence and refusal to create a candidate without
  a real MIDI result.
- Nested same-pitch intervals after a GM merge, with actual SMF/FIFO readback
  demonstrating the swapped releases, and baseline ambiguity refusal.
- Tick-coalesced attacks and velocity ordering, including a representable
  ordering that must still be accepted.
- Allowed FIFO overlaps and unisons, plus exact writer minimum-duration and
  source-end behavior.

`git diff --check` passed locally. This executor has no `cargo`, `rustc` or
`rustfmt`; the new Rust tests, compilation, Clippy and formatting have **not**
been claimed as locally executed. They require the real matrix/formatter gates.

The independent Python evaluator/reader is owned by the harness block. It keeps
the original whole-source thresholds, checks actual baseline/candidate SMF note
multiplicity on the canonical 9600 Hz tick clock, validates owner geometry and
projected coverage, and distinguishes candidate refusal from a strict numeric
PASS. Its tick-level readback is not described as independent verification of
unexported `f64` event bits or feature tensors.

The planned fresh cohort is the same three pinned long fixtures, with one
whole-source upstream run and one native baseline-plus-candidate run per case.
An additional ordinary native dual-timbres control checks exact baseline MIDI
and segment/stitch receipts under the same forced dense kernel. Historical
scores, model truth, full-source parity and candidate scores remain separate.
No stable release or model-quality promotion is authorized by this block.
