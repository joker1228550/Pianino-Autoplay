# P09 runtime producer finalization: independent RED → GREEN

2026-12-26. This is a software production-path reproduction. It does not
claim native Windows execution, endpoint sound, physical keyboard timing,
or full P09 acceptance.

Both runs build the actual Neon/output library afresh from separately frozen
source snapshots. The test runs real `PrefetchedVocal` worker/read/join,
`VocalOutput`, output `Engine`, `Performance` and input `Ledger`. Only the
hardware Input/Sink/Clock and unused Windows handle types are fixtures.
`Control`, the entire `live::run` terminal cleanup tail and called terminal
helpers are exact source extracts. Source and compiled-library hashes are
recorded separately for RED and GREEN. No production files were edited by
the reviewer.

The four test cases are byte-identical in both runs (see `harness.rs` and
its equal SHA-256 in both bindings). A bounded channel barrier places a real
read result before Stop or after the acknowledged Reset and voice-key Up.
Ordinary owner return occurs only after the actual source worker is joined.
The timeout is only a broken-fixture hang guard, not a performance assertion.

| Case | RED | GREEN |
| --- | --- | --- |
| Real read Fault already returned before Stop | Incorrect Ok/Cancelled, missing error | Exact Fault / TransportFailure |
| In-flight read Fault returned after Reset and voice Up | Incorrect Ok/Cancelled, missing error | Exact Fault / TransportFailure |
| Explicit typed Cancelled returned after cleanup | Ok/Cancelled | Ok/Cancelled |
| Prior returned owner Fault plus late decoder Fault | Original owner error | Original owner error |

RED: 2 failed / 2 passed. GREEN: 4 passed / 0 failed.
Every case separately requires confirmed cleanup, zero sink padding,
acknowledged Reset, no held keys and cleared voice-held snapshot. The late
Fault case additionally requires voice-key Up to precede the read Fault.
GREEN preserves these resource acknowledgements while retaining the exact
producer error and publishing a failed terminal outcome. The producer's
Decoder category is retained in both runs; that category alone was not a
valid substitute for an error result in RED.

The repair adds explicit source finalization after the existing cleanup
retry loop. The GREEN extract includes `finish_source_result`; it preserves
an earlier owner error and maps an otherwise normal terminal reason to
TransportFailure when joined source finalization fails. Ordinary typed
producer cancellation remains non-faulting.

The large source checkouts, rlibs and binaries remain external in scratch.
This compact bundle contains only text, source extracts and result bindings.
The full external fixture is
`/workspace/scratch/01742ca393fd/p09-producer-terminal-review`.
