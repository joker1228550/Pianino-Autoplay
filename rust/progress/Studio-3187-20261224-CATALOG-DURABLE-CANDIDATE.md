# T16 / T34: persistent catalog transaction recovery and final UIA teardown

Base `66944a2b04e07202f47d2b12a7ba67f70e3d3de4`. Candidate, not acceptance.

- Reuse the verified P09 transaction writer with separate bounded formats, stage names, shared catalog queue lease, and archive slots. Original queue/backup/history bytes and old regular staging files remain protected. No partial candidate is promoted. Detached imports keep their existing no-lease file layout.
- Exercise six actual killed-child boundaries (history, Online Sequencer and Virtual Piano, before/after publication), retries, exact archive contents, shared lease and unchanged peer and backup. Existing P09 crash tests, full Neon domain tests and native download/prefetch/P09 routes remain required.
- T34: retire the main HWND's event routing map at WM_DESTROY; final global UIA disconnect only after owner teardown, outside SendMessage and before COM apartment leaves. This fixes an omitted shutdown boundary, not evidence that recurring modal handle growth is solved. Both existing strict screens are retained, not weakened.
- Correct permissions for the same-run unsigned update's cross-run download. The already-running integrated M0 is not canceled.

## Exact c602 retained-native continuation

51532764266: format and Linux core SUCCESS; Windows core and Clippy passed, native passive/promoted/cancelled navigation passed. Actual native download probe printed CATALOG_DOWNLOAD_WINDOW_PASS, all 184 checks, 7 frames, 2 clean exits, and window-check.json passed=true with exact exe and commit. Wrapper failed on stale/absent LASTEXITCODE after invoking an in-process .ps1; it did not run P09 or T34 screens. Retained artifact 17746192807: 8957180 bytes SHA-256 75831f0320e04981d883a754c7901c441645d4eb61b19010ede74cabe3e93693, ZIP CRC valid and exact proof input identities present. Original workflow now invokes scoped scripts in independent pwsh processes and validates receipts. Separate retained continuation checks the original download evidence and only completes missing native VP/P09 and original T34 short/steady gates in parallel, no recompilation or repeat of 2872 Rust tests. Same c602 executable; previous successful Portable bank byte-identical by pin. No strict T34, live HTTP, hardware or release acceptance claimed.
