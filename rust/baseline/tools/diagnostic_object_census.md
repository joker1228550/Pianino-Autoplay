# T34 · bounded owned-process metadata

This opt-in diagnostic reuses a retained Portable, its original six workload
modules, the original 50 or 1000 cycles, and the unchanged resource gate. It
does not modify Studio, replace resource samples, increase scenario deadlines,
or count diagnostic success as T34 acceptance.

The collector observes only the Studio process launched by that workload. The
parent supplies the retained PID, process creation time, main HWND and exact EXE
SHA-256; the child checks them before and after collection. Five short-mode
observations (two in steady mode) run immediately after existing client-transition
resource samples. A separate JSON sidecar pins each exact sample and the original
failed or successful outcome. The workload and collector may have different
commits; both source sets are checked against Git objects and retained bytes.

Each observation runs in a separate locally spawned Python child. The parent
allows five seconds, then terminates only that child. Native snapshots and walk
markers have one release on every path. Collection is limited to two seconds,
4096 handles, 256 threads, 512 modules and two MiB per record. Missing APIs,
unsupported layouts, a changed owner, a deadline, unavailable module or type
data remain explicit refusals or unknown values. No partial refusal is promoted
to a complete capture.

The documented PSS flags request handles, supported type-specific metadata and
threads. Schema v2 derives type labels only from the documented `ObjectType`
enumeration when `PSS_HANDLE_HAVE_TYPE` is present. Unsupported types remain
unknown. The optional `TypeName` buffer is not requested or dereferenced.
The code never reads the type-specific union, object names, memory
contents, stack/context, VA mappings or titles. Module observations retain only
base, size and basename. There is no debugger, injected code, target-handle
duplication or handle close in Studio. PSS may itself affect timing and process
state, so this is an instrumented run, not an atomic resource census.

The existing diagnostic `ProcessHandleInformation` ABI provides numeric handle
values and type indices. Its layout is checked; it is not treated as a documented
Windows API contract. A type/index correspondence requires the same handle value
and index in both adjacent NT snapshots and a valid supported PSS object type
between them. Handle
reuse is possible: this correspondence does not prove kernel object identity or
allocation ownership. A thread start address inside a module is a start-module
observation only. It does not prove that module allocated any growing resource.

The independent Linux/Windows reader verifies exact retained input and source
bytes, invokes the pinned original reader, checks every transition/hash/owner,
and preserves the unchanged original resource result. `root_cause_proven` and
`full_t34` must remain false. It rejects duplicate JSON keys, nonfinite numbers,
extra paths/content fields, foreign process identities, unsupported flags,
oversized records, reordered/missing snapshots and changed original outcomes.

## Primary API contracts checked during implementation

- [PSS_CAPTURE_FLAGS](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/ne-processsnapshot-pss_capture_flags)
- [PSS_HANDLE_ENTRY](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/ns-processsnapshot-pss_handle_entry)
- [PSS_HANDLE_FLAGS](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/ne-processsnapshot-pss_handle_flags)
- [PSS_OBJECT_TYPE](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/ne-processsnapshot-pss_object_type)
- [PSS_THREAD_ENTRY](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/ns-processsnapshot-pss_thread_entry)
- [PssCaptureSnapshot](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/nf-processsnapshot-psscapturesnapshot)
- [PssFreeSnapshot](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/nf-processsnapshot-pssfreesnapshot)

These are diagnostic interfaces to an owned test process, not a replacement
for native resource evidence or the original acceptance criteria.

## Original native refusal and v2 correction

The first short run `52024061089`, artifact `17941429221`, faithfully retained
five `type-name` refusals and the unchanged T34 failure. Its successful reader
did not provide an observed handle census. The previous collector attempted
to decode optional name fields without requesting name information. The
refusal does not establish what bytes Windows returned or a resource owner.

The v2 collector avoids those fields completely, retains the scalar validity
flags and enum, and independently validates their relationship. A Windows
control creates its own unnamed event and requires PSS to return that exact
handle as an Event before launching Studio. Parser controls reject fabricated
labels, unavailable enums and unsupported flags. No allocation cause or T34
acceptance follows from those controls.
