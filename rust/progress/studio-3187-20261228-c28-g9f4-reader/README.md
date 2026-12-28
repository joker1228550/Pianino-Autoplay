# C28 · independent G9F4 and game archive reader

Date: 2026-12-28. Base: `c9b2f5b5138c1e5de17f6c275d8014134b548c3d`.

## Change

The current candidate reader admits **G9F4 only**. G9F3 decoding and its original mutation controls remain available through explicitly named historical functions; they cannot admit a current native candidate. Existing PNREVIEW1/2/3 encodings remain unchanged. PNREVIEW4 requires GameAdaptive mode 5 and virtual keys, preserves signed pre-source interruption positions, and allows contiguous phrase decisions within the selected ceiling. Rehashed version/mode substitutions are rejected.

The native reader now covers nine actual child lifecycles: the eight established fixed cases and one adaptive completion. Each case reads the retained Prepared packet, exact G9P1/G9P2 source payload, original MIDI/project/input identities, canonical PNRPLAN1 variants, raw concatenated child Progress packets and final packet. The adaptive result may select only an admitted mask for each original phrase. Source geometry, windows, mapping, timing, initial frozen prefix, expected Human count and program-edge totals are checked independently. The initial canonical plan digest remains bound to Prepared. Per-phrase program capacity and maximum Human count must match the retained preparation.

Actual child cues are compared to the final immutable admitted prefix at the child's committed musical positions. The reader neither advances the playhead nor reconstructs a cue from a parent wall clock. Future total changes are checked against the finite set of admitted phrase variants. The adaptive horizon is bounded by 4.25 seconds plus the protocol's five-frame conservative integer-rounding envelope. Completion still requires every actual Human attack resolved, exact delivered/processed totals, no skipped/restored output, no remaining keys, and confirmed durable cleanup. Fixed cancellation/focus-loss/watchdog distinctions and the exclusion of local records remain intact.

The supervisor workflow runs the new archive controls before compiling, hashes the new reader/test and archive submodules, and triggers on the relevant Assist/MIDI/fixture sources. Its coordinator and payload gates now require the exact 15 and 9 current Rust test identities; the G9F4 gate requires exactly 16 protocol tests. This closes an otherwise earlier CI failure before the new native helper route.

## Local verification

- Eight independent archive format unit tests passed, including all truncations of a new signed adaptive archive.
- Existing attempt-review reader self-test passed all 93 negative controls and retained the original golden archive SHA-256.
- G9F4 reader passed 5,075 malformed, truncated, mismatched-context or lifecycle controls; all six cue states were exercised.
- Source/payload/plan-variant/cue controls passed 41 additional rehashed or semantically forged cases.
- Historical G9F3 controls remain separately labelled: 16 malformed frames, 204 final truncations, 14 detailed-journal corruptions and 1,160 detailed-final truncations.
- Four changed Python modules parsed. Exact coordinator/payload/protocol test-name sets matched the Rust source. `git diff --check` passed.

`local-validation.json` records commands and source hashes; adjacent logs contain the full results. These are local reader controls. **Native adaptive execution and product acceptance require the integrated Windows candidate run; this journal does not claim either.**

## Parallel repair observation

The separately published repair commit `c9b2f5b5` completed its saved-take Windows job successfully (run `52291359744`, job `161715447763`). Root retained and independently re-read that artifact. M0 run `52291359980`, job `161715448579`, remained active in the actual Neon client route at the last observation, with no failed steps. Those observations belong to the published repair candidate, not to this still-unpublished G9F4 change.

## Entry dispatch follow-up

The read-only audit caught that the retired helper-flag route listed only v1/v2 after moving the current protocol to v4. The production owner added the v3 refusal and a dedicated protocol regression. The independent current guard already requires v3 to exit with code 2 before UI startup; its exact Rust allowlist now includes that regression (16 protocol tests).
