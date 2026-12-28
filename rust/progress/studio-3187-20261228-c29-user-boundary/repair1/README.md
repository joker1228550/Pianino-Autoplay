# Boundary reader repair 1

The first native boundary run completed all fifty original cycles, detached CDB, and exited Studio normally. The original strict resource reader failed as expected. The new boundary reader independently failed because its broad module-row regex also consumed the startup disassembly line `00007ff9`278c3f30 cc int 3` before the actual `lm o` table. The original native/reader logs, empty failed readback, resource records and raw streams remain unchanged in `native-52315994154`; the full original ZIP and both exact PE files remain in the workspace location recorded by `retention.json`.

Only the new module-table parser changes. It requires one actual table header, consumes every complete row until the following thread inventory, keeps the original address bounds/overlap checks, and refuses malformed, missing, duplicate or out-of-table evidence. Two exact SHA-bound native captures each contain the same 46 loaded module ranges. Five additional targeted controls cover disassembly separation and refusal cases. All 79 USER reader controls pass locally. This regression does not retroactively change the original failed readback or qualify its aggregate observation.

The observer, four continuously armed API bodies, strict cycles, settling and acceptance remain unchanged. A new exact-source native run is pending.
