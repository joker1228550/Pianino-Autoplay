# C36 · Playback / Legacy Timing native callback lifetime

Base source: `c93ead567b7360d22d45aea4da3d1199ad59de94`.

## Product change

The two simple settings windows previously released their retained panel/font
inside `WM_NCDESTROY` when no RefCell borrow happened to be held. Their common
modal drain otherwise took an unconditional mutable borrow and could restore
the owner during a nested native layout callback. A forced destruction from
`WM_SETTEXT` or `WM_SETFONT`, or a close during `WM_SETFONT`, exposed those paths.

The native HWND receipt now survives until the outer drain. A busy update or
layout retains state and fonts, keeps the Studio owner disabled, and refuses a
new page until cleanup completes. A new layout font is owned locally through
all synchronous child callbacks and adopted only by the same live page.
Queued Close retains the adopted font until native destruction. Child access
after a retained destruction receipt is rejected. No profile format, saved
preference, musical material or resource-acceptance threshold changes.

Review of the same `WM_SETTEXT` destruction boundary found that Legacy Timing
could continue rebuilding its pause list and call `InvalidateRect` with a null
child HWND. That API treats null as all windows. Update now stops after a
destructive text/list callback, reacquires the pause child before each list
message, and rejects null before invalidation. Both panels invalidate their
top-level HWND only if the last text callback leaves that same page alive.
This is covered by the existing real update-destroy route; it is not a claim
that a separate global-window repaint observer has been run.

The old-text entry is split at its already-captured `ci`, `Rules`, and
`EditorRevision` values; production preflight is unchanged. The native tests
use that same panel body with a one-note local exercise fixture and never
apply settings or open external media.

## Focused proof

`settings_lifetime_proof.py` runs three real callbacks in each panel, each in
an isolated Windows test process, on the pinned original and the candidate.
The original receives the exact same shared test suite, cfg(test) entry points,
and only the data-only old-text entry wrapper. An unrelated abort, absent test,
compile failure or missing cleanup observation cannot count as before/after.
Source and executable hashes are retained. Six native original failures and
six candidate successes are required. Four negative reader-control tests pass
locally. Native Windows before/after execution is required before admission.

## T34 boundary

This is a separately identified modal lifetime defect; it does not establish
the cause of the strict T34 UIA handle growth or close that gate.
The retained C35 creation-stack diagnostic
[52562503763](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52562503763),
artifact `18162656346`, has native-only added handles 0, standalone custom UIA
14 (net +10), and Pianino 24 (net +21). Its observed creation paths include
UIAutomationCore connection cleanup, COM event caches and RPC thread state.
A system module in a creation stack does not prove that an application cannot
retain the resource. No system handle is forcibly closed and neither strict
T34 threshold nor measurement boundary is changed by this patch.
