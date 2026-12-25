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
path. System32 and WinSxS DLLs and the one exact retained target EXE are permitted;
basename search, a general application-directory allowance, UNC/device/ADS,
leaf reparse points and foreign paths are refused. The EXE role requires its
full retained SHA256 and case-insensitive equality with the guarded target's
canonical path, also checked against `retained/bin/pianino-neon.exe`. The sibling
manifest retains that target identity, and the reader binds it to the request,
fresh terminal module path and file hash. The full terminal module map must
contain one observed Pianino executable even when no selected Event PC lies
inside it; a different target path cannot relabel that executable as a DLL.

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
rewritten as disk proof. Exact sampled-RVA-byte correspondence keeps an explicit
`imagebase_observation=null`. There is one separate comparison variant for the
exact retained EXE: `sampled-rva-except-observed-exe-imagebase`. It requires a
different raw disk metadata hash, the validated PE32+ preferred ImageBase field,
and two direct eight-byte observations from the paused owned process. Each read
must equal the actual enumerated module base. Replacing only that field in an
in-memory comparison buffer must reproduce all fresh mapped metadata, including
its sampled digest. The original disk metadata and full-file hash remain
unchanged; the held file passed to any native API is never patched.

The detached reader repeats this comparison from the exact retained EXE bytes,
rather than trusting a supplied reconstructed digest. DLLs, other fields,
multiple changes, foreign bases and partial observations cannot use this variant.
The [PE format](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format)
defines the preferred ImageBase field and distinguishes it from a loaded address;
that specification alone does not prove why a particular mapped header differs.
These bounded observations claim neither loader causality, full mapped-memory
equality nor allocation-time module generation. New files or identities never
reattribute any older capture.

## Refused images remain observable

The post-resource collector also writes a separate bounded JSONL journal. Each
attempt records its exact request and stage, the original refusal, validated
file snapshots and full-file hashes, original disk and mapped metadata, and any
completed held record. A row is flushed and synchronized before the image handle
is closed. A separate release row follows the actual close; accepted handles
remain open until the normal debugger detach and target exit. A missing row,
failed release, incomplete tail or failed journal sink cannot pass the detached
observation reader.

Only the dedicated stable system-DLL metadata correspondence refusal allows
the next selected image to be observed. The current image must still have the
same file identity, bytes and paused mapped metadata as its terminal capture.
Ownership, time, byte-budget, read, file-stability and output failures stop all
later image reads. The remaining full-plan entries stay explicitly unattempted.
Any refusal blocks the manifest and resolver, even if later images can be held.
The original resource screen remains unchanged. DLL admission has the separately
named, narrowly bounded variant below; a remaining refusal still blocks every
symbol lookup.

For a refused correspondence, the original bounded PE parser reads disk metadata
and performs two fresh mapped-metadata passes. The journal retains the ordered
RVA/length/SHA256 fragments and at most 32 spans containing 256 differing bytes.
Those spans are diagnostic observations, not complete PE or DLL payloads. A
different fragment layout remains explicitly incomplete; an exceeded difference
budget records a bounded refusal and stops further reads. Partial failed reads
retain their actual completed prefix and pass count. Whole-fragment hashes
cannot be replayed from this partial payload alone, and the reader makes no such
claim.

When within those bounds, two further direct eight-byte ImageBase observations
and a comparison against cached disk samples may help identify a differing
field. In the observation-only predecessor `8ea7b29`, even a matching comparison
remained refused. Its actual run `51787881161` retained nine system DLL refusals:
each had exactly four differing bytes inside ImageBase and two direct values
equal to its actual loaded base. That failed capture is not rewritten or reused
as a new file identity.

This successor adds `sampled-rva-except-observed-system-imagebase` with its own
typed schema and complete-only validator. A new run must repeat every file,
path, full hash and paused-process check. All five fresh RSDS metadata fragments
must have the same layout and two equal mapped passes. Only the optional-header
fragment may differ; its exhaustive spans must be exactly the differing bytes
derived from the complete eight-byte preferred and loaded ImageBase values.
Both direct field reads must equal the current enumerated base. Changing only
that validated field in the cached disk comparison must reproduce every mapped
semantic field and the sampled digest. Another changed byte, incomplete reads,
truncation, other fields, foreign paths or inconsistent observations retain the
refusal. The new variant cannot claim an exact raw-byte match or use the EXE role.

