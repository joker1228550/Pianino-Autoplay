# Pianino Studio 3.18.0 production integration — WIP checkpoint

This branch preserves implementation work against the exact released 3.17.10 baseline. It is not a release and has not been compiled or functionally accepted. The root developer is still changing the production layout.

Read `WIP_CHECKPOINT.json` and `Overlay/manifest.json` before recovery. The overlay requires the pinned complete 3.17.10 Source archive from `inputs3180.json`; it is not a standalone source distribution. `prepare_overlay3180.py` verifies both trees before freezing changed files.

The proposed Windows validation workflow is stored as `Release3180/pianino-windows3180.yml`, not installed under `.github/workflows`, to avoid running incomplete acceptance code. Once owners freeze source and the production `--neon-ui3180` suite exists, install that workflow and run early native validation, then the full retained regression suite and new acceptance.

Publication remains gated on actual production screenshots, complete functional acceptance, exact package identities, signed staged update verification and a native 3.17.10 → 3.18.0 upgrade/rollback test preserving user data. The stable channel, default branch and release distribution remain unchanged.
