# C7: actual native UI run and corrected retained-byte readback

## Identity and original outcome

- Source: `277ac355ce84a5cb47f67508db4eb560b25af2fa`.
- Tree: `28dfdf3fba4d6f300b2fa8ef2c18515ea6190f0d`.
- Run: [51957143574](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51957143574).
- Native UI job: `160641927935`; original conclusion **failure**.
- [Artifact 17915807493](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51957143574/artifacts/17915807493): 9,734,395 bytes, SHA256 `16a441795caa751ed6f28da436a5d3028f30de2625abc20061a4194ab10a8b35`.
- Original Windows execution: 2026-12-26, 13:52–13:57 UTC.

The exact product and companion built successfully. The input-binding step and
artifact upload also succeeded. All three UI workflow steps were marked failed,
for the distinct reasons below. No failure record was rewritten.

| Scenario | Actual driver result | Observations / commands / PNG | Workflow failure |
| --- | --- | --- | --- |
| Personal Assist / C5 | Incomplete; one process exited cleanly during cleanup | 27 / 81 / 7 | `fixed-playing` rejected a genuine Studio Playing snapshot |
| Settings | Completed; three process exits were zero | 41 / 82 / 4 | Independent reader passed a SHA-only binary record to the mandatory size+SHA file reader |
| Import | Completed; two process exits were zero | 39 / 77 / 4 | The same incorrect binary-reader call shape |

`original/` contains untouched check reports, gzip-compressed original UIA
transcripts and job log, all 15 captured PNGs, original stderr files, input
manifest and GitHub metadata. `artifact-members.json` records every one of the
104 original ZIP members. The executable and remaining full inputs are in the
original ZIP, not duplicated in this source evidence directory. A complete
replay therefore also requires that ZIP and its extraction.

`committed-byte-audit.json` verifies the **Git blobs**, not only working files:
all 31 retained original files match their authenticated ZIP members or saved
API responses after decompression where applicable. The three `check.json`
files and `inputs.json` already used LF in the Windows ZIP, so their committed
JSON bytes are exact; they are not normalized display copies. The JSON API
snapshots also match their saved bytes. UIA transcript CRLF and the original
job log are preserved inside gzip. The full 104-member index was checked
against the same original archive.

## Confirmed causes

### C5 predicate confused Studio shortcuts with the Learning page

After ordinary `learning.assist` and the native setup's explicit Start, PID 4484,
HWND 262430 returned to Studio. The first 16 `fixed-playing-snapshot-*` replies
contain selected `navigation.studio`, enabled `studio.stop` and `studio.pause`,
disabled `studio.play`, and visible status `Воспроизведение`. The normal Studio
header also contains disabled `learning.assess`, `learning.review`, and
`learning.fragment` shortcuts.

The driver and reader incorrectly required absence of every `learning.*` ID.
This rejected those normal shortcuts. The correction checks the actual Studio
transport and status, requires those three ordinary shortcuts to be disabled,
and refuses the page-only `learning.assist`, `learning.profile`,
`learning.calibration`, and assessment nodes. It does not change product code,
timeouts, or the 13-PNG full C5 contract. The last three readable snapshots were
already Finished and are correctly refused by the new Playing predicate.

Before this failure, the same actual process completed the visible empty-Home
skill assessment: Ready, SetFocus(Cancel), explicit Invoke(Start), Playing with
zero correct responses, Cancel, reopen, and Escape. The retained Ready PNG shows
the skill page. Those completed actions do not make the remaining C5 scenario
complete; another actual full Windows execution is required.

### Executable records used the wrong reader contract

C7's retained input manifest records executable SHA256 values, but no executable
byte-count fields. Both completed scenarios called generic `checked()` with a
binary record lacking its mandatory `bytes` member. Its strict comparison
`len(raw) == row.get("bytes")` consequently failed. The generic reader remains
unchanged and still requires both the recorded size and SHA256 for ordinary
retained-file records.

The correction uses an explicit binary reader for those input records. It
requires a regular non-symlink file, a bounded whole-file read, the retained
SHA256, and the MZ / PE / AMD64 / PE32+ identities. C7 sizes below are **observed
lengths**, not claimed producer expectations:

| Executable | Observed bytes | SHA256 |
| --- | ---: | --- |
| pianino-neon.exe | 12,971,008 | `1fc792ac67e70b670e76c8167cf9ee09e236811c03f59e868a0844b23f5446cd` |
| pianino-profile.exe | 7,397,376 | `7a24b94de6efedce2a6c011b32f859f07d6d3790abfd842508b76e4171311af6` |

