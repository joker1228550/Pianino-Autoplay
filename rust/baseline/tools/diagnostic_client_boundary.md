# T34 · narrow client exit/rebind observation

This separate diagnostic executes the existing fifty-cycle workload on retained
Portable `3749a5b3943d98d479a0bae825d34b231060470b`. It does not build Studio,
fetch music, change Rust, create UIA actions, change the three-cycle warmup or
change any resource threshold. Its timing is instrumented and **cannot accept
T34**, even if the original resource calculation passes in this experiment.

The executable SHA-256 is
`1c99db0c48ef55df2cb653b7e7e31daa363a69302ba0ec7f3f3167df3e6e55fa`.
The retained original short `cycles.json` has SHA-256
`192b897c76c97ff476e6ddf13d2ddbcca0e7e6aef1e1abdf69859bf6d967ec57`.
This reference remains separate from the new instrumented `cycles.json`; its
failed result is never replaced. The controller and its helper/workflow source
closure have their own exact committed source identity. An uncommitted or
modified source, wrong original checkout, EXE or reference is refused.
Before either producer or reader imports original code, any cached original
Python helper must already refer to the exact old checkout path and pinned
bytes. Equal bytes from another checkout are insufficient because helpers can
derive `ROOT` from `__file__`; mixed old/current execution is refused.

## Why this boundary

The retained original short and separate PSS repeat both showed the same NT
type-index deltas between the old client's exit, new client's readiness and
the remaining cycles. On the first exit, the PSS repeat observed eleven added
handle values and four removed values: three Events and one Thread among the
additions; the other indices remain unnamed. One new thread had its observed
start in `ntdll.dll`; a start module is not allocation ownership. USER fell
between client exit and new-client readiness, before the new client called
Studio. No `watch` command occurred, so the explicit `Unwatch()` quit handler
did not remove subscriptions. These observations narrow a next measurement;
they do not prove a cause or explain the entire single-client steady run.

## What executes

The original `Cycles.cycles()` and `Client.finish()` execute normally. A local
wrapper on that first client observes the existing quit response and the
return of its actual `process.wait(timeout=10)`. It forwards the same calls,
return values and exceptions and restores both methods on every path. After
successful process exit, native resource reads occur no earlier than 150 and
500 ms from the actual wait return, with no UIA client created during this
quiet interval. The original workload then constructs its second client.

Thirteen ordered sidecar observations cover:

1. Before the existing first quit, after the original `before_exit` sample.
2. Its existing quit response; the process may already have exited.
3. The actual successful process wait return.
4. At least 150 ms and at least 500 ms after that return, with the old client
   exited and no new client.
5. Second-client ready, before any request to Studio.
6. Each existing cycle-26 request: owner bind, focus search, set its original
   query, open diagnostics, bind the native panel, invoke its Close button.
7. The original settled cycle-26 sample, after the panel is destroyed.

The reported timestamps are actual observations, not exact scheduled instants.
Native sampling takes time, so the second quiet sample is scheduled relative
to the **same wait return**, not 500 ms after the first sample. Lateness beyond
two seconds, a sample beyond one second or a total boundary window beyond
60 seconds refuses completion. The original 180-second workload deadline
still applies. Existing native metadata calls use cooperative elapsed-time
bounds; this controller does not claim to forcibly interrupt a stuck OS call.

`Resources`, `OwnedHandleTypes` and `OwnedWindows` read only the retained Studio
process. Both Studio and the two locally launched clients are bound to PID
and process creation time. The exact Studio HWND and image are rechecked.
Observers close their own process handles; they never close handles in Studio.
No object names, titles, stacks, memory, PSS capture or foreign-process metadata
are added. Window enumeration may explicitly refuse; then `panel_alive` and
`panel_hwnd` are null, never an invented false/empty observation.

## Running and independent readback

The registered workflow `.github/workflows/pianino-t34-object-census.yml`
selects this experiment with `client_boundary=true` on the exact committed
C12 collector ref. Its default `false` preserves the existing PSS metadata
short + steady jobs. `true` runs only this fifty-cycle boundary diagnostic,
reusing the retained `3749` inputs, with a separate boundary artifact and
independent reader. The first Windows execution was run `52034964001`.
Its original resource screen remains failed. The first independent reader
incorrectly rejected samples completed within one coarse monotonic clock tick;
the unchanged native records are retained in `fixtures/c13-client-boundary`.
The reader now permits equal start/end ticks while retaining every ordering,
quiet-delay, byte and maximum-duration bound. The original failed run is not
relabeled. The corrected collector `2f61bcc3eebd40f31e5204ea020fd0b8bd5bfd3e`
then executed in run `52035466954`: controls, native diagnostic and independent
readback all completed successfully. A second readback from the downloaded
artifact on Linux exactly matched the native diagnostic result. All thirteen
snapshots were observed. The original resource screen still failed;
`full_t34=false` and `root_cause_proven=false` remain unchanged. The named
push branch `verification/t34-client-boundary-20261227-c13` selects the same
bounded experiment without changing the manual input default.

Use Windows, the exact retained Portable, the original clean checkout at
`3749a5b3`, and a separate committed collector checkout. Prepare a fresh existing
OUTPUT directory. Do not use the current product build as the old Portable.

```text
python -B rust/baseline/tools/diagnostic_client_boundary_window.py EXE BANK OUTPUT COLLECTOR_COMMIT WORKLOAD_ROOT REFERENCE --observe-client-boundary
```

The original resource failure remains the producer's nonzero outcome. Always
retain `OUTPUT/diagnostic-export`, including `cycles.json`, original command
transcripts/progress, `client-boundary.json`, `client-boundary-progress.jsonl`
and the byte-identical `client-boundary-reference.json`. Partial observations
and an interrupted original workload cannot pass the separate reader.
`client-boundary-finalize.json` is mandatory after all owned cleanup attempts.
The original workload exception remains primary if writing or cleanup also
fails. Secondary faults are separately retained and emitted on stderr; any
such fault, absent terminal sidecar or changed original exception refuses the
reader, even if the producer step is allowed to retain a failed outcome.

Run the reader independently, including on Linux; it does not execute the EXE:

```text
python -B rust/baseline/tools/diagnostic_client_boundary_receipt.py OUTPUT/diagnostic-export COLLECTOR_COMMIT WORKLOAD_ROOT EXE REFERENCE
python -B -m unittest discover -s rust/baseline/tools -p test_diagnostic_client_boundary.py -v
```

The reader invokes the pinned original reader in diagnostic mode, preserving
its recomputed strict result. It compares the **entire** original UIA command
sequence with the retained reference, normalizing only exact owned PID/HWND
bindings. Extra/substituted commands are rejected, including outside cycle 26.
Each sidecar action is also bound to its original command ordinal, request
hash and response bytes/hash; each observation retains the preceding exact
settled sample hash. Source, progress, identity, phase order, clocks, quiet
interval, exit state and window/handle metadata are independently checked.

`diagnostic_reader_passed` means complete valid diagnostic bookkeeping.
`all_snapshots_observed=false` retains explicit metadata refusals. Neither
value accepts the product: `full_t34=false` and `root_cause_proven=false` always.
The portable synthetic reader/ordering controls are not Windows execution.
