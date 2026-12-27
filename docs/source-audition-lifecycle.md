# Source A/B audition ownership

Source A/B audition keeps its original musical contract. Ordinary audition uses
the full supplied arrangement; only an explicit keyboard-training context
projects out percussion. Original MIDI/container bytes and the applied Studio
document remain unchanged. Note, batch, track, archive-stream and text-draft
auditions share one private lifecycle owner.

## Preparation and authority

The UI captures shared project state and explicit sparse edit settings. Track
mixing, batch projection, note projection, stored-stream encoding/decoding and
`Preview::prepare_tone` run on the preparation worker. The existing text editor's
syntax check remains its own operation; this change moves the subsequent
musical preparation off the UI thread.

There is at most one preparation worker, one latest queued request and one
retired private audio owner. Repeated A/B requests replace the queued request;
the next preparation starts only after the prior preparation and retired output
have actually exited. Cancellation immediately revokes publication without
waiting for the worker. The bounded preview calculation is not forcibly
interrupted midway; its result remains owned until the calculation returns.

Each request has a checked generation. Publication also checks the exact shared
project and original-root snapshots, editor semantic revision, source view,
cursor/draft, bank identity, tone and training context. Source mutations and
navigation revoke the request's visible authority before changing a rack,
selection, batch or note draft. Their accessibility actions enter the same
production source command route. View-only scrolling/focus does not apply a
musical change. A reopened document or changed text revision cannot inherit a
previous successful preparation.

Preparation returns data, never a running player. A private player is created
and started only after the result remains current and its previous output has
joined. At native dispatch, completion is reaped before the message, but a ready
audition is admitted after that message's Stop, Escape, focus-loss, editing or
window-close intent. This prevents a finished preparation from starting sound
immediately before the same message cancels it.

## Stop, navigation and other outputs

Stop requests private-player shutdown without invoking its timed destructor in
a UI callback. Polling joins only handles that have exited. The same ownership
is retained for unstarted, active, paused, completed and failed players.

Source editing remains available while an owner retires, including its own Stop
and close routes. Other output owners use the stricter admission predicate.
Studio Start/Resume, learning/lesson starts, Manual, game/Assist, calibration,
sound, library playback, MIDI rehearsal, recognition and catalog audition do not
overlap a hidden preparation or retired source output. Ordinary Pause and Stop
remain available. Updater closure sees preparation and retirement as busy and
does not convert its refusal into an ordinary close request.

The controls and accessibility snapshot distinguish a pending request from an
installed player, keep Stop available during preparation and invalidate old
action tickets when ownership changes. Existing native metrics 43 and 58 still
describe an actually installed player and its actual phase. Read-only metrics
750–753 expose overall source ownership, waiting ownership, actual starts and
request generation; preparation never counts as successful playback.

## Failures and final drain

An actual preparation error or panic is retained even if cancellation arrives
before its completion is observed. Explicit cancelled success is neutral. The
private player is joined before reading its final output error, so a late reset
failure or panic is not lost. Every completed owner reports its fault once.

The content-free diagnostic sidecar uses closed operation codes 17 (source
preparation) and 18 (source audition output). Preparation permits only
preparation failure or worker panic; output permits only stream failure or
worker panic. Paths, note data, source bytes and exception text do not enter the
sidecar. A stale failure remains durable without overwriting a newer draft's
visible message.

Final application teardown drains this owner after the native message pump and
before the terminal diagnostic snapshot and Logger completion. The owner's
destructor has the same retained-handle fallback. Ordinary UI polling never
waits for a live preparation or output thread.

## Verification and limits

Portable regressions hold real preparation threads at channel boundaries and
cover immediate cancellation, late success refusal, late failure attribution,
latest-request queuing, panic retention, final join, unchanged original bytes
and actual simulated private-player cleanup. Existing arrangement/percussion
and before/after passage tests remain in use.

Windows regressions additionally hold a real private output owner, create a
native HWND and call the production source/key routes with repository-owned
fixtures. They cover A/B replacement, Stop/Escape/focus/window-close ordering,
hidden-owner admission, stale draft protection and a real diagnostic sidecar
written after terminal drain. These App tests are explicitly ignored in the
ordinary aggregate run and must execute as exact isolated C6 native cases.
Cross-compilation verifies their Windows types but does not execute them.

No regression downloads music, reconstructs a protected work or requires a
physical output endpoint. Simulated output and controlled lifetime boundaries
do not replace physical latency/audio acceptance or the original resource
criteria.
