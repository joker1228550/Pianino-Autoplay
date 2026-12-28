# C29: owned USER allocation, return and destruction fixture

Status at this local checkpoint: **implementation and refusal controls passed; actual Windows qualification pending**. `validation.json` binds this checkpoint's files and logs. Its result does not describe a subsequent workflow run.

## Concrete question

The strict T34 evidence contains USER growth without a corresponding additional sampled HWND. In both the C28 short trace and the later 47fd68f short trace, the retained application moves from 264 kernel handles / 14 USER objects before the first UIA client exits to 271 / 15 after that exit. Constructing the next client gives 271 / 14; its first cycle gives 275 / 15. The later complete window inventory retains the same six HWNDs. Provider created/dropped/disconnected counters do not change during the first +7 kernel-handle transition. These observations leave the additional USER object's actual creator, returned value and destruction unknown.

This block establishes whether a bounded external observer can bind a real non-window USER object's creation and destruction to the actual API calls, owner threads and returned values. It is a new menu/accelerator fixture. The historical kernel allocation adapter's six unsupported attempts and its missing numeric-reuse qualification remain historical evidence; this fixture does not rerun that adapter or change its status.

## Implementation

`rust/baseline/tools/t34_user_fixture.rs` is a standalone Rust 1.88.0 Windows x64 program. It retains two owner threads until explicit final join. Its fixed controller plan contains twelve actual USER calls: five successful object creations, their five successful destructions, and two invalid null-handle destroy attempts. At peak, four distinct native objects are alive across the two owners. Different accelerator contents prevent the fixture from treating an API's possible shared existing table as a newly allocated distinct object.

The objects are real `CreateMenu` and `CreateAcceleratorTableW` results. The fixture independently probes menu identity/content with `IsMenu`, `GetMenuItemCount` and `GetMenuItemID`, and accelerator identity/content with `CopyAcceleratorTableW`. It probes invalidity after each successful destroy, checks the owner-local object count and records process USER counts before and after each operation. Each object has cleanup ownership before its fallible validity checks. The controller requires the exact USER balance to return to its observed baseline; there is no warmup exclusion or tolerance adjustment.

`rust/baseline/tools/t34_user_observer.py` launches only this exact fixture filename and argument, retains its process handle, verifies its image path/hash and creation FILETIME, and assigns the fixture and installed x64 CDB process to an unnamed kill-on-close job. It uses an empty local symbol directory and clears inherited symbol-server paths. It loads no downloaded debugger, target DLL or helper code.

For each serialized call, CDB uses one hardware execution breakpoint for the actual USER API entry. The trace records PID, TID, entry PC, stack pointer, arguments and the return address from the actual stack. A second hardware breakpoint replaces the first at that captured caller return address and records the actual result register. The independent reader requires the same PID/TID, the matching return PC and an eight-byte stack-pointer advance. The full physical entry stack must bind the first frame to that caller and terminate normally. Destruction BOOL results are read from EAX; pointer returns are read from RAX. A missing or differently owned call stops qualification.

`rust/baseline/tools/t34_user_receipt.py` is independent of the observer and product code. It reconstructs the expected command stream, verifies hardware-only breakpoint commands and every disarm, binds each observation's byte span into the complete retained CDB output, and checks the native fixture's independent returned-object probes. All five implementation/workflow files must equal the exact committed source bytes. File receipts, complete lines, finite JSON, distinct live objects, owner/slot association, USER balance, normal debugger detach, normal fixture exit and cleanup must all agree.

The observer is bounded to twelve calls, two retained owner threads, sixteen maximum native commands, five-minute operation budget, bounded per-phase waits, 256 KiB per debugger frame and 8 MiB of complete CDB output. A failed attach, missing installed CDB, unresolved export, unreliable stack, unexpected call, timeout, failed cleanup or mismatched independent readback produces an unsupported/failed receipt and retained raw evidence.

## Workflow

`.github/workflows/pianino-t34-user-fixture.yml` selects its own five paths on `implementation/neon-studio-20261207` and the narrow `verification/c29-owned-user-20261228` branch. It runs synthetic controls on Linux, compiles only the standalone fixture with the frozen Rust toolchain on Windows, captures the actual owned process, uploads raw evidence even on failure, then performs independent Linux readback at the exact source commit. Its concurrency group is separate from the product workflows.

