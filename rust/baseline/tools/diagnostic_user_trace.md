# Bounded owned USER API diagnostic

This is a separate diagnostic experiment. It does not change the product, the
original 50/1000-cycle workloads, their resource thresholds, or any retained
strict failure. A successful helper and readback are not T34 acceptance.

## Exact inputs and window

The product and original workload source are
`3c561e2fd6fc40672778194826e55873c55a9edc`. The existing artifact is
`authority-strict-short-51999963938-1`, ID `17931734393`, 93,736,883 bytes, API
digest `f07b1a54916303f0fc3c107dd52f37e7b226c578a360a10cda625304bf03b83c`.
The workflow verifies that authority before downloading it, then independently
checks the Portable/package and every extracted input through the unchanged
`c9_retained_inputs.py`. It does not build the product or fetch music.

The new diagnostic source has its own commit and closure. It imports the
original workload from a second, clean checkout at the product revision. Its
subclass adds one bounded `metric(133) == 1` barrier before the single initial
search SetValue. The retained original short run failed before any cycle at
that focus transition; its original `cycles.json` and failed outcome remain in
the new artifact and are explicitly separate from the new invocation.

The trace attaches immediately after cycle 20, covers the old client, no client
and new client observations at cycle 25, and detaches after cycle 30. The
original workload then continues to 50 with its original 180-second deadline.
There are separate USER samples before/after attach and before/after detach.
The diagnostic also has a 45-second/2048-marker limit shared by entry (`E`),
return (`R`) and conditional-continue observation (`I`); reaching a limit or
leaving an unfinished call produces incomplete evidence, not success.

This window was chosen from actual a059 evidence. A separate owned-window
experiment on the same 3c product later observed USER 14→15 on 25→26 again.
That experiment also observed 15→16 on 46→47, while a steady run observed
14→15 on 31→32. The latter two boundaries are outside this diagnostic window.
The original strict short run at 3c still has zero completed cycles; the
owned-window outcome is not substituted for it.

## What is observed

| Family | Entry points | Numeric payload |
| --- | --- | --- |
| Menus | CreateMenu, CreatePopupMenu, DestroyMenu | Created handle or destroy handle and BOOL return |
| Owned images | CreateIconIndirect, CreateCursor, DestroyIcon, DestroyCursor | Created handle or destroy handle and BOOL return |
| Shared images | LoadIconW, LoadCursorW | Returned handle; explicitly an acquisition, not a new allocation |
| Caret | CreateCaret, DestroyCaret | Thread identity and BOOL return |

No API string arguments, menu text, icon bytes, window titles, foreign HWNDs,
target strings, memory dumps, or other processes are read. No hooks, injected
target calls, debugger installation, symbol-server downloads, or htrace are
used. The only target-memory read in the commands is the return PC at the
owned thread's entry RSP. Module addresses/names are the owned process's
ordinary `lm` map; unresolved caller addresses are not assigned an invented
module. Debug output events are ignored.

This is not a USER census: windows, hooks, DDE, accelerator tables, deferred
window positioning and implicit cleanup are outside the selected API set.
Other APIs can allocate resources without traversing one of these exports.
An acquisition may return an existing shared handle. A successful Destroy*
return is not a proof that a particular aggregate USER counter must fall.
CreateCaret can replace an existing caret. Consequently no subtraction of
all create/destroy API calls is presented as a leak count or cause.

## Correct return matching

An entry records PID, TID, entry RSP, current PC, and the return PC stored at
entry RSP. Under the Windows x64 ABI the matching return has the same TID and
return PC and RSP equal to entry RSP + 8. The Python correlator additionally
requires the top frame in that thread's LIFO stack.

There is one physical breakpoint per return PC. Its conditional command holds
all outstanding `(TID, expected RSP)` pairs for that PC. A different thread or
recursive frame reaching that address auto-continues without deleting it.
There is no one-shot `/1` breakpoint and no shared scratch pseudo-register.
Different TIDs can share the same return PC safely. Nested frames remain
separate even when recursion reuses the same return PC.

