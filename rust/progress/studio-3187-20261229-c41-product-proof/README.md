# C41: thirteen-case product proof and required workflow branches

Base: `56e3e3867fae34c25e54d762a53a3e0650824a57`, containing the published C40
composition and the separate studio scrub focus fix. This commit changes the
proof, test marker and workflow admission only. Historical C40 results are
unchanged. Windows execution of the expanded proof remains pending.

## Exact proof contract

`product_integrity_proof.py` retains the exact published C38 baseline
`a73d11e1d5b218ca411c7cdf3dc7c730f8e00ad5`. The existing eleven cases are
preserved and two studio seek cases are appended:

| Case | Expected C38 outcome | Expected candidate outcome |
| --- | --- | --- |
| `win::playback::tests::native_studio_scrub_focus_loss_releases_capture_without_seeking` | Named capture assertion after the boundary | PASS |
| `win::playback::tests::native_studio_scrub_capture_transfer_preserves_new_owner` | PASS, negative control | PASS |

Required totals are **13 cases**, with **11 expected baseline failures and two
passing controls**, and **13 candidate passes**. Both new native cases are
ignored tests selected explicitly with `--ignored` in separate processes.

The focus case binds `PN_STUDIO_SCRUB_FOCUS_BOUNDARY`, the assertion
`studio scrub retained mouse capture after focus loss` in
`win/playback/tests.rs`, and `PN_STUDIO_SCRUB_FOCUS_RELEASED`.
The transfer control now emits `PN_STUDIO_SCRUB_TRANSFER_BOUNDARY` once before
its two transfer branches, followed by `PN_STUDIO_SCRUB_TRANSFER_PRESERVED`
after both succeed. No runtime behavior changes in this commit.

`MODULES` now has four entries, so the baseline adapter changes exactly eight
files: four original parents with test declarations, and four regression
modules. The new playback graft only appends `#[cfg(test)] mod tests;` and
copies `win/playback/tests.rs`. The previous recognition fixture registration
omission remains the only fixture adaptation. No capture helper or other
production fix is backported to C38.

The existing eight reader controls now also enforce the 13-case total,
11/2 baseline split, and eight unique graft paths. The schema identifiers,
artifact names and paths remain compatible. Exact driver/source binding and
the complete ordered case list prevent an old eleven-case receipt from
serving as C41 evidence.

## Workflow scope

Added `implementation/autonomous-cycle-20261229-c41` immediately beside C40
in the push branch lists for these five existing workflows:

- `pianino-c40-product-integrity.yml`
- `pianino-rust3187.yml`
- `pianino-rust3187-reference.yml`
- `pianino-c36-state-preservation.yml`
- `pianino-recognition-output-focused.yml`

All source path filters, jobs, job conditions, artifact paths and schema
names are preserved. Independent review parsed all five YAML files and
verified full structural equality with the base after removing the one
added branch from each list.

## Local validation of the combined composition

`verify_local.py` records exact source and proof/workflow hashes before and
after the requested checks. The original output is retained in `evidence/`.

| Check | Actual result |
| --- | --- |
| Product reader refusal controls | 8 tests, PASS |
| `cargo fmt --all --check` | PASS |
| Strict Neon MSVC Clippy, all targets | PASS, 73.365 seconds |
| Bound source files | 1293, unchanged |
| Bound proof/workflow files | 9, unchanged |
| Validation script | Unchanged |

The exact Clippy command was:

```text
cargo clippy -p pianino-neon --all-targets --offline --locked --target x86_64-pc-windows-msvc -- -D warnings
```

Files `evidence/source-before.json` and `evidence/source-after.json` contain
the complete bindings. `evidence/validation.json` identifies the base commit,
working tree changes, commands, exit codes, durations and raw log hashes.
The source-bound checks include both new native test bodies, but do not
execute them on Windows.

The first preflight stopped before running checks because sparse checkout
omitted `rust/reference/current-playlist-20261218.json`. All five tracked
`rust/reference` files were restored from Git, and the full original input
inventory was retained without an exception or weaker path filter.

Independent read-only review found no concrete case, marker, ignore-flag or
baseline adapter issue. Neither this local validation nor the expanded proof
claims T34, physical audio/input or complete product acceptance.
