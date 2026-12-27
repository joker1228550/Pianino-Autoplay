# Modeless preparation settings: deferred native lifetime

## Integration decision

The starting point is C16 `9adf4cefaaf03b5ad8047b7d8eb2045284c9fcb3`.
The independent `234e6437adee6e2b2da77dfad1a932f705c1c2ff` change was reviewed
against this tree. Its R2 navigation and measured Assist implementations are
superseded by the C16 workspace, saved Assist preferences, measured planner,
and owned command navigation. Those older implementations are not imported.

The keyboard-timing and preparation settings were still identical to the
pre-fix `e44829e1abf58bee9dbde87fc799fb0837ee714b` implementations. Their
`WM_NCDESTROY` handlers could borrow `Panel` mutably while an update already
held it; layout also borrowed unconditionally after synchronous native calls.
The independent native regression run demonstrated that original defect:
<https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52066379114>.
That historical run does not prove this C17 integration.

The lifetime fix is adapted only for those two panels. C16's MIDI-import
settings already had a generation-bound retirement and deferred-DPI contract;
its implementation and three native regressions remain intact.

## Current behavior

Both panels share `win/settings_lifetime.rs`. A lifetime binds the owner HWND,
panel HWND and a monotonically increasing serial. Ordinary Cancel, Escape and
window-close requests are drained after native callbacks unwind. A forced
native destruction retires the exact generation without taking a second
`RefCell` borrow; its owned font remains alive until the last callback returns.

Opening and layout cannot reenter themselves. A DPI request received while
the panel is borrowed is retained and completed on the outer pump. Every
synchronous opening/layout boundary rechecks the same generation. A font
allocated for a panel destroyed during `WM_SETFONT` is released instead of
being adopted by a closed or replacement panel. Reentrant open/close/drain
calls cannot destroy a window while its update still borrows `Panel`.

These are modeless panels: their owner remains enabled. Editing, Save,
Cancel, keyboard navigation, default values and persisted profile formats
retain their existing behavior.

## Validation boundaries

The shared native regression module is instantiated once for each panel:

1. Forced destruction during a mutable update; font retention, release and reopen.
2. Destruction during native font adoption; release of both old and unadopted fonts.
3. Deferred DPI during a borrowed update; eight repeated layout/close cycles.
4. Ordinary close, close-all and reopen during an update; destruction only after return.

All eight cases and the existing three MIDI-import cases are explicit entries
in the isolated Windows lifecycle inventory. Its source-inventory test checks
the exact case names and ignored-selection flags. The reader still requires
one named, executed, passing case per retained process and rejects missing,
ignored, failed, duplicated, timed-out or altered evidence.

Local Windows-target checking and Clippy validate compilation and lints;
the Python inventory/readback suite validates runner selection and refusal
behavior. Real HWND/GDI results require a completed Windows run on the exact
integrated commit. This block does not claim full T34 or full-TZ acceptance.
