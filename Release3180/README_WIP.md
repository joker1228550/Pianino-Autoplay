# Pianino Studio 3.18.0 production integration — native candidate

This isolated branch contains a frozen overlay over the exact released 3.17.10 Source archive and an active Windows native feedback workflow. Read `WIP_CHECKPOINT.json` for the current source identity and declared gate scope. This remains a candidate, not a release.

The parent recovery checkpoint is e44b389e91acebc730dffe4cac65780324e54426. The current source is reconstructed only from the pinned archive in `inputs3180.json` and `Overlay/files`, with complete baseline and candidate tree checks.

The early scope compiles the actual production solution twice, verifies deterministic outputs, runs 35 main UI/session checks, 39 overlay checks and 19 native MIDI-card checks, then retained core/manual/pause/overlay regressions. Native screenshots come from the actual production Form and owned native windows. Controlled audio/import boundaries do not establish audible output or live game compatibility.

A successful early run is not release acceptance. Complete retained regression and functional review, exact package identity, local signing, staged signed-feed verification and real 3.17.10 → 3.18.0 update/rollback preserving user data are still required. This workflow does not sign, publish or modify the stable channel.
