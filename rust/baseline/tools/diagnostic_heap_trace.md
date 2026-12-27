# T34: bounded allocation stacks for the owned Studio process

This is an opt-in diagnostic for a specific unresolved observation, not a new
resource acceptance test. C21 completed 1000 cycles with private commit growth
of **17.4034%**. C22 reproduced **17.2179%**; its final UIA client exit reduced
private bytes from 62,128,128 to 60,166,144. The retained snapshots do not contain
heap allocations or their stacks, so neither the existing handle census nor the
owned-window map can identify the remaining allocation path.

The question is: **which Windows heap allocations made during repeated visits
remain outstanding in the same no-panel state, including after the UIA client
has exited, and which actual stacks created them?** An answer may still be
insufficient to explain all private commit. Heap overhead, retained heap commit,
virtual allocations and pre-capture allocations are explicitly outside the
reported outstanding allocation sum.

## Exact retained input and unchanged route

The focused workflow reuses C22 Portable bytes from
[run 52090916774](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52090916774),
source `e94f64946b3ea17d4744516c16e278d1edbf7620`, artifact
`authority-strict-short-52090916774-1` (17969390430), 95,393,398 bytes,
SHA-256 `786cb39fa9780896a3099a32f00e505375bbc02da3153dab6e544b0474721e90`.
The API authority, Portable inventory, executable and companion bytes, original
source closure and original 50-cycle result are verified before collection.
Studio is not rebuilt. The original failed `cycles.json` is retained separately
as `reference-cycles.json` and is never overwritten.

The collector imports the original producer from a separate exact checkout.
Its fifty cycles, two UIA clients, 150 ms settled pause, three-cycle warmup,
180-second workload deadline and resource predicate are unchanged. Observer
containers call the diagnostic only after the original row has been stored.
They retain the same original row objects and values. No extra UIA action,
forced collection, heap compaction, cache setting or warmup is introduced.

The private heap session starts after settled cycle 6. Numeric QPC markers are
recorded at cycle 6, the three existing cycle-25 client handoff points and the
two final client-exit points. It stops immediately after the final point, while
the owned Studio process is still alive. Every marker carries the hash of its
preceding original resource row. The new run is instrumented; even if its
resource predicate happens to pass, `full_t34` remains false.

## No global logger or foreign process capture

Only the installed `xperf.exe` is used. The Windows 2022 runner image lists the
Windows Performance Toolkit, but this is not treated as runtime proof: the
collector checks elevation, the actual installed executable hash and native
help before proceeding. It does not install another toolset.

The collector starts a fresh nonce-named **private** session with `-heap -Pids`
for the PID of its own child and `HeapAlloc+HeapRealloc` stacks. It never starts
the system BASE or NT Kernel Logger, uses no broad provider selection and never
issues a bare `-stop`, global `-d`, WPR cancel, registry/IFEO change or debugger
attach. Every stop names only its own session, after observing its unique name
and exact output path. An existing session, different path or missing ownership
record is never stopped. Lost-event refusal still cleans up the owned session.

The raw ETL reader refuses a kernel trace, a foreign heap/stack PID, unexpected
provider, unsupported event version/layout, cached/32-bit stack format, missing
completion, lost events or lost buffers. Only the heap provider, its StackWalk
records and ETL metadata are admitted. The module map is obtained from a query
handle to the same live, image-verified Studio PID; there is no system-wide
process enumeration or memory dump. If the installed xperf cannot supply usable
PID-only heap stacks without a global logger, the calibration refuses before
Studio is launched.

## Native Rust calibration before Studio

`diagnostic_heap_helper.rs` is compiled by the installed `rustc`, with no crate
dependencies or additional compiler. It serves two roles: an owned calibration
child and an offline native ETL reader. It is never linked into the application.

After the tracer attaches, the helper creates its own private heap, keeps blocks
of 8193 and 12289 bytes alive, and allocates/frees a 4097-byte block through a
different non-inlined Rust function. It reports the actual addresses, heap,
thread and QPC bounds around each allocation. Each function writes a different
post-allocation tag, which the helper actually reads, resets and reports; the
independent reader requires tags 11, 11 and 29. This observable result preserves
the different allocating functions and prevents a tail call from removing the
frame. `RtlLookupFunctionEntry` supplies
the actual runtime function extents of those two functions. The reader must find
each exact allocation in its actual call interval, the freed block's matching
free and an allocating stack frame inside the correct function extent. An
adjacent export name or a successful CLI exit is insufficient. Only after this
replay succeeds are the retained helper blocks freed and Studio admitted.

