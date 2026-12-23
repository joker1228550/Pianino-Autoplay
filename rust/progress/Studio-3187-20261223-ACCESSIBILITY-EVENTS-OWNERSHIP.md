# T33/T34/T42 · generation-bound accessibility tree and compact semantic events

Base `5bfae1a0219138f77f26340ceb6ffca3971b2649`, aggregate PR #29. The preceding 91f33283 [51173140705](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51173140705) retained all six attribution arms. Two native-only arms remained 235→235 handles; main-window UIA twice 257→260, full UIA 256→267 and 256→260. All 1653 retired custom providers dropped per UIA arm, 33003/33003 in the 1000-cycle strict failure (258→269 median handles, USER 14→15). This narrows the observed correlation to UIA but does not prove the source of the retained system handles. No resource threshold or workload relaxed.

Product changes:
- The parent-first semantic tree now includes actual parent-generation ownership. A replacement parent revokes every descendant even when its display ID, shape, text and context are unchanged. Unrelated siblings retain their existing authority.
- Remove stale pending requests and events before publication, compare only retained tickets, skip property deltas for new providers. No stale authority through a reused parent or callback.
- Retire only actually materialized COM providers by direct ticket lookup; avoid allocating a second set of every serial in large library/tree scenes.
- Retain exactly the old/new scalar or text property values, not full Node clones and note documents. Adjacent same-property changes may coalesce only before a structural, focus, text, selection or invocation boundary; inverse changes cancel. Add missing keyboard shortcut/help/focusable/read-only/range-limit/selection-multiple notifications without changing provider ABI or command semantics.

Added regression tests for ancestor replacement, stable sibling and value-only identity, exact property values, range bounds, 1,000 coalesced changes, distinct generations and action barriers. Existing Windows native/strict 50/1000-cycle/attribution and Linux semantic CI remain unchanged. Physical Narrator, Windows 10/11 and T24/T34/T43 final gates still OPEN. No claim of proven UIA leak resolution.