Future producer output additionally records `exe_bytes` and `worker_bytes` from
the same built byte arrays it hashes and retains. The binary reader requires
those exact integer lengths whenever present. It never supplies an observed
size to `checked()` as though it were a previously recorded expectation, and
the original C7 manifest is unchanged.

## Corrected evaluation, separate from the failed job

Correction commit: `afd7994d746b2243fdb9a992f0b853be31cf9b0d`.
`reader-correction.patch` retains its full six-file delta from the original C7
source. The 46 directed reader tests passed, including rejection of changed
digests, wrong or malformed recorded lengths, non-AMD64 PE headers, genuine
Learning pages, hidden transport, and Finished snapshots.

`corrected-readback.json` records the evaluator's loaded source hashes, exact
original source authority, binary checks and both corrected results. Before
evaluation, every extracted ZIP member was compared with the authenticated
original archive. The readers then verified the unchanged original source
bindings: C5 79 files, Settings 98 files, Import 99 files. Setting their `ROOT`
to the detached original source checkout identifies the **producer's** source;
the corrected evaluator's source is separately identified. No validator,
recorded JSON, transcript, image, binary or result was replaced.

- **Settings corrected readback: PASS.** Category entry and cancellation,
  keyboard navigation, refusal of hidden playback, preserved measured Assist,
  and ordinary Alt+F4 from Settings and Learning are supported by the retained
  actual observations and all four captures.
- **Import corrected readback: PASS.** Six actual owned common file dialogs,
  successful original-source open, corrupt-import refusal, cancellation and
  return, retained source and measured Assist, and refusal of an interrupted
  hidden seek are supported by the retained observations and four captures.
- **Full C5: incomplete / FAIL.** The successful Playing snapshots diagnose its
  faulty predicate; they do not supply the unexecuted remainder or six missing
  captures.

`independent-visual-review.json` records a separate inspection of all 15 actual
captures. Assessment, Learning, Settings and Import controls were readable at
the captured sizes. An initial suspicion about the old compact “Версии” label
was withdrawn because the glyph evidence did not establish clipping.

## Additional C5 comparison corrected before the next run

The retained C7 `fixed-base` and `fixed-selected` observations both report
one human note and eight accompaniment notes. The fixed Virtual Piano
allocator gives the long initial bass to the human; its single held-key limit
then retains the same division with both profiles. A later, unreached C5 reader
assertion had incorrectly assumed that the measured fixed preview must contain
fewer human notes. It would fail even after fixing the Playing predicate.

The follow-up adds one ordinary `cancel-adaptive-base` observation before the
already-existing explicit profile selection. Both compared previews use
adaptive mode, Medium ceiling and 85% speed in the same unstarted native panel,
with unchanged source and edits. The strict reduction is preserved: the reader
requires fewer human notes and more accompaniment after selecting the profile.
It rejects unequal modes, ceilings, speeds, owners, modified sources, missing
selection flags, and equal note counts. The fixed legacy allocator, fixed
preview checks, original failed records and 13-PNG contract are unchanged.

`profile_preview_oracle.rs`, its retained stdout and JSON record show a portable
execution of the actual public Rust APIs using the unchanged C7 product crates
and original retained inputs. Adaptive Medium/85% produces 8 human notes with
the base preset and 1 with the measured profile; legacy fixed Expert/85%
produces 1 in each case. This establishes a meaningful comparison for the next
native run. The added adaptive-base UI observation has not yet run on Windows,
and the C7 incomplete C5 result remains failed. The directed reader suite now
contains 47 passing tests.

## Replay

Use separate checkouts for unchanged C7 producer source and the correction.
The second can be created at the correction commit or by applying the retained
patch to C7. Keep the original archive and extracted directory untouched:

```sh
python -B replay_corrected_readback.py ORIGINAL.zip EXTRACTED_ROOT \
  C7_SOURCE_CHECKOUT CORRECTED_READER_CHECKOUT OUTPUT.json
```

The script verifies the exact archive, original source bindings, each retained
member and the corrected Settings/Import readers. Its output explicitly keeps
the original job failure and incomplete C5 result. It does not run executables,
acquire music, send physical input, or change any external ref.

These results do not establish physical keyboard or sound behavior, Narrator,
sampled-piano quality, production acceptance, or full-TZ acceptance.