When a return PC already exists and its live `(TID, RSP)` set changes, the
controller uses the documented `bs ID` command to update its condition in
place. It keeps the same physical breakpoint and ID instead of clearing and
recreating it at a PC where a thread may currently be stopped. After the last
live frame returns, `bs ID` sets the condition to the literal `0`; an inactive
hit emits a separate numeric `I` observation before `gc`, never a return.
A later call at that same PC reactivates the same ID with its exact live pairs. No individual
breakpoint is deleted and no ID is reused during the measured window. `bc *`
removes all breakpoints only at the stopped, fully resolved detach boundary.

The unchanged limit of 32 now caps **distinct return PCs over the entire
session**, including inactive sites, rather than only simultaneous live PCs.
A thirty-third distinct site refuses the trace and aborts; there is no
automatic increase. The independent reader reconstructs the full persistent
PC-to-ID map, including every exact `bs` false condition and reactivation,
and requires the entire actual command stream to match. The LIFO correlator
also rejects a purported return when that PC has no live frame.

The `I` observation contains only PID, TID, PC, RSP and RAX. It is not accepted
as a controller-stop record, consumes no frame, generates no acknowledgement,
and changes no breakpoint commands. The controller and detached reader independently require that its
PC was already installed and its `(TID, RSP)` pair is absent from that PC's
current live set. An `I` for an active pair is the specific failure
`CDB rejected an active return pair`. Each valid observation is retained
separately with its ordinal and preceding accepted-event boundary in
`inactive_hits`; the reader reconstructs and compares that entire list.
Entry/return counts and resource-return categories never include these hits.

This is added observability, not a proven repair. An `I` can establish which
numeric pair the conditional-continue branch rejected. Absence of both `R`
and `I` establishes only that no return-breakpoint command was observed;
it does not prove a physical breakpoint miss or an engine defect. Microsoft
documents that breakpoint command strings need not run while stepping, so
internal execution state remains a possible explanation requiring evidence.

The debugger is configured with `.bpsync 1` before any tracer resume. Microsoft
documents that its default mode can miss another thread crossing a software
breakpoint while the debugger temporarily removes it to step one instruction.
Breakpoint synchronization freezes the other owned threads for that step. The
diagnostic restores `.bpsync 0` before normal detach. This affects scheduling
and can introduce a debugger deadlock; the unchanged 45-second trace budget and
bounded abort still apply, without claiming that the original workload ran
under identical scheduling.

Exact export aliases are grouped only when they have identical numeric
contracts. Distinct APIs reached by a tail call can have the same entry RSP
and return PC; these are explicitly linked by `shared_tail_parent` and consume
one observed return. Reports separate raw API-call returns from unique
observed return/category pairs and expose the shared-tail count. An ambiguous
repeat of the same API at that identical frame is refused.

The debugger `.pcmd` output confirms an actual stop after an entry/return
record. A requested `DebugBreakProcess` can race an API breakpoint. The broker
processes the API stop normally and consumes the requested ntdll break before
sampling or detaching. It never leaves a queued injected break behind after
`qd`. Unknown stops, exceptions/unwinds, out-of-order returns, missing symbols,
incompatible aliases, address collisions and incomplete stacks are refusals.

## Real helper before the product

Only the new small C helper is compiled with installed MSVC. The helper exports
two non-inlined functions. Two threads call the same outer callsite, enter an
inner frame, then wait at a barrier until both inner frames are live. This
forces overlapping nested calls with one shared outer return PC and distinct
TIDs/RSPs. Deterministic return values are checked against actual debugger
records. Real menu, owned icon/cursor, shared image and caret operations must
also be observed with their returned handles and successful cleanup.

The helper, stdout handshake, normal detach and clean exit must all pass the
independent replay before attaching to Studio. Linux unit tests establish
refusal behavior; they are not substituted for this native helper.

