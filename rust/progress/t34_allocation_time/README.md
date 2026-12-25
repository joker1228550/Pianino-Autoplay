# T34 allocation-time observer: native calibration first

This independent successor starts at
`19428145366f3328a3029a7ef66d490b20c7692c`. It changes only the nine explicitly
listed observer/workflow/test files. All 47 preceding observer sources remain
byte-identical: 26 htrace, six symbol and 15 owned-image files. The preceding
README's figure of 44 predates its three owner-thread files; those three are
also frozen. All 340 original helpers and the retained d780 product source
closure remain bound by their original checks.

## Why a new observation is needed

Run `51794483950` already resolved 49 PCs in nine system DLLs. The held owner
GUI thread had one Event path with 14 observed frames, ending in COM proxy
dispatch. The existing parser already allows 64 entries; increasing that parser
limit cannot recover missing live caller frames. This does not establish an
application-owned leak or a COM cache policy.

The original resource comparison remains **FAIL: handles 266 to 273 and USER
objects 14 to 15**, using medians from cycles 4–6 and 48–50. Those seven handles
are not the seven Event slots observed after final client exit. Event tracing
cannot identify the additional USER object. This successor does not repeat the
PDB lookup, add idle waits, change resource thresholds or retrofit old evidence.

## First publication is calibration only

The workflow can compile and launch one small owned C fixture. It cannot launch
Pianino, fetch a different product, rebuild the application, publish an update
or accept T34. A real Windows qualification must pass before an application
adapter is added. Linux unit controls are not a replacement for this native run.

The fixture resolves the actual `NtCreateEvent`, `NtClose` and
`NtDuplicateObject` exports. Its `NtCreateEvent` call uses a non-inlined native
recursion chain so the debugger must observe more than 14 live frames. The
installed MSVC compiler builds only this fixture in a private temporary directory.
Its exact source, compiler, EXE and locally produced PDB hashes are retained;
the executable, object and PDB payloads are removed, never uploaded. No downloaded
symbols or system DLL copies are needed.

The supervisor reuses the existing `OwnedJob` implementation. It assigns its
worker to a verified kill-on-close Job before releasing stdin bootstrap; the
fixture and debugger are descendants. The worker reuses the existing owned
process verifier, installed x64 CDB discovery, persistent bounded raw stream,
normal `qd` detach and thread-query API. Both fixture thread generations are
held until detach. Time, commands, native calls and output have hard bounds;
primary and cleanup failures remain separate.
The live ledger and queried process creation FILETIME are retained even after a
refused or unfinished invocation; an incomplete ledger is never marked complete.

## Hardware stops and exact returns

Only `ba e1` hardware execution breakpoints are generated. No `bp`/`bu`, target
memory patch, injected target call or DLL modification is used. Slots 0–2 hold
the three API entry points. `NtCreateEvent` is filtered to the held owner TID;
close and duplicate calls are filtered to currently observed handle values.
Slot 3 is the current invocation's caller return address. The return condition
requires the exact PID, TID and post-return stack pointer. It persists until a
matching stop; a different thread must not consume a one-shot breakpoint.
Each arm receipt explicitly selects the MASM evaluator. Guard comparisons
produce zero or one and use MASM `and`/`or`, including the tracked-handle union;
the C++ `&&`/`||` syntax is not mixed into the MASM condition.

At an admitted entry, the original register values and return address are
preserved. `.inline 0` selects physical frames before `knL 0x40` requests up to
64 live frames. Both commands remain bound in the original raw receipt. Each raw frame ordinal,
stack pointer, return address and displayed call site remains visible. A zero
return terminator must actually be observed; a shorter incomplete unwind, a
64-frame truncated tail, an unwind warning or unavailable required export is
an explicit refusal. A module label alone is not a private-symbol or ownership
claim.

The return records actual NTSTATUS and, only on success, the actual output
HANDLE read through the captured pointer. It never substitutes an entry argument
or a handle-table slot for a returned handle. One hardware return slot is an
explicit limit: overlapping observed invocations are refused, never overwritten
or silently dropped. Calibration exercises a real other-thread create, mismatched
TID and mismatched RSP return conditions, a failing creation, ordinary close,
duplication, close-source duplication and bounded actual slot reuse. Each native
return is independently compared with the fixture's own result.

