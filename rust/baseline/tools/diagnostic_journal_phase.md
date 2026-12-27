# Exact 9cda journal phase census

This optional verification workflow investigates the original 60-second
journal smoke handle growth. It does not build or patch Studio, accept T24 or
T34, or identify an allocating component from a numeric type correlation.

## Fixed input

The source is `9cda276a6ad8eef7e6799a9f121d89bab850c05d`, producer run
`52035672710`, attempt 1, failed native-portable job `160893432348`, and artifact
`17946089415`. The original outer ZIP has 101485772 bytes and SHA-256
`0209713aea0d379c6f7e01b7c6017e46447a8efc4461f786f90cb99b8f44b1dc`.
The inner Portable SHA-256 is
`f77bdcd14dfbc8b94d6f22de38aaab57745870b63f09bbf6882e01661f8c477e`;
Studio's SHA-256 is
`0d6ed3798d0c1d8b3d40e3f1a3a8b85e8a5dd9d3a3bec5197ed1a1c68d01dc3a`.

The downloader retains actual API responses for that run, job and artifact.
The preparer checks the original outer ZIP before reading three exact members:
the Portable, original failed result, and original sample JSONL. The failed
producer conclusion and the original 267→269 handle medians remain explicit.
The artifact's older `producer-api.json` concerns the C4 reference and is not
used as authority for this 9cda producer.

## Workload and observer boundary

`diagnostic_journal_phase_window.py` loads the original `JournalSoak` and its
helpers from a separate checkout at 9cda. The complete declared source closure
and local Python imports are checked against committed bytes before loading.
Cached helpers from a different checkout are refused. The collector source
has its own independently checked commit and file inventory.

The original methods still perform all keyboard commands, waits, UIA journal
Start/Stop, 60-second clock, five-second schedule, final stopped sample,
shutdown, journal export, three-cycle warmup, and resource comparison. The
collector overrides the existing `observe_phase()` hook only for observations.
Its `run()` wrapper additionally reads package inventory after the original
workload returns or raises, without filling in the original failed result's
missing `inventory_after`.

Seven hook positions are retained for each of twelve cycles:

| Position | Existing workload state |
|---|---|
| `before-start` | Immediately before F2 |
| `playing` | Existing Running acknowledgement |
| `paused` | Existing Paused acknowledgement |
| `resumed` | Existing resumed Running acknowledgement |
| `stopped` | Existing fully stopped acknowledgement |
| `hud-open` | Existing HUD draft acknowledgement |
| `hud-cancelled` | Existing cancelled HUD acknowledgement, before the original settled resource sample |

Each row records monotonic start/end time and the unchanged workload origin,
retained PID, process creation time, main HWND, image hash, adjacent ordinary
resource counters, `OwnedHandleTypes` histogram, and `OwnedWindows` metadata.
No additional UIA command or product metric is sent. The observer borrows the
original process handle and never closes it. `OwnedHandleTypes` does not
duplicate target handles or read object names/addresses. `OwnedWindows` reads
only PID-checked window metadata, including hidden/message windows, and never
reads window titles or acts on observed windows.

Known numeric types may be labelled by the existing calibration helper. It
creates and closes known objects in the Python observer before Studio starts.
The mapping is local to that Windows runner/boot. Other indexes remain numeric.

The extra reads affect timing, so every result is `diagnostic_only` and
`instrumented_run`. Counts, type histograms, and window enumerations are
adjacent observations, not an atomic snapshot. An adjacent count disagreement
is reported rather than silently adjusted.

## Bounds and incomplete observations

The stream permits 84 records, at most 256 KiB each and 24 MiB total; the final
trace is limited to 32 MiB. Existing handle sampling bounds are 2 MiB and
16384 handles. Existing window sampling bounds remain 4096 candidates,
256 owned windows, and 250 ms measured capture time. Each complete phase has
a one-second measured budget. A refusal remains explicit, with no partial
window list accepted as a successful census.

The native APIs do not provide hard pre-emption of a stalled call. The
collector records its elapsed budget and refuses after an over-budget call
returns; the workflow also has bounded step/job timeouts. It does not extend
the original workload to compensate for observation time. If twelve cycles
or any phase are missing, the diagnostic completeness reader refuses while
the actual partial files remain retained.

## Independent readback

The reader checks original artifact, product image, both source checkouts,
native result and raw JSONL hashes. It reruns the original sample, journal,
resource sidecar, UIA transcript, companion plan/export/check and image
validators. It recomputes the original resource medians without changing the
thresholds, warmup or base samples. A completed resource failure must retain
the original exact exception and `passed=false`; another failure cannot be
relabeled as resource-only completion.

The phase reader requires complete ordering, one process creation identity,
bounded monotonic times, exact histogram totals, PID-checked window records,
and equality between incrementally written JSONL and final snapshots. Its
success means the diagnostic records are internally complete and bound.
`full_T24_accepted`, `full_T34_accepted`, and `root_cause_proven` remain false.
The native job stays failed when the original workload or observer fails,
even if the independent diagnostic reader can read the retained failure.

## Local commands

The native collector requires Windows and the exact source checkout. The
preparer and independent reader also run on Linux. An API directory must hold
the actual `run.json`, `artifact.json`, and `job.json` responses.

```sh
python -B rust/baseline/tools/diagnostic_journal_phase_receipt.py prepare \
  --outer /path/to/original-artifact.zip --api-root /path/to/api \
  --output /path/to/new-input
python -B rust/baseline/tools/diagnostic_journal_phase_window.py \
  --input-root /path/to/new-input --output /path/to/new-proof \
  --workload-root /path/to/9cda-checkout --collector-commit COLLECTOR_SHA \
  --observe-owned-phase-metadata
python -B rust/baseline/tools/diagnostic_journal_phase_receipt.py verify \
  --input-root /path/to/new-input --folder /path/to/new-proof \
  --workload-root /path/to/9cda-checkout --collector-commit COLLECTOR_SHA
```

The workflow runs only on the named
`verification/c13-journal-handle-census-20261227` branch or explicit dispatch.
It consumes the retained Portable; no Rust build, music fetch, or product
publication occurs in this route.