The five source-bound files are ready for native publication. This checkpoint does not contain a native receipt. Native acceptance requires the actual Windows artifact and subsequent independent readback; the Python control fixtures are explicitly synthetic.

## Local checks

- 26 focused Python tests passed. Controls reject wrong PID/TID/API/return ownership, incomplete/duplicated/foreign markers, bad or truncated stacks, wrong validity probes, USER imbalance, live-handle aliasing, wrong destroy argument/result, missing calls, altered files, reordered stream spans, software breakpoint substitution, extra debugger commands, unobserved process exit and scope overclaiming.
- Rust 1.88.0 metadata compilation for `x86_64-pc-windows-msvc`, edition 2024, with `-D warnings` passed. This verifies Windows declarations/types without claiming native execution or linking on Linux.
- Targeted rustfmt was applied only to the new standalone fixture. The three Python modules parse, the new workflow parses and selects the narrow branch, and the diff whitespace check passed.

## Qualification boundary

A successful future native result qualifies the serialized owned fixture's four APIs: `CreateMenu`, `DestroyMenu`, `CreateAcceleratorTableW` and `DestroyAcceleratorTable`. It provides actual lifecycle and call/thread association evidence for these objects. Numeric handle reuse is recorded if observed, while reuse qualification remains false because the plan does not require it. Arbitrary overlapping calls, other USER families, kernel handle allocation, a Studio leak's cause and strict T34 acceptance remain outside this qualification. The existing strict 50/1000-cycle gates and historical thresholds are unchanged.

Primary API references:

