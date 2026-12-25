# T34: same-run held executable-image input

This separate diagnostic successor keeps all 26 original htrace source files,
all six symbol experiment files, all 340 baseline helpers, the retained d780
application, its UIA commands and its resource thresholds unchanged.

The additional input is a real executable-image file on the same Windows runner
as a new capture. A `module_capture.workload` factory adapter subclasses only
the terminal lifecycle. It performs one existing reuse50 workload. A sibling
manifest explicitly records the new worker, supervisor and kill-on-close Job;
no claim of zero instrumentation influence or cross-run performance equivalence
is made.

## Order and ownership

The original final resource observation (`after_final_exit`, both before and
after samples) completes before file collection. The existing `detach` CDB
checkpoint has disabled htrace and keeps the owned target paused. Only then does
the collector select current-run Event PCs, bind every selected checkpoint module
to its fresh terminal mapped metadata, and open that exact module-enumeration
path. System32 and WinSxS paths are permitted; basename search, UNC/device/ADS,
leaf reparse points and foreign paths are refused.

Read-only, non-inheritable file handles deny sharing for write and delete.
FileIdInfo, final NT path, mapped path, ordinary-file attributes, stable
size/write/change metadata, bounded whole-file SHA256, and an RVA-aware PE
metadata digest are recorded. Hard links are allowed; absence of ancestor
reparse points or identity of the mapping's backing file ID is not claimed.

The same worker retains those handles while the original debugger performs `qd`
and Studio exits cleanly. Only afterward can the same-process resolver receive
the held `hFile` and image path. No handle value is transferred to a child
resolver. A supervisor assigns the worker to its owned Job before releasing a
bounded stdin bootstrap; it verifies Job membership and kill-on-close flags.
Capture, symbol lookup, cache growth and output are bounded. Error cleanup closes
the Job and its descendants, all held files and the ephemeral PDB cache.

The original twelve mapped sidecars keep `disk_file_sha256=null`; they are never
rewritten as disk proof. The new sibling records describe exact sampled-RVA-byte
correspondence, not full mapped-memory equality or allocation-time module
generation. New files or identities never reattribute any older capture.

## Source and evidence boundary

The new closed import set lives solely in `rust/progress/t34_owned_image` and
its separate workflow. The original import allowlists and readers remain exact.
Both runtime and detached readback bind Git HEAD, all new files, the unchanged
legacy closures, the raw CDB frames, File ID records, five observed lifecycle
anchors and actual module/PC outcomes. Boolean-for-integer substitutions are
refused by typed comparison.

The checkout retains the pinned application's history. A preflight reads all
831 original diagnostics `PRODUCT:path` blobs and binds their hashes and current
checkout bytes before the SDK, helper or application is started. The first
owned-image attempt lacked that older commit in a shallow checkout and stopped
in the diagnostics constructor, before any Studio/UIA cycle; that failure remains
retained. Real monotonic timestamps may share a Windows clock tick. They must not
go backward, while the exact serialized event ordinals and callback details keep
their required causal order; no timestamp is incremented or delayed artificially.

New outputs contain JSON and logs, beside the unchanged capture's synthetic
fixtures and original retained application input. The system DLLs are never
copied. A bounded artifact inventory also refuses executable, PDB and dump
payloads. Downloaded public PDBs reside in a temporary cache
outside the artifact tree and are removed before completion. Image handles do
not grant acceptance: matching GUID/age, PDB symbol type, unmatched flags and
the existing symbol guards remain mandatory; every unavailable result remains
explicit.

This proves a new diagnostic input and its observed resolution outcome. It does
not establish application ownership of the remaining Event allocations, fix the
original ElementNotAvailable failure, or pass strict T34/full-TZ acceptance.
