# C42: cancel a pending studio scrub before the native file picker

Source base: published C41 `4408668a1547bb922926293d49c708da1eee1ec2`.
The worktree parent `1932926b70c0fcceaf726de7f72b375b73e275df` adds only the
independent C41 readback evidence; its production source is identical.

## Reachable route and narrow change

The supported **extended** keyboard profile binds Ctrl+O to opening a file.
The minimal default profile does not. A user can start a studio scrub, keep
the mouse button down, then use this assigned command. `shortcuts::key`
dispatches `document::request` while `window_proc` owns `APP` mutably.
`ready_to_change` accepts a clean Ready document even when `scrub_frame` is
pending. `GetOpenFileNameW` then changes native focus under that same borrow.
Nested focus/capture callbacks cannot acquire `APP`; Cancel returns without
installing another document. A later mouse-up can commit the retained drag.

`document::change` now cancels the gesture in its accepted `input=None`
branch immediately before `pick`. The shared `playback::cancel_scrub` helper
takes the pending frame before native callbacks, releases capture only when
the studio still owns it, and invalidates the view. Focus cancellation and
the existing unavailable-seek cancellation use the same helper. The capture
transfer branch still clears only the local gesture, preserving a new owner.
The change does not seek, replace the source, start playback or alter dirty
state. The admission checks and direct selected/drop paths are unchanged.

## Test-only native regression, execution pending

Exact name:
`win::playback::tests::native_studio_scrub_cancelled_file_dialog_does_not_replay_late_mouse_up`

The ignored test uses the existing isolated native STATIC host with actual
studio dispatch and a detached idle player. It selects the extended profile,
seeks the idle player to frame 88200, begins a real captured scrub and sends
WM_KEYDOWN through `window_proc`. A thread-local CBT hook observes the owned
`#32770` file dialog and posts its own IDCANCEL. The fixture saves/restores
only that thread's keyboard-state table; it does not use SendInput, an audio
endpoint, a download, inference or external musical material.

The test requires an actual owned dialog, a successful Cancel post and a
native focus callback observed while APP is borrowed. It compares the source
bytes, displayed title, source path, dirty flag and saved flag, then sends the
late mouse-up and compares the actual player phase/frame. Setup failures and
timeouts are not the expected baseline failure.

| Binding | Exact value |
| --- | --- |
| Boundary | `PN_STUDIO_SCRUB_FILE_CANCEL_BOUNDARY` |
| Expected C38 failure location | `win/playback/tests.rs` |
| Expected C38 assertion | `cancelled native file dialog replayed a stale scrub on mouse-up` |
| Completion | `PN_STUDIO_SCRUB_FILE_CANCEL_AFTER source=unchanged cue=unchanged dirty=unchanged capture=0` |

The test calls no new product API. Its C38 adapter needs only the existing
test-file copy and `#[cfg(test)] mod tests;` declaration in playback.rs.
No cancellation implementation or picker behavior is backported. The parent
will include this case in the combined product proof and execute it on
Windows. Native outcomes are deliberately not claimed in this report.

## Actual local evidence

`model.rs` includes unchanged production playback.rs by path. `model.py`
binds that file and document.rs, confirms the accepted call site's ordering,
and selects whether to invoke the real cancellation helper before two
modeled callbacks encounter a held RefCell borrow. The surrounding App,
layout and native calls are modeled. It does **not** execute the file picker,
the complete document route or Windows.

| Host model | Skipped callbacks | Pending gesture | Capture | Actual modeled frame | Exit |
| --- | ---: | --- | ---: | --- | ---: |
| Exact C38 source, before | 2 | true | 0 | 20 → 75 | 1, expected |
| Candidate source, after | 2 | false | 0 | 20 → 20 | 0 |

Both model runs and `cargo fmt --all --check` passed their expected contracts;
the three changed source files were identical before and after these checks.
Strict Neon Clippy passed all MSVC targets in 44.41 seconds, including this
native test body. Its original output is retained; that check's source
binding was captured after completion, not represented as a before snapshot.
The parent performs the final combined-source gates.

`evidence/validation.json` records commands, exit codes, durations, source
hashes and original log hashes. Independent read-only review found no
concrete hook/ABI or baseline-assertion problem. No baseline cross-build was
started here: the clean exact C38 worktree `/tmp/pianino-c42-scrub-c38` was
handed to the CI reviewer for the combined five-module graft, avoiding a
duplicate build. Physical input, physical audio and full acceptance remain
unclaimed.
