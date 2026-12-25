# Exact retained T23 Full/Update startup and recovery

This CI-only successor of `1fd9b831237d701647808b6e73ddc881663e1d22`
uses the already tested Portable inputs from f08 (`A`) and 934 (`B`). Their
M0 `verify` jobs succeeded; their dependent `current-native-update` jobs were
skipped. Historical native trials are not evidence for this exact pair.

`input.json` independently pins each commit, tree, M0 run/attempt/native job,
original artifact ID/size/SHA256 and the inner fifteen-file Portable, EXE and
inventory. The read-only Actions API download is checked against these pins.
The original raw ZIP SHA256, every member's bounded path/type/CRC, and the exact
inner Portable are checked before any output packages or application launch.
Only the existing `rust_candidate.build` assembles the three internal packages.
Their exact deterministic bytes and builder receipt are additionally pinned
from the local build/readback of these already retained inputs, before CI.
The application is never rebuilt. Internal sequences 21 and 22 are fixture
values; they do not modify any publisher release or update channel.

The new workflow uses the unchanged explicit `--application-pins` route in
`rust_candidate_signatures.ps1`, `rust_candidate_trial.py` and
`rust_candidate_receipt.py`. The existing `Current` supervisor/verifier are
compiled with Rust 1.88.0 and their original four cfg roles. The signing key is
ephemeral and disposed without a private-key export. The outer Full/Update ZIPs
remain unsigned, and no production publisher is configured.

## Actual gate

The Windows job must execute the original 13 native trials, 21 UI observations,
37 raw durable states, 9 profile inventories, 3 interruption boundaries, 3
frames and 10 clean exits. The unchanged reader checks the real delayed ACK,
foreign late frame refusals, explicit rollback, two early-exit fallback,
damaged profile refusals, interrupted-helper recovery, staged-file mutations,
read leases and the ordinary helper route. Empty/ignored native helper tests
are separately refused. No trial, threshold or assertion is relaxed here.

Source admission requires exactly these five new CI files relative to the
proof base. The native import/helper closure remains byte-identical to product
934. The old Python helper directories are additionally bound as a conservative
import superset for existing package/control tests, including the metadata
reader's imports. These sources and the new workflow are retained separately
from the original native proof's unchanged source manifest.

The Linux delivery job does not execute a PE. It rechecks independently pinned
applications, the exact prepared package manifest, every retained source byte,
and the unchanged native receipt, then requires its JSON to equal the Windows
readback. Before/after source and package equality are required; input pins are
never inferred from the native result being verified.

## Local checks and limits

Run `python -B -m unittest discover -s rust/progress/t23_retained -p 'test_*.py' -v`
for offline negative controls. `retained.py preflight` intentionally refuses an
unpublished dirty worktree; the actual proof commit is required in CI.

This is internal software startup/recovery evidence. It does not accept a
publisher release, production installer, external update channel, physical
input/audio, user migration, T34 resource limits or the complete specification.
Only existing source-bound synthetic profile fixtures are used. Existing
production/baseline code and earlier evidence remain unchanged.
