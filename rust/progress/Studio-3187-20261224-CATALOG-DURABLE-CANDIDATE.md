# T16 / T34: persistent catalog transaction recovery and final UIA teardown

Base `66944a2b04e07202f47d2b12a7ba67f70e3d3de4`. Candidate, not acceptance.

- Reuse the verified P09 transaction writer with separate bounded formats, stage names, shared catalog queue lease, and archive slots. Original queue/backup/history bytes and old regular staging files remain protected. No partial candidate is promoted. Detached imports keep their existing no-lease file layout.
- Exercise six actual killed-child boundaries (history, Online Sequencer and Virtual Piano, before/after publication), retries, exact archive contents, shared lease and unchanged peer and backup. Existing P09 crash tests, full Neon domain tests and native download/prefetch/P09 routes remain required.
- T34: retire the main HWND's event routing map at WM_DESTROY; final global UIA disconnect only after owner teardown, outside SendMessage and before COM apartment leaves. This fixes an omitted shutdown boundary, not evidence that recurring modal handle growth is solved. Both existing strict screens are retained, not weakened.
- Correct permissions for the same-run unsigned update's cross-run download. The already-running integrated M0 is not canceled.
