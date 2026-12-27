# Catalog operation ownership

Catalog search, selected-card preparation, private audition and explicit file
publication keep their actual thread handles until the operation finishes. The
selected card, the open Studio document and the download queue retain separate
owners.

## Cancellation and navigation

Cancel revokes publication immediately. It does not drop a live thread handle.
A later search or card preparation waits for the preceding owner to finish;
two material preparers cannot run concurrently. Returning from the catalog
cancels its read operations, stops its private audition and keeps the closing
panel responsive while it polls completion. A requested local-file import
continues only after catalog closure has completed.

Starting another search, preparing another card or accepting a captured page
is rejected while the panel is closing. Completed obsolete work cannot replace
the new card, cache, history, destination, Studio document or visible message.
An explicit material write is never cancelled midway: it keeps its captured
bytes and destination until actual publication or failure is known.

The catalog uses explicit private-player shutdown APIs rather than invoking
the general player destructor inside a UI callback. Retirement revokes starts,
clears any count-in and requests worker exit without waiting. The panel retains
idle, playing and paused audition owners until their actual threads finish.
Replacing an audition prepares the next private player first, retires the
previous owner and starts the requested replacement only after the old output
owner has exited. Stop, focus loss or catalog closure cancels that deferred
start. The ordinary Studio player and its existing teardown behavior are
unchanged.

## Errors and diagnostic scope

Search cancellation retains its typed `Cancelled` result. Preparation adapts
only the existing exact cancellation outcomes from the legacy helpers; a later
cancellation token cannot reclassify an observed decoder, preparation or storage
failure. A panic remains a separate terminal result. If an obsolete operation
fails, its failure is retained without replacing the new operation's message.

The existing `.pnfault` sidecar receives closed operation/reason pairs for
catalog search, preparation, private audition and publication. Paths, URLs,
composition titles, exception text and source content do not enter those records. Failures are
recorded once when the actual handle is joined. Cancelling an already failed
preparation does not replace its message with a successful cancellation notice.
An endpoint-open error returned after cancellation remains a real failure. A
successfully opened but retired stream is released without starting output.
A library directory that has not been configured is a benign unavailable destination;
an attempted read of a configured library that fails remains a preparation
fault, including after cancellation. A later card keeps its own visible state.

## Application and updater closure

An ordinary window close is remembered until catalog workers finish. The outer
window procedure then retries the full `WM_CLOSE` route outside App and UIA
borrows, including unsaved-document checks. If another guard refuses that retry,
the catalog returns to its normal idle state. A rejected updater close creates
no later ordinary close; an earlier independent user close remains owned.
The same polling boundary handles timer and ordinary window messages. If the
timer fails or stops, a later ordinary message still completes the closed panel
and consumes a pending local import once. An explicit whole-window close
supersedes that local import and continues through the window's own guards.

The final application drain joins catalog workers after the native message pump
has unwound and before the terminal diagnostic snapshot and Logger completion.
Panel and material destructors retain the same ownership guarantee as a fallback
for early teardown. Normal UI callbacks only join handles already known to have
finished.

## Verification and limits

The added deterministic tests hold real threads at explicit channel boundaries.
They cover cancellation, retained handles, late success, true late failure,
panic, stale-card isolation, updater refusal, ordinary-close replay, queued
preparation, idle/playing/paused audition retirement, replacement handoff,
Stop/focus cancellation, delayed endpoint-open outcomes, timerless completion,
final join, and exact bytes published by a retained writer. No test downloads
music or requires live catalog access.

These controls exercise the Windows product owner code with local inputs. They
do not replace live catalog interoperability, physical output-device checks,
the original resource criteria or full application acceptance.
