# T34: exact retained d780 handle trace diagnostic

This is a separate diagnostic harness, not a T34 acceptance gate or a product
repair. No Rust production file, existing strict runner, UIA behavior,
notification, disconnect call or resource threshold is changed.

## Stage-only follow-up to the actual htrace refusal

Run `51753278491` on diagnostic commit
`cfc0df30ed6e6b9ce86b57be7f7f0a559c45af58` completed the helper and the
replacement arm: 50 cycles, 304 UIA responses, 12 debugger frames and normal
detach. The matched arm stopped after 31 cycles. Its `open_32` response was
`ElementNotAvailableException`, HRESULT `-2147220991`; the original client
combined Find, GetCurrentPattern and Invoke, so the raw response cannot identify
the failing stage. Aggregate native/readback results remain failed. No readiness
race or production repair is claimed.

This v2 diagnostic keeps the same retained product, helper, two 50-cycle arms,
single action calls, timing, transition checkpoints and resource calculations.
It changes only observations:

- `stage_client.py` verifies the exact d780 C# and PowerShell source SHA-256
  values, then writes diagnostic copies under each client's output folder.
  Its C# modification is confined to `Action`: a local stage variable surrounds
  the existing Find, GetCurrentPattern and Invoke calls. The catch annotates
  that exception and uses `throw;`; call order and cardinality are unchanged.
  Other Action operations are labelled `operation` after Find. No RuntimeId,
  snapshot, retry, extra UIA read or readiness barrier is added.
- The PowerShell copy retains the original innermost error, HRESULT and message.
  It extracts stage only from the current exception chain and saves the original
  stack with a 4096 UTF-16-code-unit cap, original length and truncation flag.
  The launch-path constructor adapter preserves the baseline transport, MTA,
  bootstrap, line and command limits. The inherited ordinary launch chooses
  this client only inside the isolated diagnostic process; baseline files are
  unchanged. Every generated source byte is retained and independently checked.
- On failure, `failure.py` records process poll, retained PID, HWND PID/existence
  and enabled state before any abort or detach. A verified live, resumed owner
  receives at most ten read-only metric messages (133/135/137 and 984..990), each
  bounded to 250 ms with a 3000 ms total budget. The first failed message ends
  the batch. The saved rows include timeouts and observed errors. An unverified
  owner or stopped debugger receives no synchronous metric request.
- At most one `failure_observed` debugger checkpoint is attempted, using the
  original owned-process/debugger guard and command bounds. No native or UIA
  request runs while stopped. Normal `qd` is attempted after a completed frame;
  secondary failures are recorded and never replace the original error or
  turn the arm into a pass. Existing owned-process cleanup remains the fallback.

The earlier `studio_exit_before_cleanup=1` was sampled after debugger abort had
terminated the owned target. It is not product-crash proof. The new pre-cleanup
ownership observation preserves the actual earlier process state separately.

The retained raw fixture `fixtures/after_client_exit.raw` is an exact 20,135-byte
phase from artifact `17836067119`, ZIP SHA-256
`e9d89c2c593b3d9836a854580b1660aed8be1f9400d6e4f9390fd42e8fdcb11c`.
Its source path, raw hash, original mappings and trace digest are in the adjacent
JSON. The original parser omitted 11 stable `ALPC Port` entries because its Type
expression accepted only one word. The regression fails before the correction,
then verifies all 178 current handles, all 13 unchanged trace records and every
original single-token mapping. Multiword types are now bounded to 64 printable
characters; missing or malformed types fail explicitly.

The producer/reader use v2 schemas and retain exact frame equality. They do not
silently accept the old incomplete parsed frames. The original cfc source and
v1 receipts remain pinned; a separate supplemental readback may derive the
missing types from preserved raw bytes without rewriting those receipts.
The stage commit inventories 16 diagnostic source/fixture/workflow files.
With the separate idle experiment below, `binding.HARNESS_FILES` inventories
all 21 current files. Capture and detached reader require this complete byte/hash manifest,
in addition to the unchanged original baseline and retained-product bindings.