## Lifetime scope

A generation is `(PID, process creation FILETIME, allocation ordinal)`. Closing
then reusing the same numeric handle creates a new generation. A duplicate has
its own generation and an explicit edge to the observed source generation.
Successful close-source duplication ends the source generation. A failed
close-source operation leaves native lifetime uncertain and stops the observer;
the Win32 wrapper's broader contract is not substituted for an observed native
result. A real or foreign process handle cannot stand in for the unambiguous
current-process pseudo-handle without additional identity evidence. The optional
null-target close-source route is also explicitly unsupported; a nonzero R9
there is not treated as a qualified output pointer.

This ledger covers selected owner Event calls and their observed target-process
lifecycle. It does not prove other threads' generations, external-process
closes, kernel object identity, cache policy, allocator ownership or resource
acceptance. The `strict_T34_accepted` and release-acceptance fields stay false.

The Linux reader independently verifies the source closure, raw CDB excerpts,
complete raw call order, exact hardware commands, native fixture transcript,
all returned handles and generation transitions. Missing, extra, replayed or
unpaired events cannot qualify the observer. Native failure remains failure;
there is no successful substitute receipt for an unsupported run.

## Outputs and next step

`t34-allocation-calibration-RUN-ATTEMPT` contains JSON and bounded raw logs.
`t34-allocation-readback-RUN-ATTEMPT` exists only after detached verification.
No PE, DLL, PDB or dump payload is admitted by readback.

The first actual qualification run, `51830557915` at `96746e2b`, remains failed.
It compiled the fixture, installed three real hardware `e1` breakpoints and
observed a successful create/close on the other held thread without an owner
entry. Before any owner/return case, CDB emitted two consecutive prompts before
the completed command's END marker. The original new adapter stripped one
prompt, timed out and then exposed a paused-debuggee cleanup timeout. Its raw
artifact `17866525772` (80,081 bytes, SHA256
`bcfd32c71b87d27f6eec9d74ffaaebbb244950bbed12000e13baabd54bf1745e`)
is retained unchanged; it does not qualify the observer.

The successor removes only a bounded sequence of complete leading CDB prompts.
Echoed commands, repeated/foreign markers and incomplete frames remain refused.
Its calibration-specific abort ends the owned debugger before waiting for the
paused fixture, without editing the original controller. Temporary-file cleanup
is bounded and always leaves a supervisor receipt, including primary and cleanup
failures separately. A new actual Windows run is still required.

The second run, `51831339771` at `e9dfb72d`, is also retained as unsupported.
Its artifact `17866276306` is 82,229 bytes, SHA256
`0af068053746b0afa4547c83350041b78a904f6b3491117443c2be78bbb2c2da`.
The observer reached a real owner-thread `NtCreateEvent` entry, but the CDB
symbol label was joined to the last field instead of starting on a new line.
The exact-field parser refused that line before accepting any case. Its
supervisor receipt independently records closed Job ownership, no cleanup
errors and successful temporary EXE/PDB removal on the first attempt.

The breakpoint command now escapes backslashes before quotes at the outer
`ba` CommandString layer, so the inner `.printf` format retains its newline
escape. The documented two-level command contract is checked for all three
entry and return paths. The actual joined line remains a negative control;
neither entry nor return parsing accepts a symbol suffix or extra field.
This is a command-generation correction, not a retrospective successful
observation. Actual native qualification remains pending.

The third run, `51832181999` at `31ced270`, retained a clean entry line and a
live stack ending at a zero return address. The stack's 27 display rows included
one `(Inline Function)` row without a physical SP or return address; the exact
physical-frame parser refused the resulting ordinal gap before accepting any
case. Artifact `17866712616` is 84,338 bytes, SHA256
`25a73e6e11d4032fc143a30928f6c7a69f2d9791ab0b78f769b96a8eee8e753a`.
Cleanup again completed without errors. This original run remains unsupported.