The ETL reader uses `OpenTraceW`/`ProcessTrace` with native event records and raw
timestamps. ABI sizes/offsets are compile-time checked for Windows x64. It
retains numeric HeapAlloc/HeapRealloc/HeapFree/HeapDestroy records and raw stack
addresses. Separate StackWalk records are joined only by exact PID/TID/QPC;
duplicate or conflicting matches are refusals. Realloc and destroy terminate
the relevant earlier lifetimes. Frees of allocations predating attach are
counted as unknown prior frees, not fabricated allocations.

## Retained output and limits

The raw artifact contains the ETLs, independently decoded JSONL, original
commands/transcripts/resources, marker and module streams, helper oracle,
installed-tool inventory and command logs. A separate small summary artifact
contains reports and refusals, so investigation need not download large ETLs.

`outstanding-stacks.json` contains four reports: cycle 6→25, the client handoff,
the second client and allocations still outstanding after final client exit.
Reports preserve raw addresses and observed module/range matches. A module
mapping is shown only when the same range and basename appear at every recorded
boundary. Module generation, symbol identity, allocator ownership and the root
cause are not inferred from those observations. Full raw stacks remain available
for later symbol resolution against exact images/PDBs.

Limits are 60 seconds per capture, 256 MiB per ETL, 128 MiB of decoded rows,
1,000,000 native events, fewer than 192 frames per stack, 45 seconds inside the
native decoder (50 seconds in its parent), and 15 seconds per xperf command.
A report permits at most 1024 distinct outstanding stacks per interval and
16 MiB for all four reports together. The reader refuses excess data rather
than truncating a purported complete report. Actual private logger buffer/file
limits and the retained command stream are checked again during readback.
A watchdog stops only the owned session on a capture/file cap. Sequential
recording is mandatory; circular overwrite and tolerating lost events are not
options. Any cap, unavailable API/tool, incomplete original workload, missing
outstanding allocation stack or ownership mismatch produces a refusal.

The independent Python readback checks source/file pins, binds exactly three
raw helper responses (`ready`, `allocated`, `released`) to the calibration
fields and cleanup PID, and requires one QPC frequency for helper and Studio.
It replays the helper,
invokes the unchanged original workload reader, verifies markers against the
actual original samples and recomputes allocation lifetimes and reports from
the retained numeric event stream. A diagnostic success still says
`root_cause_proven=false` and `full_t34=false`.

## C25: native preflight output correction

The second C24 heap run
[52096004151](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52096004151)
compiled the standalone helper, then refused before ETW or Studio with
`installed xperf lacks PID heap stacks`. Its
[raw artifact 17971076265](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52096004151/artifacts/17971076265)
contains empty stdout for all three successful help commands and the complete
native help in their stderr files. The old collector inspected stdout alone.

The command reader now inspects both retained streams after enforcing successful
exit and the existing combined output limit. Failed exits are still refusals.
Preflight requires the exact advertised `-Pids` option, `-heap`, `HeapAlloc` and
`HeapRealloc`; a `-PidNewProcess` substring cannot satisfy the filter check. The
capture command uses `-Pids` with exactly one owned PID. The independent reader
reconstructs each help result from both raw streams, requires their evidence
pins, and still rejects additional PIDs, global sessions and altered limits.
An unsuccessful tool inventory is saved with its original output and error.

This corrects a proven observation bug. It does not establish that native heap
calibration or Studio capture succeeds; both must pass in a new Windows run.
The original resource failure, helper allocation/free oracle, scope limits and
T34 acceptance conditions remain unchanged.

## C25: observed helper code generation correction

[Run 52112638928](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52112638928)
confirmed successful native xperf inventory, then refused before any ETW
session or Studio launch. Its
[raw artifact 17976664544](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52112638928/artifacts/17976664544)
retains `helper-native.stderr`: `calibration functions were folded`. The helper
did not emit a ready response. Both procedure records in its exact PDB point
to section 1, offset `0x630`, length `0x11`. The corresponding PE instructions
only tail-jump to `HeapAlloc`; the never-read atomic tag writes disappeared.
Consequently neither disabling function inlining nor forcing frame pointers
was enough to provide the required allocating-frame oracle.

The helper now consumes and resets each actual tag with `TAG.swap(0)`, refuses
a wrong value and includes it in the retained native response. Independent
replay requires the exact integer tags as well as the original disjoint
function extents, exact allocation sizes/addresses, lifetimes and ETW stacks.
No optimization setting or stack check is relaxed. Local Windows-target code
generation under Rust 1.88.0 and 1.101.0 now contains separate calls with distinct
post-allocation stores and returning frames. These cross-target observations
are not Windows execution; the unchanged native helper preflight remains the
required proof before the original workload can run.

## C25: observed event versions and snapshot ownership

