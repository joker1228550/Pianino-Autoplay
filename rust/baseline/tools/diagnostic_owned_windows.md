# Optional owned-window metadata trace

This is a separate diagnostic capture for localizing HWND changes observed near
T34 resource changes. It is not a replacement for the original 50/1000-cycle
authority job and cannot turn its resource failure into a pass.

`diagnostic_window_trace.py` subclasses the existing collector without changing
its workload, warmup, resource calculation, limits, profiles or command budgets.
It calls the original `owned()` check first. It observes only when the pair
`(completed retained cycles, current UIA client PID)` changes. Short capture has
54 observations; steady capture has 1002. The initial observation can contain the
first live diagnostics modal. Later observations follow the last retained
resource sample and precede the next owned operation. They are **not atomic with
the resource sample**. Each carries the preceding sample's canonical SHA-256,
its index and elapsed time, observation monotonic timestamps and panel liveness.
The short client transition retains `(25, old PID)`, `(25, 0)`, `(25, new PID)`;
both modes retain final `(last cycle, 0)` after the last client exits.

The observer uses a borrowed, already verified process handle. It queries
top-level windows, descendants and message-only roots/descendants. It checks
PID before retaining any class, visibility, parent or owner metadata, including
children of foreign parent windows. No metadata rows are retained for foreign
windows; an owned window's parent or owner relation may contain a foreign HWND.
Owned rows are re-read before acceptance. Known stale/changed identities,
truncation, repeated enumeration or bounds produce an explicit refusal with no
partial rows. Only HWND/PID/TID/class/visibility/parent/owner metadata is stored.
There are no titles, target messages, input actions, handle duplication, handle
closes or mutations in the observer. Enumerations are not an atomic census and
do not describe every USER object. A class or thread difference alone does not
prove a leak owner.

Bounds are 4096 enumerated candidates, 256 owned windows, a 256-wide-character
class buffer with possible truncation refused, and 250 ms per snapshot. Output
is bounded to 512 KiB per record, 64 MiB progress and 72 MiB final trace. The
existing original scenario deadline remains unchanged. Nine exact committed
source files (including these instructions and the separate trace workflow) are byte-pinned separately; the
ordinary collector retains its existing source and EXE checks.

## Separate capture and readback

Run on Windows from the exact committed checkout using the same-run retained
short artifact's verified `bin/pianino-neon.exe` and `bin/piano.bin`. Create a
fresh output directory; preserve the original strict workload artifact separately.

```text
python -B rust/baseline/tools/diagnostic_window_trace.py EXE BANK OUTPUT COMMIT --observe-owned-windows
python -B rust/baseline/tools/diagnostic_window_trace.py EXE BANK OUTPUT COMMIT --observe-owned-windows --steady
```

The producer retains the original `cycles.json`, progress/transcripts and error
exit, even when the original strict screen fails. It additionally writes
`OUTPUT/diagnostic-export/owned-window-progress.jsonl` and
`OUTPUT/diagnostic-export/owned-window-trace.json`. Retain the entire output,
exact EXE/bank, package/input bindings and job logs. The observation overhead
belongs to this separate diagnostic run, not the already retained authority run.

Run the independent reader in the same exact source checkout (Linux is supported):

```text
python -B rust/baseline/tools/diagnostic_owned_windows_receipt.py OUTPUT/diagnostic-export COMMIT EXE
python -B -m unittest discover -s rust/baseline/tools -p 'test_diagnostic_owned_windows*.py'
```

The reader executes the unchanged original `--diagnose` verification, verifies
the retained original result, all exact observation keys, source/progress pins,
sample hashes, identities and bounds. Refused snapshots remain refusals and break
window-delta continuity; they cannot establish complete observation. A successful
diagnostic readback does not mean that the original strict resource gate passed.
Portable unit controls only test parsers and observer refusal logic; native
evidence is still required. The separate workflow job reuses the same-run short
Portable without rebuilding, prepares an isolated profile, preserves a failing
original screen, and performs both native and detached Linux metadata readback.

## Primary Win32 references

- [EnumWindows](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumwindows): top-level enumeration; no raw `GetWindow` traversal loop.
- [EnumChildWindows](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumchildwindows): includes descendants; its return value is unused.
- [FindWindowExW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-findwindowexw): `HWND_MESSAGE` and NULL title; explicit bounded direct-child traversal.
- [GetWindowThreadProcessId](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowthreadprocessid): zero means failure, so PID output is not trusted then.
- [GetClassNameW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclassnamew): possible buffer truncation is refused.
- [GetAncestor](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getancestor): `GA_PARENT` distinguishes the parent from owner.
- [Window features](https://learn.microsoft.com/en-us/windows/win32/winmsg/window-features): message-only windows require separate enumeration.
