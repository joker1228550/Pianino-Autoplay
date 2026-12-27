# Calibration output ownership

The calibration page keeps the audio worker and its `JoinHandle` until the
worker has exited. Cancel immediately revokes cue requests and closes the
request channel, including when the worker is idle in `recv`. The owner
retains an in-progress endpoint open, cue write, or native stream teardown.

The UI never waits for a live worker. Timer and ordinary window-message
polls join only a completed worker. A new calibration, profile check, source
replacement, transport Start or resume, Assist preparation, learning Start,
and updater handoff remain blocked while that owner exists. Ordinary pause
and Stop remain available. The Review page shows the pending output check;
Apply and Repeat cannot be invoked by mouse or accessibility until it ends.

Switching to the skill assessment first checks layout and source eligibility.
An unavailable assessment leaves the running calibration untouched. An
eligible explicit request queues opening the skill page after the old audio
worker is joined. The full availability check runs again at that point and
does not start an assessment automatically. Keyboard, mouse, and accessibility
use the same handoff eligibility.

A probe's queued output identity is insufficient to restore or save a
profile. The probe must finish successfully, including stream destruction.
A teardown panic after publishing the identity refuses the result.

Cancellation is the existing typed output cancellation outcome. A real
endpoint or cue failure remains a failure even if cancellation happens at
the same time, or its error text happens to say that a test was cancelled.
The existing `.pnfault` sidecar receives only closed operation/reason codes:
calibration output, open failure, stream failure, timer failure, or worker
panic. Paths and raw exception text do not enter that durable record.

Ordinary close retains its intent until the worker is joined and then runs
the complete normal window-close path again. A refused updater close does
not cancel or modify the active draft, create an ordinary exit, or erase an
already pending user close. The final post-message-pump drain joins the worker before finishing
the diagnostic journal. The worker destructor provides the final ownership
fallback; normal UI transitions never destroy a live worker.

The focused tests use gated in-process output adapters. They cover delayed
open, late failure and panic, a real submit failure racing cancellation,
idle receiver wakeup, delayed stream destruction, profile preservation, and
ordinary versus updater close. Three isolated native tests also use a real
App with a hidden owner window and an unscheduled Player to exercise Start,
pause/resume, Stop, Assist and learning admission, deferred assessment, and
Review mouse/accessibility controls. They verify worker lifetime, fault
integrity, and admission. They do not establish physical loudspeaker latency,
the selected user endpoint, or a human calibration result.