The first native diagnostic (driver `803a8a77`, run `52003135159`) compiled the
helper and verified the unchanged 3c Portable, but failed before the helper's
measured run phase or Studio launch. Lazy export resolution inserted a checksum
warning after the printed `SYMBOL 101` prefix, moving the actual address to
the next line. The exact 8126-byte failed bootstrap is retained in the reader
controls (SHA `f2fac0452a76d6c9970af1903cb616b58ba9d5c5e665ee07474052624fb4f0d8`).
It remains rejected. The producer now resolves the fixed export expressions
with `?` before BEGIN, so lookup diagnostics occur outside the numeric frame;
the strict numeric parser is unchanged.

The same run exposed an abort ordering error: target termination was requested
and then awaited while CDB still held a pending debug event. Abort now requests
target termination, terminates the owned CDB, and only then waits for the
target. A partial session is saved before cleanup and repinned afterwards.
Secondary cleanup errors are retained separately and cannot replace the first
failure. An aborted session never claims normal detach or completeness. These
fixes still require a new actual Windows helper and trace; the first native
run's failure is not reclassified.

The second native diagnostic (driver `cb23b3e8`, run `52004678623`) passed the
numeric bootstrap and retained its first error and clean abort record. CDB
emitted thirteen prompts on one line before the actual initial ACK; removing
only one prompt caused the unchanged five-second ACK deadline to expire.
The exact 9649-byte raw output is retained in the controls (SHA
`74e9433ea2f47fd0616ae0938da6ae80b0006e914e1eb85fd9308131cf0038de`). The parser
now removes only consecutive leading CDB prompts. It does not unquote echoed
commands, skip other output, or alter numeric records or deadlines. The
retained run remains incomplete: zero measured API events, no helper run phase,
and no Studio launch. Its cleanup retained `aborted=true`, `normal_detach=false`
and no secondary errors. A fresh actual helper and Studio trace are still needed.

The third native diagnostic (driver `2ee4eca3`, run `52005231868`) passed the
bootstrap and began the helper's measured run. It retained six entries on two
threads at a shared return PC and the first thread's CreatePopupMenu return.
The second thread then reached DestroyMenu without an observed CreatePopupMenu
return. The unchanged LIFO guard refused it with
`entry stack unwound past an unfinished call`. The exact 13122-byte raw output
(SHA `62f1c959a8226e6056e6a535eff4f8cdf0ccda9ea339a4f0aeed38c6b876d9a9`)
is retained as a strict refusal control. The documented default breakpoint
synchronization mechanism is consistent with this observation; the new setting
still needs actual helper verification. No missing return is synthesized and
this failed run is not used for Studio resource attribution.

The fourth native diagnostic (driver `cfe8d48e`, run `52005884259`) completed
30 paired events on two workers, restored synchronization, detached normally,
and exited the helper with code zero. Its independent helper oracle still
refused it: the helper reported both menus successfully destroyed, while the
trace contained only the destroy of handle 262407 on TID 1828. The destroy of
handle 197065 on TID 5180 was absent as a whole call. The raw output (23501
bytes, SHA `7d1a57b247d0e6ec48d2f9ace1d0c698326d9a2752afa87f43dbdbc747096509`),
command stream and numeric handshake are retained in refusal controls.
Balanced frames alone therefore do not establish a complete helper trace.
The following in-place `bs` experiment was based on the observed clear/reinstall
at a stopped shared PC; it did not establish an explanation for that missing
call. All original failures, the helper oracle and numeric guards remain
intact, and Studio was not launched in this run.

The fifth native diagnostic (driver `5142b63a`, run `52006844834`) observed both
CreatePopupMenu returns after in-place updates, for handles 131521 on TID 3564
and 131529 on TID 1268. It then observed TID 1268 entering DestroyMenu with
return PC `diagnostic_user_helper+0x1088`, but the next recorded return was its
inner caller at `+0x10d3`, result 102. The unchanged LIFO guard refused this
missing return after nine accepted events. The exact 13296-byte raw output
(SHA `dce57f03eeeca81276d2308ef0ed686b929ac55188553d44a7391c35ed125e7b`)
is retained as a refusal control. The partial session retained the primary
error, `aborted=true`, `normal_detach=false`, and no secondary cleanup errors;
the helper exited with code 1 and Studio was not launched.

