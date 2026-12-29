# C38: explicit CI inputs and connected-library stock provenance

Audit base `77f4995`, canonical base `c93ead5`. The current composed diff selects
37 canonical push workflows and 6 isolated C38 workflows. There are no
`workflow_run` triggers. MusicNet mirror / URMP sample own-path triggers do not
match; MusicNet expanded, recorded-scope and corpus-freeze require unrelated
verification branches. No workflow was disabled, no path gate was weakened.

The audit found an implicit playlist request in 10 direct preparations and the
shared pinned-source action used by Models and M0. Those calls now explicitly
select `prepare-source-only`. Its flag travels through every existing overlay to
Release3180, whose requested roles become exactly `('source',)`. The source-only
and cache refusal controls retain generated inputs and mock network transport.

M0 separately opts into the **one exact provided project archive** already read
through the authorized connected Google Drive library. The new manifest binds
the file ID, 28,178,973 bytes, SHA-256 `97111719f7c29e8f6d9d6c4f9dd4e34ca0979df6f800d22a09095d0f35694220`,
180 ZIP entries and the independently obtained library receipt. The preparer
accepts no general URL or alternate ID, verifies bytes and CRC before exclusive
publication, preserves existing files, and marks preparation as **not corpus
acceptance**. The receipt contains metadata only. Musical bytes and authenticated
file URLs are not committed. The existing bounded same-ID transport is used
only after this exact authorization is validated; local checks used only the
already materialized authorized local copy, without network access.

The original `profile_corpus.py` and `portable_stock.py`, their 128-score checks,
and M0 gate dependencies are unchanged. The actual supplied archive passed the
unchanged corpus input reader: **128 exact source hashes**, 42,838,423 score
bytes. Preparation does not claim execution of Windows migration or Portable.

Before the repair, the new command controls rejected **11 implicit preparation
calls**. Afterward: **26 tests PASS** (3 workflow command controls, 10 source-scope,
6 cache and 7 provided-input refusal/publication controls). Raw logs and the
local input receipt are retained here. No Rust product file was changed.

## Canonical push selection

Each row gives one actually changed matching path; all use the canonical
`implementation/neon-studio-20261207` branch condition. The script-level input
classification is separate from the trigger. Browser URLs are rewritten into
owned loopback fixture origins; ordinary corpus diagnostics in the Rust matrix
run only self-tests with generated/mocked inputs.

| Workflow | Matching changed path | Inputs after repair |
| --- | --- | --- |
| `pianino-assist-phrase-budgets.yml` | `rust/crates/preview/src/practice/session.rs` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-assist-preferences.yml` | `rust/crates/neon/src/training/setup.rs` | source-only preparation; existing repository/generated fixtures |
| `pianino-attempt-review-focused.yml` | `.github/workflows/pianino-attempt-review-focused.yml` | source-only preparation; existing repository/generated fixtures |
| `pianino-browser-cache.yml` | `.github/workflows/pianino-browser-cache.yml` | source-only preparation; existing repository/generated fixtures |
| `pianino-c36-state-preservation.yml` | `.github/workflows/pianino-c36-state-preservation.yml` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-calibration-focused.yml` | `.github/workflows/pianino-calibration-focused.yml` | source-only preparation; existing repository/generated fixtures |
| `pianino-compact-context.yml` | `rust/crates/neon/src/win.rs` | source-only preparation; existing repository/generated fixtures |
| `pianino-current-bundle-focused.yml` | `.github/workflows/pianino-current-bundle-focused.yml` | source-only preparation; existing repository/generated fixtures |
| `pianino-draft-transfer-focused.yml` | `.github/workflows/pianino-rust3187-reference.yml` | source-only preparation; existing repository/generated fixtures |
| `pianino-editor-focused.yml` | `.github/workflows/pianino-editor-focused.yml` | source-only preparation; existing repository/generated fixtures |
| `pianino-game-assist-supervisor.yml` | `rust/crates/preview/src/practice/session.rs` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-game-assist-ui.yml` | `rust/crates/neon/src/session/attempts/work.rs` | source-only preparation; existing repository/generated fixtures |
| `pianino-help-focused.yml` | `rust/crates/neon/src/canvas/shortcuts.rs` | source-only preparation; existing repository/generated fixtures |
| `pianino-help-lifetime.yml` | `rust/crates/neon/src/win.rs` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-k01-search.yml` | `rust/baseline/tools/recognition_window.py` | source-only preparation; existing repository/generated fixtures |
| `pianino-learning-choice.yml` | `rust/crates/neon/src/training/setup.rs` | source-only preparation; existing repository/generated fixtures |
| `pianino-learning-entry.yml` | `rust/crates/neon/src/runtime.rs` | source-only preparation; existing repository/generated fixtures |
| `pianino-models-focused.yml` | `.github/actions/pinned-public-source/action.yml` | source-only shared action |
| `pianino-p09-focused.yml` | `rust/crates/neon/src/win/game/acapella/preview.rs` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-piano-roll-focused.yml` | `.github/workflows/pianino-piano-roll-focused.yml` | source-only preparation; existing repository/generated fixtures |
| `pianino-recognition-output-focused.yml` | `.github/workflows/pianino-recognition-output-focused.yml` | source-only preparation; existing repository/generated fixtures |
| `pianino-rehearsal-take.yml` | `rust/crates/neon/src/runtime.rs` | source-only preparation; existing repository/generated fixtures |
| `pianino-rust-deployment.yml` | `rust/baseline/tools/recognition_window.py` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-rust-owner-abandon.yml` | `rust/baseline/tools/recognition_window.py` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-rust-owner-dirty.yml` | `rust/baseline/tools/recognition_window.py` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-rust-owner-handoff.yml` | `rust/baseline/tools/recognition_window.py` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-rust-owner-return.yml` | `rust/baseline/tools/recognition_window.py` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-rust-setup-download.yml` | `rust/baseline/tools/recognition_window.py` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-rust-setup-resume.yml` | `rust/baseline/tools/recognition_window.py` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-rust-setup.yml` | `rust/baseline/tools/recognition_window.py` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-rust3187-reference.yml` | `.github/actions/pinned-public-source/action.yml` | source-only shared action; explicit bound provided stock only in M0 |
| `pianino-rust3187.yml` | `.github/workflows/pianino-rust3187.yml` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-studio-accessibility-focused.yml` | `.github/workflows/pianino-studio-accessibility-focused.yml` | source-only preparation; existing repository/generated fixtures |
| `pianino-uia-generation-current.yml` | `rust/crates/neon/src/win.rs` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-update-settings-focused.yml` | `.github/workflows/pianino-update-settings-focused.yml` | source-only preparation; existing repository/generated fixtures |
| `pianino-updates-lifetime.yml` | `rust/crates/neon/src/win.rs` | existing repository/generated fixtures or bound existing project artifacts |
| `pianino-versions-proof.yml` | `.github/workflows/pianino-versions-proof.yml` | source-only preparation; existing repository/generated fixtures |
