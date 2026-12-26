# C6: actual Windows UI failures before the navigation/client corrections

This is retained failure evidence, not a passing receipt. Both ordinary native
UI scenarios failed in run **51953762126**, job **160631265890**, at remote commit
`8602965f45cd23f31a875b834364da2b1e20de17`. Its tree is
`ce4d1b8271827adbda984b68e6dcd03fd1892a04`, identical to local `e3d8c4c9`.
The independent native-lifetimes job has a different artifact and result.

The exact native product and companion built successfully. Local input binding
also passed. Both launched processes reached the real Home window and exposed
their cross-process UI Automation provider, so the previous C5 pre-window bank
refusal was no longer the stopping point.

## Assessment Escape

The personal-Assist scenario reached Learning and entered the calibration engine
state. Its last settled observation, `empty-assessment-ready`, recorded metric
`400 = 1`; however, visual inspection of its retained PNG shows **Home**, headed
“Нет открытой композиции”, rather than the assessment Ready page. The Canvas Home
return preceded calibration painting. The scenario's Ready predicate was also
insufficient: the engine metric and generic two-node UIA snapshot did not prove
that the actual assessment controls were visible.

The driver then sent the owned Escape key.
All twenty subsequent raw UIA snapshots still contained only `pianino.studio`
and the additional-panel `screen.status`, without `navigation.studio`.
The scenario stopped at `empty-assessment-returned`.

Source inspection of the exact C6 tree explains this behavior: Home dispatch
preceded calibration handling and admitted `book.home` even while calibration
was active. `home::route` consumed `WM_KEYDOWN`, including Escape. The correction
must use the shared Home/navigation visibility guard before that dispatch.

The failed `observe` operation does not retain a new metrics sample. Therefore
this evidence establishes the last successful `400 = 1`, the incorrect Home
rendering, the sent Escape, and twenty retained generic additional-panel
snapshots. It does not establish a visible Ready test or invent a final metric
sample after Escape. The corrected scenario must require the actual assessment
Ready/Start/Cancel semantics and bind the capture to that observation.

## Settings snapshot filtering

The Settings scenario invoked `navigation.settings`. Every subsequent raw
snapshot retained its selected navigation node and the correct Home explanation:
“Звук доступен после открытия композиции. Остальные разделы готовы.” None of the
seven `settings.*` category nodes appeared in the client transcript.

The exact C6 product builder creates those seven nodes. The isolated CI C#
client's `Ours` prefix list omitted `settings.`; `Snapshot` and event recording
filtered the nodes out. This is a client filtering defect, not evidence that
the product failed to create the buttons. Adding the product's exact prefix
preserves the existing process/subtree binding and strict receipt predicates.
No timeout or required category inventory needs to be relaxed.

## Retention and verification

`artifacts.json` preserves the structured GitHub artifact metadata, including
run, head, ZIP size, and digest. `job-steps.json` preserves the job-step tool
response. `job.log.gz`, both original `check.json` files, both raw JSONL UIA
transcripts, startup logs, and the two produced PNGs preserve the failing run.
Gzip files use a zero timestamp and decompress to the original bytes.

The downloaded ZIP was **8,879,773 bytes**, with SHA-256
`67b43dcdc1ae133230a029eca66daec26625dd54fadc9dde6027c5234e89de98`, matching
GitHub's artifact digest. The retained executable's SHA-256 was
`8e4d2ee6a390c2319b79e11cd8a9e0aa2a7a8d3df4d3ea9ea79f9dbc68bc2e75`, matching
both scenario receipts. All **74** C5 source bindings and **93** Settings source
bindings were checked against the exact local same-tree commit, not a newer
working tree. Every raw command line, including its Windows CRLF, was checked
against its retained byte count and SHA-256: **26** C5 commands and **23** Settings
commands.

`readback.json` records these checks, the two failure objects, first/last retry
inventories, last successful observations, and hashes of every retained file.
Both scenarios remain explicitly failed. Each process later exited with code
zero during cleanup; cleanup is not completion of the scenario. A new actual
Windows run is required to establish the behavior after the corrections.
