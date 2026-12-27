# C25 read-only review of the exact C22 resource failure

No application ownership defect was established by this review, so no product
runtime change is justified by it. The purpose is to retain the actual trajectory
and the source areas inspected while the separate bounded heap diagnostic is
being calibrated. The original T34 failure remains open.

## Authority and reproducible observations

The input is the completed C22 steady workload from
[run 52090916774](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52090916774),
[job 161069451309](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52090916774/job/161069451309),
source `e94f64946b3ea17d4744516c16e278d1edbf7620`.
[Artifact 17968139507](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52090916774/artifacts/17968139507)
is `authority-strict-steady-52090916774-1`, 95,778,785 bytes,
SHA-256 `06f6c1761076ac8abf4318e87deb0b364d5b907f93dabc0e03a1448e0e6e9ef6`.
The downloaded archive's size and hash were verified before extraction.

`original-cycles.json.gz` and `original-cycle-progress.jsonl.gz` are deterministic
gzip representations of the exact archive members, with no changes to the
decompressed bytes. `authority.json` pins both representations and the original
members. It also pins 11 inspected source files at the exact C22 commit and
states whether each is present in the original measured source closure.

Run `python3 -B rust/progress/studio-3187-20261227-c25-c22-ownership-review/readback.py`
to reproduce `observations.json`. The reader verifies the retained byte pins,
requires equality between all original progress rows and `cycles.json`, checks
the 1–1000 sequence and one PID, and preserves the original failed result. It
does not replace the original acceptance reader or introduce a resource gate.

The native run completed 1000 cycles in **284.657 seconds**. Its unchanged
resource predicate reported private growth **17.2179289%**, from baseline median
53,002,240 to final median 62,128,128 bytes. Handle medians decreased 262→253,
USER medians decreased 14→13, and GDI remained 51.

The first and last settled rows contain 52,998,144 and 62,128,128 private bytes:
a **9,129,984-byte** difference. This separate descriptive comparison uses the
first raw row; it is not the baseline median used by the acceptance predicate.
Across the 999 adjacent row pairs, private bytes increased 148 times, decreased
5 times and stayed equal 846 times. Growth is present in each successive block
of 100 cycles:

| Cycles | First private bytes | Last private bytes | First / last handles |
|---|---:|---:|---:|
| 1–100 | 52,998,144 | 53,956,608 | 262 / 263 |
| 101–200 | 53,956,608 | 54,931,456 | 263 / 264 |
| 201–300 | 54,931,456 | 55,828,480 | 264 / 262 |
| 301–400 | 55,828,480 | 56,770,560 | 262 / 262 |
| 401–500 | 56,807,424 | 57,630,720 | 262 / 260 |
| 501–600 | 57,630,720 | 58,851,328 | 260 / 260 |
| 601–700 | 58,851,328 | 59,355,136 | 260 / 255 |
| 701–800 | 59,355,136 | 60,395,520 | 255 / 255 |
| 801–900 | 60,395,520 | 61,460,480 | 255 / 255 |
| 901–1000 | 61,460,480 | 62,128,128 | 255 / 253 |

The final UIA client exit reduces private bytes by **1,961,984**, to 60,166,144.
That remains **7,168,000 bytes above the first settled row**. This observation
does not assign the unreleased part to any allocator or ownership path.

Every one of the 1000 settled rows has the same custom provider counters:
59 created, 38 dropped, 38 successfully disconnected, 21 in the live registry,
0 retired and 0 disconnect failures. The accounting balances, but those counters
do not enumerate native/system providers or all allocations in the process.

The previously retained
[C22 owned-window observations](../studio-3187-20261227-c24-c22-resource-facts/README.md)
contain 54/54 snapshots with no refusals. The first Close removes 30 HWNDs;
later settled snapshots do not show accumulated owned HWNDs. That independent
sidecar is not an enumeration of every USER object or a heap-allocation trace.

## Ownership paths inspected at the measured source

| Area | Concrete source behavior inspected | Remaining limit |
|---|---|---|
| Native diagnostics panel | Deferred close retains one serial-checked panel until destruction; drain drops that panel; font replacement/drop deletes owned fonts; timers are stopped; pending work owns cancel/join. | Static review cannot establish the lifetime of every native allocation made while creating controls. |
| Custom COM provider registry | Initial registry reference, temporary event references, `AddRef`/`Release`, revocation/disconnection and final `Box` drop were traced; the observed counters balance. | Outstanding references owned by Windows or a client are outside these counters. |
| Published semantic scene and events | Scene/index replacement drops the previous containers; shutdown clears them; event variants and temporary provider references are released; callback diagnostics are bounded scalars. | Repeated allocations and allocator-retained commit are not measured by a container's logical size. |
| Text ranges | Each range retains its provider and releases it on drop; temporary SAFEARRAY ownership and failure cleanup were inspected. | Client/system retention requires actual lifetime evidence. |
| Native painting and subclassing | Temporary pens are deleted, paint/DC state is paired, font ownership is explicit, subclasses remove themselves at native destruction, and the bounded pixel buffer is reused. | Constant GDI count does not prove constant heap consumption. |
| Diagnostics journal and client route | The journal uses bounded channels/state; the original close workload was read together with its real client binding and action path. | UIA/system allocation behavior cannot be inferred from the workload's own bounded containers. |

This inspection did not reveal a definite missing release or growing product
container. It also does not prove the absence of a leak. Private commit can
include live heap allocations, heap pages retained after frees, virtual
allocations and other process state; the retained counters do not distinguish
them. The next useful evidence remains actual allocation lifetimes and allocating
stacks on the exact owned PID, with the original failure and workload preserved.

No forced GC, cache switch, warmup change, resource threshold adjustment or
product lifecycle modification was made. `root_cause_proven=false` and
`full_t34=false`.