## Evidence that motivates this experiment

Original strict run `51748580040` on product
`d780abf8f0649897f15066525c6dd5f758de0cf0` completed both workloads with clean
process exits. Independent Linux readback preserved both resource refusals.
Fifty cycles: handles 264 -> 277, USER 14 -> 15, GDI 47 -> 47, private bytes
+0.87093%; 1653 retired providers disconnected and dropped, none pending or
failed. Before replacing the client at cycle 26, handles were 265. After the
old client exited they were 272; new unbound client readiness left 272. Provider
counters did not change across these three observations. One thousand cycles:
handles 264 -> 268, USER 14 -> 14, GDI 47 -> 47, private bytes +7.15517%; all
33003 retired providers disconnected and dropped. Final client exit changed
handles 268 -> 274 without provider turnover. These observations do not prove
allocation ownership.

Input is the original short artifact `17833543362` from that run, exactly
31,091,167 bytes with SHA256
`75c1f970c49b9999bc51910bac74ed953023a96002e100e1896be41eb9aa2969`.
The original EXE, worker, bank, WebView loader, fonts and manifest are reused.
No build or installation occurs. The 340 existing baseline Python/PowerShell
helpers are bound byte-for-byte to d780, as is the original synthetic fixture.

## Protocol and controls

The installed x64 CDB is inventoried and hashed. Absence produces an explicit
`unavailable` result and exit 2. An actual owned Python helper must prove that
the persistent debugger can attach, record an unnamed Event OPEN stack and
CLOSE stack, resume IPC and detach normally with `qd` before Studio is started.

One persistent debugger is attached to each owned Studio PID. Before every
`DebugBreakProcess`, the retained target handle/PID must still be live, CDB
must still be alive, and `CheckRemoteDebuggerPresent` must succeed with true.
No UIA operation or synchronous window message runs while the target is
stopped. Exact nonce/ordinal/phase/PID output markers distinguish real CDB
output from echoed commands. Raw stdout, CDB's own log, command script and
every phase byte slice are retained. Phase output is limited to 8 MiB, session
output to 64 MiB, with explicit startup and command deadlines.

`!htrace -enable` runs once. The actual settled third cycle establishes the
`!htrace -snapshot` boundary. Subsequent `!htrace -diff` observations preserve
that baseline and `!handle 0 1` records type information without object names.
The checkpoints are settled cycle 6, settled cycle 25, after old client exit,
new client readiness before bind, first owner rebind, native panel rebind,
settled cycle 26, settled cycle 50, and final client exit. Every boundary has
ordinary resource/provider measurements before the break and after resume.

Two fresh Studio processes each run 50 ordinary open/close cycles. The first
replaces its actual UIA client at cycle 26. The second retains its client and
uses the same debugger checkpoints, with idle intervals matching the measured
exit/bootstrap durations. The one-client control has the existing explicit
8192-command client budget; the replacement clients each retain 256. Every
normal UIA action keeps its existing deadline. The original strict runner is
unmodified. Five owner-close and stale-token guards remain in each arm.

The reader checks exact retained inputs, raw progress, every UIA response
hash, source identities, CDB PID/nonce/phase binding, actual helper Event
traces and normal detach/clean exit. It recomputes the unchanged resource
summary but labels it as an instrumented observation. A completed diagnostic
does not imply a passed strict resource gate or a proved root cause.

## Interpretation limits

Debugger operations can change timing and create their own activity. The
matched arm is evidence about that overhead, not a subtraction from the
strict screen. Handle values may be reused; retain OPEN/CLOSE sequence and
stack data instead of equating a slot with kernel-object identity. Local
symbol lookup is used without implicit downloads. CDB receives an environment
without the three inherited `_NT_*` symbol/image lookup paths and an explicit
local `-y` directory. Preserve unresolved
addresses and module offsets. Microsoft documents that some handle traces
may originate in another process context; a guessed symbol is not ownership
proof. This single matched pair is a causal diagnostic, not a statistical
performance comparison.

Official API references:

