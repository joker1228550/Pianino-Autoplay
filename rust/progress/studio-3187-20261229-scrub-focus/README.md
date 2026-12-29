# Studio seek: cancel mouse capture when keyboard focus leaves

This is a separate follow-up to C40, prepared on local `48e5de8a` without
changing the current C40 candidate or its proof. The C38 registry still marks
T13, T14 and T33 partially accepted. No acceptance criterion is changed.

## Defect and scope

Start dragging the ordinary studio seek bar, then move keyboard focus to an
owned child/window without changing mouse capture. `SetFocus` delivers
`WM_KILLFOCUS`. The previous `playback::scrub` combined that message with
`WM_CAPTURECHANGED`: both cleared `scrub_frame`, but neither released capture.
The later `WM_LBUTTONUP` then saw no drag and could no longer release it.

The actual route calls `playback::scrub` before the other studio panels while
a drag is active, and again at the ordinary transport boundary. Its focus
branch returns `false`, so the rest of the existing focus-loss processing
still runs. `source::stop` only stops a private audition; neither it nor the
remaining focus route releases mouse capture.

The fix releases capture on focus cancellation only if this HWND still owns
it. The same ownership check protects ordinary cancellation and mouse-up.
`WM_CAPTURECHANGED` only clears local drag state and cannot release the next
owner. All native release calls occur after `scrub_frame` is cleared, including
synchronous capture-change callbacks while the outer App is borrowed.

No target/game, P09, persistence, UIA/COM ownership, decoder, timing, waveform
or musical material changes are included.

## Reproduction and evidence limits

`model.py` loads the exact, unmodified production `playback.rs` by Rust module
path. It models the surrounding App, layout and Win32 capture calls. The
model does not execute Windows or claim native acceptance. It makes the
focus/capture contract explicit and also checks ordinary commit, a delivered
capture transfer, and a transfer whose callback could not borrow App.

`validation.json` preserves both executions and the source hashes:

| Observation | C38 source | Candidate |
| --- | --- | --- |
| Capture after `WM_KILLFOCUS` | original HWND remains | released |
| Capture after late `WM_LBUTTONUP` | original HWND remains | released |
| Cancelled gesture changes cue | no | no |
| Ordinary mouse-up commits cue | pass | pass |
| New capture owner survives focus loss | pass | pass |
| New owner survives stale drag after borrowed callback | pass | pass |
| Model process exit | 1 | 0 |

Run from the repository root with Rust 1.88 available:

```sh
python3 rust/progress/studio-3187-20261229-scrub-focus/model.py --source rust/crates/neon/src/win/playback.rs
```

For baseline reproduction, extract C38 `rust/crates/neon/src/win/playback.rs`
to a temporary file and pass that file as `--source`. No baseline production
adapter or backported fix is used. Only an empty local `user32` link archive
and the model's `GetCapture` symbol are needed for the host-side executable.

## Ready native regression

Both ignored tests are in `win::playback::tests` and use the actual
`window_proc` and real owned HWNDs. They use the existing detached App and
idle player. They do not start playback, a worker, device, network operation
or external input injection. Shared `NATIVE_HWND_TEST_GUARD` serializes
activation with the other native fixtures.

- `native_studio_scrub_focus_loss_releases_capture_without_seeking` starts a
  drag through `WM_LBUTTONDOWN`, calls real `SetFocus(child)`, observes the
  resulting focus/capture callbacks, checks that late mouse-up keeps the old
  cue, then proves a fresh drag commits the exact clamped end position.
  Baseline marker: `PN_STUDIO_SCRUB_FOCUS_BOUNDARY`. Expected baseline failure:
  `studio scrub retained mouse capture after focus loss`. Candidate success:
  `PN_STUDIO_SCRUB_FOCUS_RELEASED capture=0 stale_up=ignored next_seek=1`.
- `native_studio_scrub_capture_transfer_preserves_new_owner` transfers capture
  with real `SetCapture(child)`, both normally and while App is borrowed. The
  resulting `WM_CAPTURECHANGED` goes through the real borrow guard; later
  focus loss must clear a stale drag without releasing the child's capture.
  This is a negative control expected to pass on both baseline and candidate.
  Success: `PN_STUDIO_SCRUB_TRANSFER_PRESERVED normal=1 borrowed_callback=1 stale_up=ignored`.

For the C38 native baseline graft, copy `playback/tests.rs` and append only
`#[cfg(test)] mod tests;` to its existing `playback.rs`. Both tests use APIs
already present at C38. Run each exact test in an isolated Windows process
with `--exact --ignored --nocapture`; the baseline failure must be the named
capture assertion after the marker, not setup or a timeout.

Local validation: `cargo fmt --all --check` passed; strict MSVC Clippy for
all Neon targets passed in 46.02 seconds. Both native test bodies compiled.
Windows execution remains pending and is not included in C40 results.

Independent read-only review found no concrete fixture or production issue.
The fixture uses a `STATIC` host with the real production dispatch, rather
than launching the complete Studio application; no physical input or GUI
acceptance is claimed. Published C40 `169d32c` and C38 have identical bytes
for the affected production `playback.rs`.

## Win32 contract references

- [SetFocus](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setfocus)
  sends the focus-loss and focus-gain messages.
- [Mouse input overview](https://learn.microsoft.com/en-us/windows/win32/inputdev/about-mouse-input)
  describes explicit release, replacement capture and cross-thread clicks.
- [WM_CAPTURECHANGED](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-capturechanged)
  also arrives after the owner calls `ReleaseCapture` itself.