The next command sequence explicitly disables inline-function debugging with
the documented `.inline 0` command before each live unwind. Inline functions
have no separate call or return instruction; they cannot supply an additional
native SP or PC. The parser still refuses inline rows, nonconsecutive ordinals,
unreliable or truncated stacks and missing terminal returns. No captured row is
silently removed, renumbered or promoted to a physical frame. Native hardware
return and lifecycle qualification still require a new successful run.

The fourth run, `51832719923` at `e823c8f2`, retained a complete 26-frame physical
unwind after CDB acknowledged that inline queries were disabled. It stopped at
the first negative return case: CDB reported `Numeric expression missing`
because the generated guard used C++ `&&` with the default MASM evaluator.
The fixture could not produce its reply while stopped at that failed command;
the old outer symptom was an empty reply-queue timeout. Artifact `17867320886`
is 85,832 bytes, SHA256
`fd87a9a4c5c7c3f8099bc22b76566cb424519264546dbda6cce2cc3fbb144564`.
It remains unsupported; cleanup completed without errors and no returned HANDLE
was admitted.

The successor selects MASM explicitly in every recorded arm and corrects both
the PID/TID/RSP conjunction and the multi-handle union. The independent
reader still requires exactly generated hardware commands. Expression errors
are now refused directly during CDB waits and the negative case's bounded
fixture-reply wait, preserving the raw diagnostic and pending operation. Native
success, handle lifetime and application capture remain unqualified until the
full actual calibration succeeds.

The fifth run, `51833386556` at `f7b05844`, completed 24 hardware cases, including
both wrong-context return controls, failed creation and successful create,
duplicate, close and close-source returns matched to the fixture. It still
refused qualification because none of the eight bounded create/close pairs
reused a numeric handle slot. Observed slots increased from 196 through 244;
this does not establish why Windows selected those values. Artifact `17867381031`
is 192,567 bytes, SHA256
`c70fbdbd5fe90ff3dec467c308261221740a0e7eb434ea927fc1750c6a4798ed`.
No application was run; the original resource FAIL is unchanged.

One controlled successor disables the legacy controller's handle tracing during
the same hardware cases and restores it before normal detach. Both exact commands,
their state acknowledgements and their ordering around all cases are independently
bound. The eight-pair limit and actual-reuse requirement remain unchanged. The
handle-tracing documentation does not guarantee allocation order, so no effect
on reuse is claimed in advance or inferred from the command alone. If reuse is
again absent, that is a retained qualification blocker, not permission to expand
the loop. Normal teardown and the live ledger are retained before that refusal.

After actual native qualification, the next adapter can reuse the unchanged
owned reuse50 route and the exact retained product
`d780abf8f0649897f15066525c6dd5f758de0cf0` (EXE SHA256
`978f90deeaa5f9cf7d3628696d8f2b6c04d6e58d662d97ff2fe7ad5f849666de`).
It must bind the new allocation observations to that run's held owner thread,
action/checkpoint ordinals and loaded module identities. That adapter is not
implemented or silently enabled by this calibration workflow. Such a capture
would remain instrumented diagnostic evidence, never release acceptance.

API contracts:

- [Hardware breakpoints](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/ba--break-on-access-)
- [Printf format and arguments](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/-printf)
- [MASM comparison and boolean-expression operators](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/masm-numbers-and-operators)
- [Conditional command evaluator](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/-if)
- [Handle-tracing control commands](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/-htrace)
- [Processor versus software breakpoints](https://learn.microsoft.com/en-us/windows-hardware/drivers/debugger/processor-breakpoints---ba-breakpoints-)
- [Live stack frame count](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/k--kb--kc--kd--kp--kp--kv--display-stack-backtrace-)
- [Inline versus physical function frames](https://learn.microsoft.com/en-us/windows-hardware/drivers/debugger/debugging-optimized-code-and-inline-functions-external)
- [Native event creation](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-zwcreateevent)
- [Native duplication](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-zwduplicateobject)