- https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/-htrace
- https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/-handle
- https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/qd--quit-and-detach-
- https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-debugbreakprocess
- https://learn.microsoft.com/en-us/windows/win32/api/debugapi/nf-debugapi-checkremotedebuggerpresent

## Local controls

Run `python -B -m unittest discover -s rust/progress/t34_htrace -p 'test_*.py' -v`.
These controls cover framing, PID/nonce replay, false completion by command
echo, truncation, duplicate markers, trace prerequisites, handle reuse,
bounds, metadata identity and refusal to break an unattached process. They
do not establish that native CDB invocation works on the Windows runner;
the actual helper preflight is the required native proof.

## One resource-only idle counterfactual

The separate `pianino-t34-idle.yml` workflow is triggered by
`verification/t34-idle-*` branches. It starts from stage commit
`661cd645967020d233e67f4720621d0b66e4301b` and reuses the same retained d780
artifact, stage-observed client, source bindings, installed CDB and actual
synthetic helper. It runs one fresh Studio process with one UIA client for
50 ordinary cycles. The resource screen still uses only the original cycle
samples. Idle samples are never inserted into its baseline or final medians.
The previous two-arm run was on another VM and is not a matched performance
comparison for this new experiment.

The question is narrow: can handle or USER growth, including the observed
seven-handle/one-USER step, occur while explicit UIA commands and provider
counters stay constant? After the sixth close and the fully resumed
`baseline_6` checkpoint, the collector records a provider/resource boundary.
It then performs exactly one nominal 12-second idle window with 25 native
resource samples at offsets 0, 0.5, ..., 12 seconds. Each sample has its actual
UTC and monotonic start/end times. Scheduling lateness is limited to one
second; a late sample or a window longer than 13 seconds fails the diagnostic.
The implementation sleeps in intervals of at most 0.5 seconds.

During this window there is no `Client.call`, Find, GetCurrentPattern, Invoke,
snapshot, target window message, CDB break/command, client replacement, quit,
forced collection or COM apartment change. The callbacks use the retained
process handle for GetProcessMemoryInfo, GetProcessHandleCount,
GetGuiResources, GetProcessTimes and the bounded numeric
NtQueryInformationProcess histogram. Guard calls verify the retained Studio
process, the original HWND's PID/existence/enabled state, the live client and
its unchanged command count, and the resumed persistent debugger. These
checks do not send target window messages. Resource counters and the optional
histogram are separate observations, so an allocation between them is
preserved instead of forcing their counts to agree.

The seven read-only provider metric messages run only at the boundaries,
outside the measured idle interval. Their actual counts and timestamps are
retained. The transcript has exactly 38 completed commands at both idle
boundaries, between `close_6` and `owner_bind_7`; all 303 calls through final
quit retain before/after anchors and response hashes. The reader binds those
anchors to the actual transcript and refuses any UIA call or debugger
checkpoint overlapping the idle window. Zero explicit UIA calls does not
mean that UIAutomationCore has no background activity.

Process and client creation times come from GetProcessTimes FILETIME values
on handles already retained for these owned children. The raw 100 ns values,
their exact UTC conversion and observation anchors are stored separately
from launch/bootstrap brackets. Launch brackets include the original host's
startup waits and are not represented as exact process creation times. The
first bind, debugger attach, first resumed observation, every checkpoint and
idle boundaries have explicit UTC and monotonic anchors. Debugger pauses
therefore remain visible instead of being counted as an unobserved idle
start. No debugger operation occurs inside the measured interval.

The checkpoint order is warmup 3, baseline 6, after idle, settled 25, owner 26,
panel 26, settled 26, settled 50 and after final client exit. There is no
cycle-26 replacement or artificial transition delay. Existing owned-target
guards, helper OPEN/CLOSE proof, byte/time limits, failure observations and
normal `qd` detach are retained. Unavailable CDB still produces exit 2 and
cannot become a successful observation. Failed or partial capture remains
failed and its raw evidence is uploaded.

