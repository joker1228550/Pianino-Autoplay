# C25: exact native heap schemas and a bounded decoder correction

## Preserved native failure

[Run 52113634674](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52113634674),
job [161142172544](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52113634674/job/161142172544),
collector `dee7656e9a048efb589fbab8074eb6fa1491976a`, reached native heap
collection after the earlier xperf-output and optimized-function corrections.
Its [raw artifact 17977413293](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52113634674/artifacts/17977413293)
is 643,626 bytes, SHA-256
`cd66754c0c97045434f19fece3ccab401c5d5335e725805d1f3647e658d89589`.
The exact artifact members retained here have both compressed and original
byte pins in `summary.json`. Gzip preserves the original bytes after decompression.

The helper emitted disjoint native function extents, actual allocation tags
11, 11 and 29 and the three expected allocation sizes. Its nonce-named private
session traced only helper PID 3264 with the original bounds. The session was
stopped by its exact name before the decoder ran. Native decoder output contains
only its header, then stderr says `unsupported event pointer/version/layout`.
The preflight remains **refused**. Studio never launched, and the helper's two
native responses are not completed by an invented release response.

## Observed raw schemas

An isolated `dissect.etl` 3.14 installation was used to inspect raw ETL record
headers and payload bytes. Its rendered property values were not used. No
dependency was added to the product or diagnostic collector. All 37 records
were x64. `raw-event-records.json` preserves their actual payload hex and header
fields; `readback.py --inspect-etl` can reconstruct that extraction when the
optional inspector is available.

| Provider / operation | Version | Payload bytes | Records |
| --- | ---: | ---: | ---: |
| ETL metadata 0 / 80 | 2 | 466 / 48 | 2 |
| Heap Snapshot 38 | 3 | 64 | 3 |
| Heap Alloc 33 | 2 | 28 | 10 |
| Heap Free 36 | 2 | 20 | 3 |
| Heap Create 32 | 3 | 36 | 1 |
| Heap Expand 37 | 3 | 60 | 2 |
| Heap Lock / Unlock 43 / 44 | 2 | 8 | 6 |
| StackWalk 32 | 2 | 104 / 112 / 136 | 10 |

The old reader globally required version 0 before dispatching non-metadata
records. The first heap record is instead Snapshot version 3. Its header PID
is emitter 5984, while the four bytes at payload offset 36 hold 3264, the helper
PID. All actual heap operations have helper PID 3264. StackWalk's embedded PID
is also 3264; its embedded QPC matches the associated operation QPC.

The offline reconstruction matches the helper's exact three addresses, sizes,
QPC intervals and real allocating-frame extents, including the freed block.
It reports 20,482 bytes for the helper's two intentionally retained blocks.
These blocks are the calibration oracle, not a Studio leak measurement.
`independent-inspection.json` explicitly records `native_decoder_success=false`
and `TDH_metadata_validation_executed=false`.

## Correction and limits

The standalone reader dispatches explicit version, operation and exact length
combinations. Legacy version-0 layouts remain; modern allocation/free and
StackWalk version 2 and observed metadata version 3 are supported. Related
same-field Realloc/Destroy and Contract/Validate/Walk layouts are explicit
table entries, not observations claimed from this 37-record trace. Unsupported
versions, opcodes and payload lengths still fail.

Snapshot ownership is checked twice: the native Windows TDH API must resolve
the named `ProcessId` property as a four-byte value, and it must agree with the
observed x64 offset and exact child PID. The fixed offset alone is insufficient.
Unavailable metadata or a failed property lookup remains a refusal. Every
non-snapshot heap record still requires the target's actual header PID; no
foreign operation can enter through the snapshot exception. Snapshot metadata
is excluded from allocation lifetime sums. Both the collector and receipt
reader require native completion counts showing all admitted snapshots had
their properties verified.

Six Rust controls cover native schemas, altered sizes, unknown versions,
foreign operations, exact snapshot ownership and stack limits. Twenty-two
Python controls cover receipt and collector behavior, including missing or
inconsistent native snapshot validation counts. Cross-target Rust checks
compile the Windows implementation and test harness without claiming to run
Windows. The dedicated workflow now also runs the standalone Rust controls on
the actual Windows compiler before calibration.

The next Windows run must validate TDH and the complete native decoder. The
original C22 Portable, 50-cycle route, 150 ms pause, two UIA clients, private
single-PID capture, event/stack/byte/time caps and resource thresholds are
unchanged. No application runtime code or library changed. This record has
`root_cause_proven=false` and `full_t34=false`.

Run the dependency-free evidence replay from the repository root:

```sh
python3 rust/progress/studio-3187-20261227-c25-heap-schema/readback.py
```

With the optional isolated `dissect.etl` installation on `PYTHONPATH`, adding
`--inspect-etl` also re-reads the original ETL and checks every raw extraction.
Both modes preserve the native failure and reject treating the offline
reconstruction as a native snapshot-ownership proof.