[Run 52113634674](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52113634674)
confirmed distinct native calibration functions and the actual allocation tags
11, 11 and 29. Its private, single-PID helper trace started and stopped with no
reported losses, then the original decoder refused with
`unsupported event pointer/version/layout`. Studio was not launched. The
[raw artifact 17977413293](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52113634674/artifacts/17977413293)
contains the exact ETL, two native helper responses, partial decoder output and
refusal. The original refusal remains retained as a failure.

Independent offline inspection of that ETL found 37 records: two metadata,
25 heap and ten StackWalk records. The actual heap operations use version 2;
Create, Expand and Snapshot use version 3, and StackWalk uses version 2. The
old decoder required version 0 for every non-metadata record. Its first actual
heap record is a 64-byte version-3 Snapshot. That snapshot's header PID is the
emitter's 5984; its payload ProcessId is the helper's 3264. This is snapshot
metadata, not a foreign allocation relabelled as the target's allocation.

The decoder now dispatches explicit version/opcode/length combinations and
still refuses unknown versions, lengths, providers and 32-bit layouts. Every
allocation, free, reallocation, destroy or other non-snapshot heap record must
retain the exact target header PID. A version-3 Snapshot is admitted only when
Windows TDH resolves its named `ProcessId` property as exactly four bytes and
that value agrees with both the observed x64 payload location and the target
PID. Unavailable metadata, a missing property or any disagreement is a refusal.
Snapshot records never enter allocation lifetime totals. Native completion
records count snapshots with verified properties; both the live collector and
independent receipt reader require matching counts. Portable Rust controls
exercise exact native payloads, foreign ownership, unsupported versions and
malformed lengths; the dedicated Windows workflow executes them as well.

An independent numeric reconstruction from the retained raw records matches
all three native allocation addresses, sizes, QPC intervals, function frames
and the actual free. This offline comparison does not execute TDH and is not a
successful native calibration. The next Windows run must prove the updated
decoder and installed metadata before Studio is admitted. Capture scope,
limits, the original workload and all resource acceptance conditions are
unchanged; neither this schema correction nor the offline comparison proves
the source of C22 private-memory growth.

## Primary contracts

- [Microsoft: xperf private PID/heap start options](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/start)
- [Microsoft: enabling heap data capture](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/enabling-heap-data-capture)
- [Microsoft: avoiding lost buffers and logger statistics](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/xperf/avoiding-lost-buffers)
- [Microsoft: EVENT_TRACE_LOGFILEW and raw timestamp processing](https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-event_trace_logfilew)
- [Microsoft: TRACE_LOGFILE_HEADER](https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-trace_logfile_header)
- [Microsoft: EVENT_RECORD](https://learn.microsoft.com/en-us/windows/win32/api/evntcons/ns-evntcons-event_record)
- [Microsoft: TdhGetPropertySize](https://learn.microsoft.com/en-us/windows/win32/api/tdh/nf-tdh-tdhgetpropertysize)
- [Microsoft: TdhGetProperty](https://learn.microsoft.com/en-us/windows/win32/api/tdh/nf-tdh-tdhgetproperty)
- [Microsoft: PROPERTY_DATA_DESCRIPTOR](https://learn.microsoft.com/en-us/windows/win32/api/tdh/ns-tdh-property_data_descriptor)
- [Microsoft: extended stack trace data](https://learn.microsoft.com/en-us/windows/win32/api/evntcons/ns-evntcons-event_header_extended_data_item)
- [Microsoft PerfView: HeapTrace and StackWalk event schemas](https://github.com/microsoft/perfview/blob/main/src/TraceEvent/Parsers/kerneltraceeventparser.man.xml)
- [Microsoft: RtlLookupFunctionEntry](https://learn.microsoft.com/en-us/windows/win32/api/winnt/nf-winnt-rtllookupfunctionentry)
- [Microsoft: x64 runtime function entries](https://learn.microsoft.com/en-us/cpp/build/exception-handling-x64)
- [GitHub runner image: Windows 2022 installed WPT](https://github.com/actions/runner-images/blob/main/images/windows/Windows2022-Readme.md)

UMDH was considered but is not used: Microsoft's documented setup changes BSTR
caching, and its Windows 11 SDK tool has a documented allocation-capture defect.
The PID-only ETW route leaves that product behavior intact.
[UMDH preparation](https://learn.microsoft.com/en-us/windows-hardware/drivers/debugger/using-umdh-to-find-a-user-mode-memory-leak),
[documented tool defect](https://learn.microsoft.com/en-us/troubleshoot/windows/win32/umdh-windows-11-sdk-not-work-fine).

No native execution is claimed by local parser tests or cross-target compilation.
The workflow is explicit on `implementation/autonomous-cycle-20261227-c24-heap`,
`implementation/autonomous-cycle-20261227-c25`, or manual dispatch; preparing these
files does not launch it.
