# N second failed native attempt — retained partial readback

Source `b380b57a4f09b19b4ccc36839f822067d5b0c063`; focused run `50585477661`, attempt 1; artifact `17348679658`. Original ZIP: 7,717,989 bytes, SHA-256 `e3690376fb664f25cf775cb15acddd95df1ae9d2ed67a919e79c0888eca4a496`.

This is incomplete native evidence. The original `passed: false` and **three** recorded clean exits remain unchanged: child, first parent, restarted child. The fourth close, parent PID 5760, timed out after ten seconds. No `packages/reopened` snapshot or successful final readback was created.

## Completed portions checked

The actual fixture and its six command receipts, initial and edited package inventories, immutable Reference and session receipt, imported manual Versions bytes, selected first-archive identity and restored payload all agree with the reader contracts. The new named manual payload equals the exact 689 saved project bytes. All 57 UIA reply bindings, 18 owned snapshots/observations and 33 explicit actions agree.

The initial package has two imported manual Versions. The edited package has those two, the new named manual version and a legitimate reason-3 close checkpoint. UIA shows two rows initially, three after naming, and four on restart, consistently with those bytes.

## Diagnosed close synchronization

The former wait observed only the atomic child PID reaching zero. The parent job can remain busy until its timer consumes the completed worker; the production Close guard intentionally consumes WM_CLOSE while busy. The corrected harness waits for both job and child to drain, requires no failed outcome and records a fresh owned parent snapshot before closing. No production close guard is weakened.

## Downloaded-artifact transport finding

Both parent profile inventories are exactly empty (`{}`). Actions omitted their empty directories, so the original ZIP has no `parents/before` or `parents/after` entries. The current reader requires those directories to exist. This mismatch was reported separately to root; this retention did not invent directories or relax any report field. The missing reopened package is a different, unfinished proof step and remains absent.

See `readback/partial-reader-audit.json`. There is no complete native, physical or production acceptance claim. The 213 retained original artifact members total 1,135,085 bytes; their bytes and Windows line endings are unchanged. Full binary readback still needs the original artifact.