`idle_receipt.py` independently verifies the original retained inputs, source
closure, helper, all 50 cycles, 303 response hashes, actual CDB frames and
normal process exits before reading the idle window. It recomputes maximum
and final changes from the 25 samples; a transient increase followed by a
return is still recorded as observed growth. The specific seven-handle and
one-USER pattern must coexist in the same sample, not in separate maxima.
An unchanged window is reported as no growth observed in this window and
does not establish that UIA commands are necessary for growth. Both outcomes
leave `root_cause_proven`, `full_T34_accepted` and comparative performance
acceptance false; the original strict T34 refusal remains unchanged.

## Loaded-module identity successor

`module_capture.py` runs the original helper and one original `reuse` arm of
50 cycles, with zero transition delays. It does not run a replacement arm,
the 12-second idle experiment or a post-client-exit time series. The original
UIA command sequence, resource sampling, strict resource reader and debugger
frames are unchanged. `MetadataController` wraps the already-paused CDB
checkpoints and writes separate `module-identities/*.json` sidecars.

The reader uses only the retained handle of the process this harness launched.
It enumerates that process's x64 modules, reads bounded DOS/PE/debug metadata
and mapped CodeView records, repeats each metadata read and checks that the
module enumeration is unchanged. It never opens a foreign PID or reads
arbitrary application data. Per checkpoint the bounds are 256 modules, 4 MiB
of metadata reads, 4096 read calls and 10 seconds; no single read exceeds 4 KiB.
Unavailable mapped metadata remains unavailable. Invalid or changing metadata
aborts this diagnostic and preserves its original failure.

Sidecars contain module base, loaded span and path, PE machine, image/header
sizes, timestamp and checksum, and mapped RSDS GUID, age and PDB basename.
Full PDB build paths are not retained. Header/record hashes identify the
observed metadata only. The on-disk file SHA is explicitly `null/not-proven`:
a file at the same path is not proof of the bytes loaded into the process.
No system DLL, PDB or memory dump is saved or uploaded.
Only native CodeView directory version 0/0 is supported. Portable PDB
MinorVersion `0x504d` and other versions remain explicitly unavailable; their
RSDS bytes must not be mistaken for the native GUID-plus-age matching scheme.

`module_receipt.py` first applies the unchanged helper and `verify_arm` checks,
including all 50 cycles and 303 responses. It then checks every sidecar's
frame hash, nonce, target identity, schema, bounds and exact source closure.
Supplemental parsing requires the allocation record's own Process ID before
mapping a PC to the paused module map; the debugger target PID is not used as
a substitute. A complete metadata result requires at least one settled-50
Event allocation and mapped RSDS for every PC of every such Event record.
Missing identity produces `unavailable` (reader exit 2), not guessed symbols.
The map describes the observed checkpoint, not proof of module-generation
continuity since allocation. It neither resolves symbols nor proves ownership.

Microsoft documents [public Windows symbols](https://learn.microsoft.com/en-us/windows-hardware/drivers/debugger/microsoft-public-symbols)
and [symbol-store indexing](https://learn.microsoft.com/en-us/windows/win32/debug/using-symstore).
PDB selection uses its signature and age, not a generic Windows build label.
[IMAGE_DEBUG_DIRECTORY](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-image_debug_directory)
distinguishes an RVA in a loaded image from a file offset; this reader uses
only the mapped RVA. The API contracts for
[EnumProcessModulesEx](https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-enumprocessmodulesex)
and [ReadProcessMemory](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-readprocessmemory)
motivate the stopped-process guard, stable enumeration and exact read checks.
The [Microsoft Portable PDB specification](https://github.com/dotnet/runtime/blob/main/docs/design/specs/PE-COFF.md)
documents the different GUID-plus-debug-timestamp identity of version `0x504d`.

This successor does not query a symbol server. A future resolver can use only
these new identities, outside the measurement interval, with matching GUID
and age and an actual PDB symbol type. Network/missing/mismatched symbols must
remain unavailable. Nearest-export labels are retained observations, not exact
PDB results. Old module identities and old measurements are never reconstructed
from a newer host. All ownership, resource acceptance, physical acceptance and
full-TZ acceptance claims remain false.
