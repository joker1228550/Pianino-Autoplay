# L05 queue operation ownership

The library queue remains a separate listening session. Its selected row,
viewport and keyboard focus are independent of the active composition. Leaving
L05 for the parent library preserves listening; closing the owning library ends
the queue and saves its actual source position. Studio's open document, edits,
undo history and playback position are not replaced by queue listening.

## Adding the selected library compositions

Select compositions in My Music, then open Queue. L05 shows the number selected
in the library and provides the approved `L05.A016` **Play next** and `L05.A017`
**Add to end** commands. These commands use that library selection, independently
of the row selected inside the queue. Return to My Music to change the source
selection, then reopen Queue.

Play next inserts the selected group immediately after the currently playing
composition, or at the beginning if there is no current composition. An existing
queued composition moves with its personal speed; the current composition stays
in place. Add to end appends only compositions not already queued. Repeating an
append with no new items performs no queue write.

Both commands preserve the queue's selected row, keyboard focus, viewport,
current composition, source position, pause/play state, repeat and shuffle
preferences. They never start playback. Source IDs, content digests, the library
revision and the captured selection must still match; a changed library,
changed source selection or stale accessibility request is refused before
writing. Saving remains a single checked queue transaction.

## Retained work and cancellation

Each Deck owns two serial read lanes: one for selected playback and one for
duration information. A lane has one executing operation and one replaceable
pending request. Cancellation revokes the reply immediately, while the actual
thread remains owned. Stop cancels preparation and any prepared-but-unstarted
result. A cancelled filesystem call may finish later; its successful value has
no permission to start playback or publish duration data.

Stop retires the private Player without its timed destructor running inside a
window callback. A replacement Play/Next/Previous request waits for that actual
output to finish. Only the latest requested candidate is kept. Source reading
for the next playback starts after the prior reader and output have exited.
The independent duration scan may continue; it owns no audio authority.

A committed saved-queue replacement carries the same lanes, output retirement
and failure journal into the new Deck. It does not abandon a worker or write
the old listening cursor over the newly committed queue. Read-only saved-data
refresh still cannot replace a visited or busy queue.

## Publication and native message order

The current request has a checked generation. A prepared Track also identifies
the library ID, digest, personal speed, bank instance and tone used to calculate
its timing. The output admission checks those values before creating a Player.
Changing selection alone does not invalidate an already requested composition;
changing the requested source, its speed or sound does.

The native dispatcher reaps completed owners before dispatch, without starting
sound. Queue timer processing collects the prepared Track. Playback admission
runs after the current message has applied Stop, focus loss or close intent.
A result that was ready immediately before such a message cannot briefly start
sound ahead of cancellation. An ordinary close request revokes queue playback
before other close guards can defer the window's exit. An updater refusal does
not become an ordinary deferred close.

Natural completion schedules the next candidate once. It still waits for the
completed Player's output teardown. A late teardown failure cancels this
automatic transition; a newer independent explicit Play/Next remains the
user's distinct request. Errors never masquerade as a successful natural end.

## Library close and other outputs

Library close cancels both read lanes and retires its private output, then keeps
the Panel while those owners finish. The message loop remains responsive;
ordinary polling only joins threads already known to have exited. Closing
library controls and stale UIA actions cannot launch new work. Studio
Start/Resume, external source consumers, assessment and update admission see
the retained queue ownership. Ordinary Pause and Stop keep their usual routes.

Opening a library composition for game preparation may need to wait for this
close. Its deferred navigation carries the exact library ID and digest and is
rechecked after the Panel is removed. It never starts game performance. Window
shutdown discards this navigation intent.

## Durable failure and terminal cleanup

A decoder error, identity failure or worker panic is recorded independently of
the success reply. Dropping an obsolete receiver therefore cannot erase the
actual failure. Explicit cancellation is neutral. A late reader failure does
not replace a newer view's text. Output errors and panics are inspected only
after the real Player thread has joined, and reported once.

The content-free diagnostic sidecar reserves operation 20 for queue preparation
and operation 21 for queue output. Preparation retains read/decode,
preparation, source-verification, publication and panic stages. Queue output
allows stream failure or panic only. Filenames, source bytes and exception text
are not passed to the sidecar.

After the native message pump, terminal cleanup drains both lanes and the
private Player before the final diagnostic snapshot and Logger completion.
Deck destruction has the same retained-handle fallback. Persistent idle lanes
sleep and do not cause polling by themselves.

## Verification boundaries

Portable regressions hold real read threads at deterministic channel boundaries
and use the existing simulated Player. They cover cancellation, replacement,
stale success refusal, typed decode/identity failure, shutdown, exact queue
bytes and playback admission against changed source/speed/bank/tone.

Eleven queue cases are registered in the exact native runner: six ownership tests
and five isolated HWND/application routes. Native routes check ready-result
ordering for Stop/focus/close, retained library close with both reader and
output, automatic transition refusal on teardown failure, and a terminal
diagnostic sidecar containing the late queue-output fault. An ignored or
zero-match native test cannot be accepted as a pass. Cross-compilation checks
Windows types; it does not execute the native cases.

The additional native route exercises both library-selection commands using
keyboard traversal and accessibility, including duplicate append and stale
selection refusal. The external L05 proof independently reads the saved queue
after empty-queue append, duplicate append and insertion, together with the
published controls and retained source files.

These tests use only local basic fixtures and controlled output workers. They
do not replace real Windows audio-device, timing, long-run resource or physical
game acceptance.
