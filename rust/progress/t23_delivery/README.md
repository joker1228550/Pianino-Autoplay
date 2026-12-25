# Retained T23 delivery correction

Original proof `fb6607c18674e1bbe8c3e3641589d4082f574349`, run `51772484318`,
completed the unchanged native trial and reader: 13 trials, 21 observations,
37 raw states and 3 helper interruption boundaries. Its extra final wrapper
then refused a legitimate helper test log with 59 passed and one ignored.
The original workflow remains **failed**, and its Linux delivery job remains
**skipped**. Neither status is rewritten by this readback.

The ignored entry is exactly `selector::tests::child`, marked `#[ignore]` in
the retained `Release3187Upgrade/Rust/selector.rs`. Its passing parent
`interrupted_pointer_and_rollback_recover_from_the_ledger` explicitly invokes
it with `--ignored --exact` for five interruption phases and requires exit 86
and ledger recovery. The separately ignored row is not counted as a passed
test, and separate child stdout is not present in this artifact.

`input.json` pins the full 60-name/status manifest, original helper log bytes,
all three original artifact IDs/SHA256/lengths, the failed run and exact jobs.
The reader rejects another ignored name, changed/missing/duplicate tests,
missing parent success, zero execution, filtering, extra failures, changed
artifact/source bytes, and native or unrelated producer failure.

Windows and Linux jobs download the existing binding, packages and native
proof. A separate clean checkout at original `fb6607c1` runs its unchanged
`verify_binding` and `rust_candidate_receipt.py`; it binds all 457 retained
source files and the original explicit application pins. The new reader
applies only the corrected exact helper-test manifest and records the
original failed/skipped statuses alongside the recovered delivery result.

There is no application build, signing, Studio/helper executable invocation,
native trial replay, new UIA command, publisher action or update-channel
mutation. The new readback does not establish production, physical, T34 or
full-specification acceptance. The original failure console hash is a
reference to the independently retained old log, not a new console fetch.
