# C7 · actual native Windows lifecycle tests

Exact source `277ac355ce84a5cb47f67508db4eb560b25af2fa`, run
[51957143574](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51957143574),
job `160641927948`, artifact `17915182718`.

All ten exact tests ran in separate Windows processes: each **1 passed,
0 failed, 0 ignored**, exit0, no timeout. Eight source-ignored regressions
were explicitly selected; the intentional worker panic remained a joined
successful regression. The [independent review](independent-review.json)
verified all 1110 exact Git source records, 17 ZIP members and their extracted
bytes, both native AMD64 PE32+ binaries, build outputs, names and test logs.

[Manifest](manifest.json) records retained bytes and raw/compressed digests.
`readback.raw.json.gz` preserves the original CRLF bytes; `readback.json`
is an LF view for Git. The original artifact contains both executables.
No physical input/sound, general UI, owner or full-TZ acceptance is claimed.