The comparison remains inside the held record, with its original raw hashes and
all spans. Global metadata read budgets count both held comparisons and refused
attempts. Only after the final full-file hash, file snapshot and owned paused
guard pass is a held attempt emitted without a refusal. The actual disk file
and held handle are never patched, copied or mapped into the resolver. This
admits a new diagnostic input to the unchanged resolver; all PDB and symbol
guards still apply. The EXE-only variant and its retained-byte replay are
unchanged. No full DLL fragment byte replay, full mapped image match, native
wrong-identity enforcement, allocator ownership or loader-cause claim follows.

Readback first writes `owned-image-observation-readback.json` after validating
the raw journal, source, full current plan, resource anchors, four or five actual
lifecycle events, Job exit and releases. This scoped result preserves the native
status, exit code and original errors. The full file-and-symbol reader then runs
as a separate required step and continues to fail when admission was refused.
A scoped verified-observations result is not a successful native capture or T34
acceptance. Output JSON is created only after its reader succeeds; a failed
reader does not leave an empty substitute receipt.

## Source and evidence boundary

The new closed import set lives solely in `rust/progress/t34_owned_image` and
its separate workflow. The original import allowlists and readers remain exact.
Both runtime and detached readback bind Git HEAD, the explicit 44-file closure,
the unchanged legacy sources, raw CDB frames, File ID records, the observed
lifecycle anchors and actual module/PC outcomes. Boolean-for-integer substitutions are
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

A fresh capture can contain application PCs as well as Windows PCs. The entire
request and reference set stays visible. A target EXE without its private PDB is
explicitly unavailable for symbol lookup; its PDB name is not sent to the public
Microsoft server. Supported system DLLs continue through the original strict
PDB guards. The first complete owned-image capture contained such an application
module, which the earlier system-only file policy refused; that unavailable
result and its failed resource screen remain preserved.

This proves a new diagnostic input and its observed resolution outcome. It does
not establish application ownership of the remaining Event allocations, fix the
original ElementNotAvailable failure, or pass strict T34/full-TZ acceptance.
# Owner GUI thread identity

The owner-thread successor records the return value of
`GetWindowThreadProcessId` for the existing owned main HWND before the debugger
constructor enables handle tracing. It opens only that thread with
`THREAD_QUERY_LIMITED_INFORMATION | SYNCHRONIZE`, without inheritance, and holds
the observer's thread handle until the normal detach finishes. The existing
owned process handle, process and thread creation FILETIMEs, queried PID/TID,
handle flags, two immediate wait results, and both window queries are checked.
Creation times are immutable identity observations; only the monotonic clock
orders operations. A live thread's undefined exit time is ignored.

Every original raw frame receives one observation while the same owned debugger
is paused. The frame filename, ordinal, phase, PID, bytes, SHA256 and debugger
nonce are retained. The old twelve-frame sequence, resource samples, fifty
cycles, image guards, symbol resolver and retained product are unchanged. The
new observer does not send target messages, call UIA/COM, suspend threads, open
Event handles, or alter the strict resource thresholds.

`owner-thread.json` is mandatory in this successor's artifact and bound to the
exact source, run, Job, process, capture nonce and overall result. Both detached
readers validate the closed observation and join the current raw allocation
TIDs to the continuously held owner thread. A matching TID identifies an
allocation on the owner GUI thread during this capture; a different TID names
another thread. Other thread generations, COM apartment state, cache policy,
Event ownership, allocation-slot generation and the cause of the outstanding
resource change remain separate questions. This observation does not accept
the full T34 resource requirement.

The observer closes only its own query handle, including on constructor,
debugger, sampling and detach failures. Initial and secondary cleanup failures
remain distinguishable in the retained report. Windows native verification is
required; fake-API and offline controls alone do not establish these API results.

API contracts: [window thread](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowthreadprocessid),
[OpenThread](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-openthread),
[GetThreadTimes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getthreadtimes).
