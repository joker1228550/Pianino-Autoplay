# C29: narrow Studio USER entry window

Status: implementation and 73 entry/boundary controls plus four unchanged strict-reader controls passed. Actual Studio observation remains pending. The successful serialized allocation/return fixture and successful continuous-entry fixture retain their own evidence and scope; this new application diagnostic is not accepted merely because those controls passed.

## Exact product and inputs

The diagnostic uses the completed Windows matrix artifact `18056042900`, run `52307798879`, at product commit `97ab9ad115e12b539f5f439b04c9e4e1a8e751a3`. Original ZIP size is 13,373,688 bytes and SHA256 is `038731afad7dd9927065142f3e7fb9b7dda9b0696ab98e298be403078c3ace55`. The retained matrix `pianino-neon.exe` is 13,910,528 bytes, SHA256 `3782a83f7d3c7181caeef9eb3d500a262d6fc5cd5eaafd3a00b2193cb1a69b34`; `pianino-profile.exe` is 7,393,792 bytes, SHA256 `ab920f0e36d2c1b3cab0c056993bec90fc0101645fa3e67f34be5e67d3900d48`.

These are matrix PE identities. They do not stand for the separately executed M0 binary or delivered Portable. `t34_user_boundary_input.json` pins both files, the source commit, compiler scope and the complete 916-file matrix Rust source inventory. Preparation compares every actual artifact source with the observer commit and current checkout, retains the original compiler/commit evidence, and copies only the two pinned executables. It requires a fresh unlinked output root before any write. A later main commit containing different Rust source must refuse this old matrix PE; matching only the UI source or executable size is insufficient.

The workflow downloads only the named completed matrix run with `actions: read`, reconstructs the existing source-only R2 assets and pinned loader, and uses the existing draft-transfer input binder. It performs no product rebuild, music retrieval, package publication or main-branch update. Its dedicated verification branch and concurrency group leave other native runs alone.

## Aggregate boundary and unchanged acceptance

The new `BoundaryCycles` subclass retains the original short `Cycles` workload: one launched Studio process, all fifty actual closes, the original two-client transition at cycle 26, 150 ms settled samples, command bounds, deadlines, owner/stale-close guards and exact strict resource screen. The three strict workload/reader/resource source files are pinned byte-for-byte. The wrapper changes none of them and does not override count, settling or acceptance.

Immediately before the original `client.finish()` after cycle 25, the observer retains the actual process handle, creation FILETIME, image hash and main-window TID, records the existing strict resource sample, attaches CDB and arms the same four qualified hardware entry bodies. It records an additional direct process-resource baseline after arm. All probes remain armed through client exit, new-client creation and the first complete cycle 26. After that sample, the debugger disarms all probes, records its final event counter, loaded-module and thread inventories, and detaches. The remaining original cycles still run and the original application closes normally.

The native wrapper propagates a completed strict resource refusal. The independent entry reader uses the existing `diagnose=True` path only to validate and preserve the actual complete strict PASS/FAIL; a separate workflow step always runs the original strict reader without this option. A successful diagnostic readback therefore cannot turn resource growth into acceptance.

## Evidence and cleanup

The retained data contains the complete CDB stdout, exact transmitted command bytes and QPC timestamps, actual enabled hardware slots/export queries, final event count, source bindings, all four original boundary resource samples, additional owned-process samples, process birth/image/main HWND/TID and observed thread/module inventories before and after capture. The wire contains only arm, resume, final disarm and detach. An API event preserves its original complete byte span, numeric PC/SP/arguments/stack return address and full physical stack. Missing/partial events, counter gaps, software-breakpoint substitution, unknown stacks, unknown recorded TIDs, overlapping/changed spans or failed cleanup refuse validation.

The final debugger-command frame may be preceded in the pipe by a pending automatic entry. Its saved frame starts at its actual complete BEGIN line; all preceding bytes remain unchanged in full stdout and are independently parsed. On failure, both retained processes receive termination before either wait, so a pending debug event cannot leave ordinary UIA cleanup waiting for a paused process. On the ordinary path, debugger detach finishes before Studio's normal close.

## Deliberate interpretation limits

The aggregate interval is known. Asynchronous pipe delivery does not establish per-subphase API timing, so the reader does not assign an entry to client exit, client construction or first-cycle work individually. A zero-entry result means only that this limited observer recorded no entries. It is never proof that an API was not called or that no USER allocation occurred.

The four selected APIs remain `CreateMenu`, `DestroyMenu`, `CreateAcceleratorTableW` and `DestroyAcceleratorTable`. The product's `CreatePopupMenu` and WinEvent hooks are outside coverage. Arbitrary concurrency, threads created during capture, numeric thread/handle reuse and complete API coverage remain unqualified. Both observed TID sets and their differences are retained even for zero entries; they can include debugger-intervention threads and are not retained thread lifetimes.

Studio callers may belong to system DLLs. The new explicit reader validates numeric caller and stack addresses against the retained loaded-module ranges, rather than applying the fixture-only caller-in-EXE rule. Resolved module names are labelled **bookend candidates**: a load/unload/reuse entirely between the two inventories is not excluded. `module_lifetime_at_entry_proven` and all return/allocation-attribution flags remain false. Displayed stack symbols are preserved as text; a nearest export is never promoted to an exact caller function.

`lm o` requests loaded modules only, following [Microsoft's command documentation](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/lm--list-loaded-modules-). Thread parsing preserves native hexadecimal PID/TID values and decimal debugger indexes, with the documented [thread-status syntax](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/---thread-status-). An unknown or frozen status is refused.

Two independent source reviews covered input preservation/provenance and pending-debug-event cleanup/raw ordering. They resulted in the fresh-output guard and explicit bookend module-lifetime limit. The old qualified native fixture, original entry generator and original strict reader remain unchanged. Native Studio evidence is still required.

Local provenance check: the original 13,373,688-byte matrix ZIP was CRC-checked and safely extracted, then the actual preparation and separate `verify_origin` readback succeeded for both executables and all 916 Rust source files. `matrix-input-check.json` records this check against base `89780ca`; it does not execute either PE or claim native acceptance. The private candidate also reran the same 73 USER controls and four strict-reader controls successfully.

## First native boundary run and reader repair

Run `52315994154` at `3d9fd611555780e7429a8908e1cd640302c909e7` completed all 50 cycles with Studio/debugger exit 0 and no cleanup errors, and preserved the original strict resource failure. The boundary reader failed independently on a startup CDB disassembly line misclassified as a module row. Original raw data, failure logs and empty readback are retained in `native-52315994154`; full ZIP and both PE files are retained at the exact workspace locations in its manifest. The new narrow parser repair and 79-control checkpoint are recorded in `repair1`. Neither the original failed reader nor a raw zero event counter is promoted to qualified API absence or resource attribution.
