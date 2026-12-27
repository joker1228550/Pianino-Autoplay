# P04 · measured review inside Learning

The approved R2 **Learning → Review** tab now reads the completed take rather
than starting another exercise through the old Repeat button. Its cursor is
bound to both the current `ProjectSnapshot` and the actual `TakeIdentity`.
Reopening equal project bytes or restarting the take revokes that cursor.

## User behaviour

- The result shows points, played/expected notes, misses and extra attacks.
  The selected event shows expected and actual attacks separately, including
  signed measured timing. Missing timing stays unavailable, never zero.
- All notes and the three ranked problem fragments share the existing musical
  ranking. Previous/next problem and note, first/last note, pointer selection,
  arrows, Home/End and 0–3 operate without seeking, starting or rescoring.
- **Repeat attempt**, **Repeat fragment** and **To exercise** open setup and
  require a separate Start. The whole attempt action remains available for a
  clean take that has no problem fragments.
- A reviewed fragment uses its original source bounds and its relative scored
  clock. Returning restores the original Session, score, events, ownership,
  timing, player, chart and transport position.
- During a repeat of a reviewed take, the existing transport return position
  offers **To original review**. It is disabled while the repeat is running.
  After completion or Stop, it returns directly to the original selected
  problem and note, without restarting either take. It then becomes the
  ordinary **Back to Studio** action again. The restored take retires the
  repeat's retained accessibility controls even when both views use the
  Review tab, so an old command cannot navigate the parent's events.
- The parked review keeps only its document/take identity and navigation;
  the source Session remains the single owner of its measured events. Failed
  exercise preparation does not consume the review. Reopened documents and
  replaced takes cannot acquire that return action.
- Repeating a hand-edited fragment keeps that fragment's actual ownership map,
  speed and count-in after its parent is restored. The prior parent assignment
  cannot silently replace the user's played hand choice. A review repeat is
  an exercise; it does not publish a fixed record.
- The page labels the profile actually used by this take, independently of a
  profile chosen for a future attempt. Save progress and completion remain
  visible in the page status. The ordinary saved-review/history/deletion
  routes remain available through History.

One logical geometry drives painting, pointer hit testing and accessibility.
The timeline is a focusable pane, not an invoking button. Its HelpText gives
the selected event, source bounds and keyboard alternatives. The old material
heading is not painted over the review's result summary.

## Returning to a learning draft

Leaving Learning through Settings, Navigate Studio, Back or Escape parks the
actual Desk inside its owning Training. Returning restores the selected hands,
part, range, cursor, speed, target and count-in. The hidden Desk does not keep
the old modal-panel flag set, so ordinary Studio actions remain available.
If the previous learning control is still enabled, it receives focus again.
Reopening the same Setup range does not reset its restored cursor; choosing a
different range still selects that new fragment.

The parked draft belongs to the exact ProjectSnapshot, TakeIdentity, review
owner and preparation generation. Reopening equal document bytes, replacing
the take or preparing a new exercise invalidates it. Suspending and resuming
retire the previous accessibility revision without invalidating the correctly
owned draft. A retained control from an earlier visit cannot edit the new one.

After a completed or stopped reviewed-fragment repeat, leaving Learning first
restores the original Session and its review bookmark, then parks that original
Desk. Returning therefore shows the parent result and selected problem rather
than a detached repeat. A running repeat is not parked as another live session.
Changing calibration clears the accumulated ladder while keeping the user's
manual exercise settings.

## Full-document output clock

At a slower tempo the existing Player pads the complete output to the scaled
original duration, which includes a bounded release tail. A completed full
take could therefore be rejected by the archive's former clock limit even
though all event positions and score were correct. The permitted terminal
for local Adaptive/Fixed snapshots now follows the actual Player padding.
Fragment and game limits are unchanged. One sample beyond the computed
terminal is rejected. This only fixes storage of the observed completed take;
it does not alter music, event timestamps, score or playback.

## Verification and limits

Focused model tests exercise ownership revocation, navigation without mutation,
clean attempts, clipped clocks and absent measurements. Session/Player tests
exercise exact return and preservation of a hand-edited repeat. Archive tests
cover real Preview padding at 50/70/85/100 percent and reject the next sample.
The independent Python PNREVIEW1 reader has the matching positive and refusal
vectors without calling the Rust decoder.

`learning_review_window.py` operates the ordinary native window on the existing
original nine-note fixture and measured synthetic skill profile. It records
UIA, owned posted input, actual clocked completion, original and clipped events,
two screenshots, stale-provider refusal, whole-attempt setup and explicit save.
`learning_review_receipt.py` independently checks those retained bytes, exact
input/context identity, real .pnreview events and score, and timeline pixels.
Its negative tests refuse substituted inputs, clocks, ownership, measured
values, selection, controls, action boundaries and saved details.
The v2 native receipt added the explicit parent-return route,
its disabled state during playback, the restored problem/note selection and
retirement of that action after returning. It retains a control from the
completed repeat, refuses its invocation after direct return, and checks that
the parent's selected problem and note remain intact. The v3 scenario also
completes a second repeat and navigates through Settings back to Learning. Its
reader checks the original events, score, timing, owner, Problem 1 and cursor 0,
the parked Desk's hidden state, and refusal of the repeat's old control.

The companion learning-hands v2 scenario covers all four draft-return routes,
hand assignment, cursor, 85% tempo, 100% target, count-in, restored focus and
stale-control refusal. A subsequent explicit Assist Apply must create a new
owner and a fresh draft. Seven model tests cover preservation, actual Start,
document/take/preparation invalidation, active-repeat refusal and restoration
after both completed and stopped repeats. Earlier v1/v2 evidence remains
evidence for its original source only.

Local tests and cross compilation do not establish native execution. The new
native scenario must run from the combined committed source and preserve its
original outcome. Physical input/audio, Narrator, Majestic, musical acceptance,
full T34 and overall specification acceptance remain separate criteria.
