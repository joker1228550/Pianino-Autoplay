# D02 Game MIDI after explicit E04 acceptance

This proof complements the existing D02 new-file proof, which deliberately
refuses Game MIDI when no current plan has been accepted. It does not change
that refusal scenario, its schema, or its workflow.

## Actual route

`rust/baseline/tools/document_game_export_window.py` starts one ordinary Windows
process at Home, with the existing nine-note exercise in an isolated PNlib and
the Virtual layout. Every product action uses a freshly read owned UIA provider:

1. Open the library song, then **Адаптация** through the compact More menu.
2. Wait for the actual E04 Review: measured two-second sustain, ordinary
   preparation, automatic timing, original tempo, and an executable plan.
3. Invoke **Применить адаптацию**. The closed Review must leave an active accepted
   plan and a ten-note displayed game score. The source Book still contains its
   original nine notes, unchanged bytes, revision and savepoint.
4. Open D02, explicitly choose Game MIDI / Adapted, and use the documented CI
   destination picker for a new file.
5. Preview the ten-note accepted plan and the format losses. Invoke the disabled
   Save once and require `UIA_E_ELEMENTNOTENABLED`. No file may exist yet.
6. Acknowledge the listed losses and Save. Read the application's output in place,
   observe the `Сохранено:` receipt, and close the panel and owned process.

No audition, local playback, training take, game input, device output or physical
keyboard event is started. The producer does not create, rewrite or copy the
application's MIDI output. The native file dialog is outside the CI-picker proof.

## Concrete expected result

The current Rust MIDI reader, Assist planner and actual `keys.rs` mapping were
compiled directly for a small local functional audit. With the same existing
exercise and E04 settings, the planner returns a matching current Review with
`playable = true`, speed 100%, no key conflicts, and one generated repeat.
This audit is not Windows evidence.

The independent reader decodes the exported SMF rather than accepting a filename
or file hash alone. The bounded result is SMF0, one track, PPQ 100, tempo
500,000 microseconds per quarter note, and duration 960 ticks / 4,800 ms. The long
MIDI-36 source note is represented by spans 0–400 and 400–960 ticks at velocity
60. The eight MIDI-60 attacks and releases remain at their original positions and
velocity 85. Zero-based index 4 (the fifth attack) is the sole generated note.
The PNMS01 bitmap and its whole-file integrity digest must agree.

The two-second model reports one partly uncovered note, up to 800 ms uncovered,
and eight short notes. The proof preserves that visible limitation; it does not
claim perfect acoustic coverage or actual sound in the game.

The current result is 158 bytes, SHA-256
`f706bcb47073f06a2559d85aa403074caf9c9000c88fb8ebf395dce2ca3ffb5f`.
The reader also checks the events, tempo and generated-note receipt, so rehashing
a changed velocity, tempo or bitmap cannot make an incorrect export pass.

## Retained verification

The producer retains the exact source closure, PE/input binding, ordered raw UIA
JSONL, current E04 metrics, immutable Book measurements, original source/index
bytes, the application's MIDI file and two actual 880 × 520 window captures
(Review and D02 Preview). The Linux reader checks those retained bytes without
running Windows. The output directory belongs beside the prepared `bin` directory.

```powershell
python -B rust/baseline/tools/document_game_export_window.py `
  $exe $bank $output $commit $inputs
```

```bash
python3 -B rust/baseline/tools/document_game_export_receipt.py "$output" "$commit" --output "$receipt"
python3 -B -m unittest discover -s rust/baseline/tools -p test_document_game_export_receipt.py
```

The controls use explicitly artificial UIA replies and pixels plus a frozen
basic-exercise MIDI fixture. They test the reader and execute the producer's
actual route methods with replaced platform I/O. They are not substitutes for
the retained Windows run and readback of the same commit and executable.

This route covers one original-tempo, measured, executable Review and one
new-file Game MIDI export. It does not claim slowdown confirmation, reliable
input mode, manual timing, replacement of an existing Game MIDI, stale source
races, arbitrary songs, or completion of the whole specification.
