# C23: retained native results and original failures

Published source: `daad5b5519fcecd2eadcc30958911ca19b3bba42`; tree
`4538c2a7a3618cbed253386dc7a46687d936b642`.

- [Main run 52092959835](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52092959835):
  C8 completed all **211** isolated cases; **210 passed, one failed**. The
  original case-20 failure is `native_library_named_modes_open_exact_preparation_without_start_or_profile_write`,
  at `library_mode_tests.rs:209`, asserting `app.game.acapella.is_none()`.
  This remains a failed C8 gate.
- Both new E02 pitch-zoom STA cases passed, including pending/Cancel/Undo,
  stale-provider refusal and the size/DPI geometry matrix. All nine
  source/archive cases passed, including the corrected Sound focus fixture.
  The separate recognition lifecycle reader reported 10/10 native cases.
- [Piano-roll focused run 52092959788](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52092959788)
  built and bound the exact executable/assets, then failed before any editor
  or zoom observation. Its second UIA command invoked `studio.source` without
  opening the R2 `workspace.more` menu. The original `InvalidOperationException`
  is retained; the record has **zero captures and zero pitch-zoom states**.
  A Linux invocation of the unchanged published reader rejected it with
  `roll source/status`. No external E02 success or visual review is claimed.

The archives retain original receipt, source-pin and log bytes. Every C8 case
log, all 1,284 C8 source pins against the published Git objects, and the two
retained C8 binary hashes were checked. The focused input/binary/bank hashes,
raw transcript and all 1,032 focused source-file pins were checked before
changing the local reader. The complete upstream ZIP digests and IDs are in
`summary.json`; executable payloads remain in those original artifacts and
are deliberately absent from this compact repository evidence.

`retained-files.json` records the compact files and archive member hashes.
The original failed receipts are preserved unchanged. Fixes for later
commits do not change the recorded status of C23. Physical input/sound and
full project acceptance remain outside these results.