That command stream still deleted the stopped ID 66 after the second create
return, then reused it for the destroy's new return PC. Retaining each physical
PC/ID until detach is a bounded next experiment to remove that remaining
transition. The observation does not prove that deletion or ID reuse caused
the missing return. A fresh complete native helper and independent readback
are required before attaching this tracer to Studio.

The sixth native diagnostic (driver `f187f10b`, run `52007580522`) retained
physical return PCs and IDs throughout the measured helper window. The raw
commands contain no `bc` or ID reuse before its refusal, and synchronization
was enabled. Both CreatePopupMenu entries were observed; only TID 5764 had a
recorded return (handle 131521). TID 5896 then entered DestroyMenu with argument
131517 while its create frame remained unresolved. The same strict LIFO guard
refused it after eight accepted events in 938 ms. Its exact 13018-byte raw
output (SHA `347e3050d0efbe0fe9fd2386f587246c561014d40077d21af51fd97dbe7c8da5`)
is preserved as a refusal control. Cleanup retained `aborted=true`,
`normal_detach=false`, no secondary errors and helper exit 1. Studio was not
launched. The persistent-PC hypothesis did not resolve the missing observation.
The next `I` marker experiment makes the previously silent conditional branch
observable without changing any existing pairing or helper acceptance rule.

## Reader and retained evidence

The reader replays actual nonce-marked debugger output, checks every prompt's
PID/TID/RSP/PC, reconstructs all breakpoint update and resume commands, and
compares the entire command stream with `commands.raw`. It compares the
reconstructed events/calls with the broker's JSON, rather than trusting that
JSON. Each stopped USER sample is linked to the last event ordinal and an
exact original cycle-row hash. The original cycle sample occurred earlier;
that original sample and the debugger-stopped sample are not claimed atomic.

The detached report shows observed API return categories beside each actual
USER delta, including the client handoff. It reports attach/detach deltas
separately. A negative or absent delta, zero selected API calls, or unresolved
allocation category remains an observation. It does not prove the cause of a
USER increase. The strict resource result is independently recomputed by the
unchanged original reader with its diagnostic output mode; the original
strict native exception and failure remain retained.

## Reused and official sources

The controller reuses retained-process/image/creation ownership, installed CDB
inventory, empty local symbols, bounded byte streams and normal `qd` cleanup
from `rust/progress/t34_htrace/controller.py` and `idle_capture.py` at
`2b7ca5ec4d639a42cdc5644f617bc6cc7d2b7305`. The old !htrace/!handle parsers are
not changed or repeated. A retained helper on runner image `20261213.394.1`
previously found CDB 10.0.26100.4202 at
`C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe`.
The new job inventories that path again and refuses absence; it does not
assume that a later VM has the same debugger.

- [Microsoft: GetGuiResources](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguiresources)
- [Microsoft: User objects](https://learn.microsoft.com/en-us/windows/win32/sysinfo/user-objects)
- [Microsoft: x64 calling convention](https://learn.microsoft.com/en-us/cpp/build/x64-calling-convention)
- [Microsoft: software breakpoints and command strings](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/bp--bu--bm--set-breakpoint-)
- [Microsoft: update an existing breakpoint command](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/bs--update-breakpoint-command-)
- [Microsoft: conditional breakpoint continuation](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/gc--go-from-conditional-breakpoint-)
- [Microsoft: breakpoint thread synchronization](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/-bpsync--synchronize-threads-at-breakpoint-)
- [Microsoft: debugger MASM expressions and operators](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/masm-numbers-and-operators)
- [Microsoft: prompt commands](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/-pcmd--set-prompt-command-)
- [Microsoft: CreateCaret replacement semantics](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-createcaret)
- [Microsoft: shared icon destruction rules](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-destroyicon)

The workflow is separately triggered on `verification/t34-user-trace-*` or by
manual dispatch. Preparing these files does not dispatch it. Native outcomes
must be reviewed before making any claim about this diagnostic's executability
on the selected Windows image.
