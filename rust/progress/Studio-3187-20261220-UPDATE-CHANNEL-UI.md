# Update channel: Neon policy, scheduler and owner return

## Status and evidence boundary

The Neon portion of the configured update channel is implemented. Its local
functional tests and Windows GNU cross-target compilation pass. This report
does **not** claim a native Windows download, installation or completed
production acceptance. The exact new A/B runtime proof is a separate gate.

The work started from `2e82bc04b08b566522aed6e796dd565c5be8f2b3`. The 19 owned
source/workflow files used for the local checks are bound by byte length and
SHA-256 in
`studio-3187-20261220-update-channel-ui/source-files.json`. The implementation
was still an unpublished working tree when these checks ran; a later commit
must retain those bytes or rerun the affected checks.

The Current backend and Current owner adapter are recorded separately. This
slice calls that backend through a bounded inherited protocol. It introduces
no publisher key, runtime URL, executable path or trust override.

## Saved policy and scheduling

The saved file remains `PianinoStudio/NeonPreview/update-settings.v1` beneath
the selected profile's local application data directory. Absence means a
read-only NotifyOnly default. Existing nine-byte `PNUPREF1` files remain
readable and are not rewritten on startup, page opening, checking or Cancel.

An explicit successful Save writes exactly 17 bytes: `PNUPREF2`, one mode
byte and a little-endian u64 revision. The existing exact-byte/path comparison
and exclusive `.writing` file still guard publication. Every successful Save
advances the revision, including Automatic → Off → Automatic. Wire epoch is
revision + 1. Zero/new-format revision and exhausted counters are rejected;
the counter never wraps. Reading remains bounded to 64 bytes.

Only saved policy drives the scheduler. A draft in the native settings page
does not change background behavior. After the exact owner acknowledges the
launch-bound channel, the scheduler requests at most one automatic check per
launch and saved revision, postponed while Studio has an owning operation:

| Saved mode | Automatic request | Explicit action |
| --- | --- | --- |
| Automatic | Ask Current to authenticate, acquire and stage for next launch | Manual Check still requests metadata only; Restart is separate consent |
| NotifyOnly | Ask Current for authenticated metadata only | Download requires its own button; installation requires a later Restart |
| Off | No automatic request | Manual Check remains available; it does not create automatic-install consent |

The scheduler polls on the existing 40 ms owner timer. Polling is not a network
request. The readonly poll counter permits the native proof to demonstrate
actual scheduling opportunities while Off remains inactive.

Ordinary Portable builds and launches without a configured trusted owner keep
the existing explicit unconfigured behavior. A local preference cannot enable
a channel or create trust. The publisher configuration remains an external
deployment requirement; this change does not invent a production feed.

The separate `current_native_proof` helper starts the unchanged application
with `--ci`, whose preferences are otherwise temporary. For a launch carrying
the new owner channel declaration only, Current now supplies the existing CI
preference-path variable from its actual selected profile and the fixed shared
relative path. It does not inherit that value from the caller. This makes the
real native Save path usable in the new proof while preserving ordinary
launches, initial trials and the old readonly owner proofs. The gate is the
owner-issued capability created only after configured Context validation.

## Protocol and stale-result handling

`PNOWNER` v1 retains its original fixed 192-byte codec, strict reserved bytes,
tags and golden tests. The additional `PNUPCH1` envelope is also exactly 192
bytes. It is used only after an optional inherited declaration matches the
complete existing bootstrap, and the exact owner returns HelloAck for the
complete LaunchIdentity. Old launches without that declaration receive no
new-channel requests. The supervisor rebinds the declaration to its actual
Studio child; it is not accepted as a free-standing environment assertion.

Metadata frames bind the complete launch identity, monotonic request ID and
saved policy epoch. Their offer reference is an owner-local opaque ID with
bounded sequence/build/length display fields. URLs, paths and keys cannot be
represented in these messages. The shared package-length bound is 512 MiB.

A saved policy change retires old pending requests before Sync. Cancel retires
its target before queuing the cancellation. Late Available, Progress and
Staged frames cannot republish a retired offer. Automatic acquisition ends
with Staged; it cannot first publish terminal Available and continue on the
same request. Manual Check and NotifyOnly end with Available. Manual Fetch
has its own request and never becomes automatic-next-launch consent.

An unsuccessful Fetch consumes the previous observation on both sides. Neon
clears Available and requires a fresh metadata check before another download;
it does not keep a Download button bound to a stale reference. Progress uses
actual received/total bytes and is displayed ahead of the previous Available
caption during a manual Fetch. Current coalesces its real worker progress;
Neon accepts only monotonic bytes with one stable bounded total per request.

The UI outbox has at most eight frames. Ordinary handshake, Sync, Cancel and
return preparation use a five-second response deadline; acquisition has a
20-minute outer UI deadline in addition to the backend's own bounded worker
deadlines. Failure closes the retained transport, removes local availability
and cannot report installation success.

