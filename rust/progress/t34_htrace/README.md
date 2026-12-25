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
`binding.HARNESS_FILES` inventories all 16 diagnostic source/fixture/workflow
files. Capture and detached reader require this complete byte/hash manifest,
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
