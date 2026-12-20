# N first failed native attempt — retained evidence

Source `13cc74e44c2edd290ee42c49c7ccc27ee3533588`, focused run `50584927436`, attempt 1, artifact `17349252566`. The original outer ZIP is 7,576,368 bytes, SHA-256 `4b40d32cb8006df18f6ce777a0c2385648ed7058c90aac32dc682c7707f136c1`.

This is failure evidence. No native acceptance or physical acceptance is claimed. The bounded retention preserves 182 original artifact members (958,635 bytes), original API/run metadata, full artifact inventory and binary exclusion hashes. Raw Windows bytes and CRLF remain unchanged. The missing final independent native readback is explicit in the inventory.

## Observed defect

The owned child PID 2468 / HWND 328154 launched from parent PID 2484 and refused a duplicate session with exit 3. The Versions panel opened, but twenty valid, hash-bound UIA snapshots showed zero version rows and the message «Папка версий недоступна. Проверьте профиль Windows.» The failure was the two-row UIA predicate, after the panel-open wait; it was not an ownership or lease mismatch.

The child launcher had cleared inherited PIANINO variables and omitted its own CI recovery root. Commit `b380b57a4f09b19b4ccc36839f822067d5b0c063` supplies and validates the exact package Working/PianinoStudio/NeonPreview/Versions path only for the CI child. This report does not claim a successful runtime rerun of that correction.

## Four actual frames reviewed

Archive, plan and ready frames at 880×520 are readable with visible archive identities and clear enabled/disabled actions. Long paths are ellipsized. The 1024×640 wide frame is defective: its 880×520 top-left is pixel-identical to the earlier plan frame, with entirely black right and bottom padding. Wider-layout evidence is therefore incomplete. The revised reader rejects this exact PNG and rejects the old 880×520 UIA geometry as a 1024×640 observation.

Detailed findings are in `readback/defect-readback.json` and `review/first-four-frames.json`. Later child Versions/restored/reopened frames were not produced in this attempt. The original artifact remains necessary for full binary readback; binaries were not executed during this forensic inspection.
