# T34: exact retained d780 handle trace diagnostic

This is a separate diagnostic harness, not a T34 acceptance gate or a product
repair. No Rust production file, existing strict runner, UIA behavior,
notification, disconnect call or resource threshold is changed.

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
