# C25: keep the calibration's real allocating frames

The Windows run confirmed the earlier xperf-help correction, then exposed a
second, separate defect in the standalone diagnostic helper. This record
preserves that failure. It does not change the unresolved T34 result.

## Exact native evidence

- [Run 52112638928](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52112638928), attempt 1,
  collector commit `68cef66167eb5f742adfa648ea90921d7725acda`.
- [Owned-heap job 161139058153](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52112638928/job/161139058153): failed.
- [Raw artifact 17976664544](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52112638928/artifacts/17976664544),
  `owned-heap-raw-52112638928-1`, 550,323 bytes,
  SHA-256 `7483319cbfef6ae0be3af7062ba6d945b6349bdadb23ae08e1897b0d1738ff4e`.
- Native compiler: Rust 1.100.1, Windows MSVC, LLVM 23.1.5, as retained in
  `original-rustc-version.txt`.

The original `xperf-inventory.json` says `status=supported`. The command log
contains the three help invocations and no ETW start. The native helper's stderr
says `heap diagnostic refused: calibration functions were folded`. Its response
transcript is empty; the collector reports `bounded helper response` and
`studio_launched=false`. No allocation stacks or Studio measurements were
obtained by this run.

`original-*` diagnostic files are exact archive bytes. The full GitHub job log
is saved as `original-job.log.gz`; its CRLF line endings were normalized to LF
before compression, and it is identified as a log representation rather than
an original archive member. The PE and PDB remain in the linked raw artifact;
their byte sizes and hashes are retained in `original-procedure-records.json`.

## Confirmed code-generation cause

The exact native PDB has two `S_LPROC32` procedure records, each pointing to
section 1, offset `0x630`, code length `0x11`. The record bytes and source PDB
offsets are retained in `original-procedure-records.json`. The corresponding PE
code, disassembled in `original-shared-procedure.txt`, loads the allocation size
and tail-jumps to the `HeapAlloc` import. Both functions' atomic stores were
absent. The global atomic was never read, so the different source-level tags did
not contribute to the program's output. Identical code was folded, and even
without folding the tail call would have removed the required allocating frame.

The original source is retained as `original-helper.rs`. The CodeView procedure
layout was checked against LLVM's
[symbol mapping](https://llvm.org/docs/doxygen/SymbolRecordMapping_8cpp_source.html)
and [procedure fields](https://llvm.org/docs/doxygen/SymbolRecord_8h_source.html).
The source and actual PE observations establish this helper defect; they do not
explain Studio's private-memory increase.

## Change and validation

The helper now reads and resets each tag with `TAG.swap(0, Relaxed)`, verifies
the expected value and reports that actual value in the allocation response.
The independent reader requires integer tags `11, 11, 29`. The existing
disjoint runtime extents, exact allocation/free lifetime and actual ETW stack
checks remain mandatory. Optimization flags, profiling scope, workload and
acceptance thresholds are unchanged.

Local validation completed:

- **21/21 Python controls passed**, including wrong/missing/non-integer tags
  and equal or overlapping allocating-function extents.
- The Windows MSVC target compiled with `-Dwarnings`, `opt-level=1`,
  `debuginfo=1` and `force-frame-pointers=yes` under pinned Rust 1.88.0 and
  stable Rust 1.101.0. Metadata and assembly generation succeeded.
- Both old compiler outputs reproduced the missing stores and tail jumps.
  Both new outputs contain ordinary `HeapAlloc` calls, distinct stores of
  11/29 after those calls, and returning frames. The exact procedure excerpts
  and compiler versions are retained in `codegen-1.88.0.txt` and
  `codegen-stable.txt`.

`check_codegen.py` inspects these concrete compiler outputs; it does not execute
Windows code. To reproduce from the repository root, with a Rust toolchain
whose `x86_64-pc-windows-msvc` standard library is already installed:

```sh
heap_check_dir=$(mktemp -d)
heap_record=rust/progress/studio-3187-20261227-c25-heap-folding
rustc +1.88.0 --crate-name old --target x86_64-pc-windows-msvc --edition=2024 \
  -Dwarnings -C opt-level=1 -C debuginfo=1 -C force-frame-pointers=yes \
  --emit=asm -o "$heap_check_dir/old.s" "$heap_record/original-helper.rs"
rustc +1.88.0 --crate-name new --target x86_64-pc-windows-msvc --edition=2024 \
  -Dwarnings -C opt-level=1 -C debuginfo=1 -C force-frame-pointers=yes \
  --emit=asm -o "$heap_check_dir/new.s" rust/baseline/tools/diagnostic_heap_helper.rs
python3 "$heap_record/check_codegen.py" "$heap_check_dir/old.s" "$heap_check_dir/new.s"
python3 -B -m unittest discover -s rust/baseline/tools -p test_diagnostic_heap_trace.py -v
```

The next dedicated Windows heap run must still prove the actual compiled
functions, PID-only ETW calibration and original retained workload. No native
success is claimed for this correction by these local checks.

`full_t34=false`; `root_cause_proven=false`.
