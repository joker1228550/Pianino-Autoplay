# Native game Assist coordinator

The R2 semiautomatic performance action opens `Pianino.Neon.Assist.Game`.
`Training::game` builds a new measured Session from the immutable source and the
selected skill; it never consumes or changes the local practice attempt. Fixed
levels and adaptive ceilings share the same all-five physical admission proof.
Game tempo is exactly 100%, with three seconds of transport lead-in in the UI.
The smaller native fixture uses a 300 ms lead-in to keep its execution bounded.

## Ownership and actual start

The modal prepares on a cancellable worker. A chosen target is a retained
HWND/TID/PID identity, not a title lookup at dispatch time. An explicit review
and authorization move the exact prepared `GameAttempt` into `assist_live::Job`.
Studio does not activate the target. The existing no-activate strip exposes
Start, Pause/Resume and Stop; there is no game-seek command.

The coordinator acquires the existing P09 independent helper in music-only
mode. The helper alone sends accompaniment through the existing ledger. A
separate `WindowsObserver` retains keyboard provenance and focus continuity.
Before start the coordinator drains observations; after `Owner::start`, only
Owner consumes the event queue. Transport commands read a fresh nonconsuming
snapshot. Logical keyboard state is only an admission veto for already-held
keys; it never scores a note or establishes physical provenance.

Ctrl-bound transport commands are refused for this route before arming. This
avoids treating the modifier as simultaneous musical authority. Users can
choose plain commands such as F2/F3/F4 or use the strip. Other playback routes
retain their existing bindings. Transport hotkeys currently use the shared
held-state sampler; a complete physical pulse between samples can be missed.
Musical scoring consumes the full bounded event stream.

## Pause, feedback and termination

`GameCue` exposes only the current committed human onset and its unresolved
pitches. Reading it never advances score or the transport clock. Partial
chords remain visible; accompaniment cannot become a human cue or hit. The
scorer retains a forward cursor instead of scanning the entire chart on each
render.

Pause consumes events through the command, freezes the frame and releases
owned accompaniment. Resume requires released physical keys. A refused resume
still records the consumed event watermark, so an ordinary paused tick cannot
misdiagnose those consumed events as a lost stream.

Stop, active focus loss, worker failure and window close all stop the same
coordinator. Its final result requires the helper's accepted-key cleanup, final
recovery-marker acknowledgment, observer unhook/join and coordinator join.
`Drop` joins before reading the final snapshot. Missing acknowledgments remain
unconfirmed; a finished local schedule alone cannot publish Completed.

## Verification and scope

The ordinary R2 route opens the native modal through the existing UI action,
visits all six choices, checks the exact counts and original tempo, cancels,
reopens, and verifies that the local attempt, source and profile remain intact.
Its CI profile has no game selection and cannot arm an actual target.

The separate `assist_native_probe` creates its own two Windows target processes.
It exercises the actual hook, nonconsuming snapshot, injected-event exclusion,
permanent focus-return refusal, adaptive pause/resume/completion, fixed
completion, Stop, focus loss and Drop while accompaniment is held. It uses
two original synthetic notes and never selects a user's running game.

The detached Python reader checks raw edges and timestamps, zero physical
scores, paused frames, ordered transitions, final key state, the actual
`PNP09S01C` file bytes, executable/source binding and the outer process exit.
The same reader runs on Windows and Linux without executing the retained PE
on Linux. Failure artifacts are retained; none can produce an accepted kit.

These are software and owned-window checks. Real device/game acceptance,
audio/VAC, anti-cheat compatibility, long-duration behavior, the larger
fixed-chart fallback, game report persistence and the remaining full-TZ ledger
are not established by this implementation. The initial fixed route still
uses the conservative 100,000-note all-five proof rather than the separate
larger fixed fallback. The observer's Windows hook operating limits remain
documented in [assist-game-observer.md](assist-game-observer.md).