## Explicit restart and cancellation

ReturnReady is a preparation reference, not a close permit. Neon creates an
initial Connecting return client and waits for the **actual wrapped Status**
from Current. It never manufactures an initial status. BeginReturn then uses
the unchanged original return state machine and requires the still-current
explicit page request and idle application.

One ClientState is retained for the complete PreparedOffer across CancelReturn
and another PrepareReturn. Its request and status counters are not reset. A
different package under the same OfferId is rejected; a new OfferId may replace
only an attached dormant session. This prevents old Begin/Commit tickets from
becoming usable after a cancelled attempt.

A typed cancellation that retires PrepareReturn may race an already queued
ReturnReady and initial Status. That exact retired reply can create only a
dormant status consumer. It never revives page consent or sends BeginReturn.
Closing the page, changing its draft, becoming busy or receiving a delayed
grant cancels the attempt. It cannot close a later page.

The existing shutdown observations remain mandatory: accepted close, actual
window destruction after that close, normal message-loop exit, completed
persistence drains and dropped App. Only then does Neon send Commit and wait
for its exact reply. Current separately observes real process/supervisor/Job
completion and reconstructs the normal verified Plan under its existing
installation, high-water and readiness gates. No opaque staged reference is
passed off as a pre-existing installation Plan.

## Native controls and readonly diagnostics

The owned update page keeps its existing 16 native controls and IDs. In a
configured channel, Check becomes `Отменить запрос` during cancellable work
or `Отменить обновление` for a staged update. Control 1006 becomes
`Загрузить обновление` only with a current Available offer. Restart remains
control 1007 and requires the separate explicit request. The ordinary
unconfigured captions and disabled states remain unchanged.

Main-window message `0x8184` is readonly and available only in CI mode. It
cannot start a request or force a result. Keys 0–16 report presence/failure,
negotiation, epoch, pending kind/id, offer kind/id/sequence, saved mode, actual
poll count, sent count, last terminal/refusal, progress bytes and dormant return
phase/activity. OfferId metric 6 is explicitly the low-63-bit diagnostic
projection; full identity is established only from the strict raw frames.

## Local validation

All exact commands, exit codes, raw logs and log hashes are retained in
`studio-3187-20261220-update-channel-ui/local-checks.json`.

| Check | Result | Scope |
| --- | --- | --- |
| `cargo test -p pianino-neon --bin pianino-neon update_owner::` | 32 passed | Original 18 PNOWNER tests plus 14 channel tests |
| `cargo test -p pianino-neon --bin pianino-neon updates::tests` | 15 passed | Policy, exact disk bytes, conflicts, links, exhaustion and concurrent saves |
| `update_settings_receipt.py --self-test` | 56 passed | Independent parser contracts; no native UI claim |
| Owned Rust source formatting and `git diff --check` | Passed | Source checks |
| Windows GNU all-targets Clippy with `-D warnings` | Passed | Cross-target compilation of the Neon executable, library and tests |
| Current native-proof profile binding, Windows GNU metadata compilation with `-D warnings` | Passed | Exact Setup/test/native-proof cfg; empty compile-only anchor, no executable produced or executed |

New functional cases cover a real-status requirement, retained replay counters
after cancellation, a retired PrepareReturn race, stale ABA policy epochs,
foreign/lost owner replies, monotonic bounded progress and failed-Fetch retry.
The existing golden PNOWNER frame and all original owner tests still pass.

The ordinary settings reader now requires the actual Save sequence:
Automatic revision 1, NotifyOnly revision 2 and Off revision 3. Retained files,
observations, restarts and Cancel all bind those exact 17-byte values. The
competing writer remains a deliberate nine-byte legacy fixture, and unknown
future bytes remain untouched. Additional negative controls reject a Save
that retained the legacy format or reused the previous revision. The focused
workflow also tracks changes to the shared channel, transport and UI adapter.

No Windows PE, network fetch, physical input, sound device or game was executed
by these local checks. Existing vendored dependency warnings remain in the raw
logs; they were not hidden or treated as product success.

## Gates still required on the publication commit

- Run the ordinary native update-settings route against the newly built A,
  including exact PNUPREF2 revisions and independent negative controls.
- Run the new bounded A/B loopback proof using actual signed Portable inputs:
  Notify metadata only, Off with real ticks, manual Off, held-download Cancel,
  Automatic → Off → Automatic with a delayed old response, explicit graceful
  restart, and durable automatic consumption on the next ordinary launch.
- Retain raw owner RX/TX, actual preference/pointer/package bytes, process exit
  and readiness observations, and inspect the real update-page PNGs.
- Rerun the original owner-return/dirty-handoff compatibility routes and the
  setup native catalogue; neither a parser self-test nor the new channel may
  substitute for those native results.
- Produce and independently read back the Portable from the resulting exact
  publication. Earlier 07e/7b/2e artifacts do not prove this new UI code.
