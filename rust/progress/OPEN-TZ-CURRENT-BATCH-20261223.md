# Current-source consolidated software gates — 2026-12-23

Product snapshot `ad2484f8cd5180e4e3f7102157db8bcd6c89e0f8`. This verification branch changes only workflow push filters and this record; all test commands, source, resource thresholds and acceptance criteria are unchanged. One isolated push launches 13 existing workflows for current-source regression; it does not cancel independent long Dettato or earlier Portable runs. No release, no signing, no physical acceptance, no merge into development. Existing coverage map (42 routes, 46 P09 scenarios) remains in OPEN-TZ-BATCH-20261223.json; this batch is supporting evidence only, not proof of all physical or strict routes.

- `pianino-rust3187`
- `pianino-rust3187-reference`
- `pianino-current-bundle-focused`
- `pianino-migration-diagnostics-focused`
- `pianino-library-audit-bounded`
- `pianino-library-order`
- `pianino-editor-focused`
- `pianino-p09-native-picker`
- `pianino-p09-focused`
- `pianino-p09-prepared`
- `pianino-studio-accessibility-focused`
- `pianino-recognition-quality`
- `pianino-output-cleanup`

Outstanding strict failures: T18 MusicNet 30-fragment strict parity and URMP Jupiter (GM42 attribution); T24/T34 repeated UIA resources and intermittent native short screen; experimental T34 host reuse migration UIA regression. Keep each failure binding until its own corrective proof. Do not rerun unchanged deterministic quality failures merely to produce another run.