- [Microsoft: User Objects](https://learn.microsoft.com/en-us/windows/win32/sysinfo/user-objects)
- [Microsoft: GetGuiResources](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguiresources)
- [Microsoft: ba hardware breakpoints](https://learn.microsoft.com/en-us/windows-hardware/drivers/debuggercmds/ba--break-on-access-)

## First actual Windows run and protocol repair

The isolated verification branch ran at `5f55ce987b0d3a6cceed6e53b070abade30d35c9`, run `52304930388`. Its 26 controls and actual Rust fixture compilation passed. The native observation and subsequent independent Linux readback failed. Original artifact `18053743627` is retained as `native-52304930388/native.zip` (218,956 bytes, SHA256 `2bc8fb27a39f5fc724537b368ef50edafc1a8d8a1a47bda9276c253e0085c778`, ZIP CRC clean), with unmodified extracted proof and job log.

The first actual `CreateMenu` breakpoint fired on the expected owner thread. CDB lazily loaded the fixture's symbols while printing its numeric arguments and inserted a checksum warning between the API name and PID fields. The original reader rejected the malformed hexadecimal record. The captured complete stdout contains the later numeric fields; no tool reconstructs them into an accepted call. This run contains zero accepted lifecycle calls and provides no USER qualification.

Failure cleanup also exposed a separate process-lifetime bug: waiting for a paused debuggee before terminating its debugger timed out after ten seconds. The owned kill-on-close job subsequently closed. The repair requests termination of both retained process objects before waiting for either and keeps the kernel job as final cleanup ownership.

`repair-1-validation.json` binds the specific repair: resolve the fixture module during attach, wait for and independently require a separate exact completion marker after each entry/return record, and fix abort ordering. The original raw error remains a refusal regression; malformed interleaved records are never accepted or reconstructed. The 29 repair controls passed. The fixture's twelve-call workload, exact native validity/USER-balance requirements, strict T34 gates and qualification scope are unchanged. A new native run is required for the repaired observer.

## Second actual run: accelerator input boundary

Repair 1 ran at `8ec14e3dd8a79296b7d2873d59776b4480b87369`, run `52306531420`. Controls and native compilation passed. The external observer read two real `CreateMenu` returns, independent menu probes and full physical stacks on the two retained owners. Entry/return framing succeeded and failure cleanup reported no errors. The third native call, `CreateAcceleratorTableW`, actually returned NULL. The fixture refused it and no lifecycle qualification was granted. Original ZIP `native-52306531420/native.zip` is 232,040 bytes, SHA256 `992689f34d74378e096c2be4fede67dfad256e05d8c49871f6ebf3b749e324b9`; CRC and independent refusal are retained.

The actual accelerator input pointer was `0x000000782f7fea52`: two-byte aligned, with a nonzero remainder at a four-byte boundary. Repair 2 keeps ACCEL's six-byte ABI and array stride, explicitly aligns the input/copy buffers to four bytes, and asserts the field offsets and both element/buffer alignments. The reader checks the actual captured input pointer. This is a candidate correction to the observed failed input; its effectiveness requires the next Windows run. Immediate `GetLastError` capture now preserves any subsequent NULL-return failure before another API or formatting can change it. The same five objects and twelve calls remain required. Thirty controls and Windows metadata compilation pass; actual accelerator/lifecycle qualification remains pending.

## Third actual run: measured command timestamps

Repair 2 ran at `a0c672e748103da945a9287bd32107bce3dd8d2d`, run `52308300807`. All twelve actual calls completed. The native fixture independently probed five created objects and their successful destruction, observed USER counts `3 → 7 → 3` before owner joins, joined both owners, and observed final USER count `1`. Both accelerator calls returned nonzero handles with the four-byte-aligned buffers. CDB detached normally, the fixture and debugger exited with code zero, and cleanup reported no errors. This demonstrates the repaired accelerator input in this run; it does not identify the unrecorded Windows error from the previous NULL return.

The final independent reader still refused qualification. All 86 transmitted debugger commands match the reconstructed capture order and text, but 75 adjacent pairs have identical `time.monotonic_ns()` values. The observed nonzero time increments are 15, 16 or 31 milliseconds. The reader requires strictly increasing measured timestamps and correctly refused the stream. Original artifact `18055871327` is retained as `native-52308300807/native.zip` (273,053 bytes, SHA256 `50b1a47f9a0127f38865726d09a56ee43e7287034960be643dfd4107fef63a24`, CRC clean), with unmodified extracted proof, native/readback job logs and independent refusal. Neither raw timestamps nor the failed report are rewritten.

Repair 3 changes only the observer's per-command timestamp source to `time.perf_counter_ns()`. CPython's Windows implementation uses `QueryPerformanceCounter` for this clock; versions such as 3.11 use `GetTickCount64` for `monotonic_ns` ([primary source](https://github.com/python/cpython/blob/v3.11.9/Python/pytime.c)). This reference explains the clock distinction; the earlier artifact did not record its Python version and is not evidence of that exact interpreter release. No timestamp is synthesized by incrementing or clamping. The independent reader's strict ordering, exact command authority and all lifecycle/cleanup requirements remain unchanged.

The timestamp domains are separate: per-command `at_ns` values are compared only with each other; observer deadlines and its total operation budget continue to use differences between `time.monotonic()` readings; Rust operation `elapsed_ns` is not compared with either Python clock. The new control executes the actual debugger write path while the mocked monotonic clock remains equal and the independent performance counter advances. Another control confirms equal or decreasing wire timestamps still fail. Thirty-two controls pass. Actual USER qualification still requires the next native run and independent readback.

## Actual qualification and independent readback

Repair 3 at `036005d7263c97deeee3e95e9c37dfca805ebd2e` (tree `daf07f9bdfea558c424d1f24eae51282c034d562`) passed run `52309729640`: 32 controls, actual Windows fixture/observer and independent Linux readback. The original native artifact `18055339412` is retained in `native-52309729640/native.zip` (274,125 bytes, SHA256 `4e4fe865a802a7de229b132a0e4f08ade09aac8f7c95dc87bf851aeeb92da371`). CRC checks and local exact-source readback passed; its result equals the independent CI readback artifact. `native-52309729640/qualification.json` binds the result and original artifacts.

The accepted trace contains all twelve entry/return pairs on the two retained owner threads, five independently probed and balanced native object generations, two failed NULL destroys, normal debugger detach, both owner joins, fixture/debugger exit zero and no cleanup errors. All 86 command timestamps strictly increase; the smallest actual adjacent difference is 562,900 ns. Numeric reuse was not observed.

This result qualifies only the serialized owned fixture's four stated APIs. The observer temporarily replaces its API-entry breakpoint with a return breakpoint for each controlled call. It therefore cannot be reused as evidence of complete arbitrary concurrent Studio allocation capture. A continuous API-entry screen needs its own control and must keep actual returns/allocation attribution outside its scope. Studio was not launched here; Studio attribution, strict T34 acceptance, arbitrary concurrent or newly created thread coverage, kernel allocation and numeric-reuse qualification remain unproven.
