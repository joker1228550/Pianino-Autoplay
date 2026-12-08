# Pianino Studio 3.18.0 production integration — native07 candidate

This isolated branch reconstructs the exact released 3.17.10 Source archive plus the reviewed integration overlay. WIP_CHECKPOINT.json and inputs3180.json bind the full source. This remains a candidate, not a release.

Native06 stopped at compilation because C# 7.3 requires an explicit common type for the ToolStrip/Form ternary. This snapshot adds only the reviewed `(Control)root` cast. The language version, tests, layouts, CI contracts and every other source file are unchanged. Native06 executed no product gates, and its failed evidence is retained separately.

The full Windows scope builds the actual application and test solution twice and verifies identical outputs. It requires at least 84 native main/session/viewport checks, 42 overlay checks, 27 MIDI-card checks and 53 Settings/preview checks, followed by the complete retained functional and GUI inventory even when an earlier group fails. The usability contract retains all 18 profiles, 162 page profiles, 180 keyboard cases, 1643 named markers and 1653 required records. A failed callback never passes because a count changed.

Intermediate interface/focused artifacts expose real application screenshots. The final artifact retains original logs, hashes, controlled-fixture evidence and an unsigned runtime. Synthetic owned windows do not prove live-game reception or sound.

Full native regressions, final visual review, package identity, staged signing and genuine 3.17.10→3.18.0→rollback chains with independent default/custom hotkey profiles must pass before release. This workflow does not sign, publish or mutate the stable channel. Separately prepared upgrade/readback workflows are excluded from this checkpoint.
