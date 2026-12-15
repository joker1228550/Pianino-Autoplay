# Dettato · shared-prediction refinement replay and lane cost breakdown

15.12.2026. Parent `77d0091883d7fc7567d9fdbd66cbcb60a7f6c6cb`. Internal diagnostic development; T18 OPEN.

## Previous QA
[Exact ac4d4295 development 49494880330](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49494880330) completed SUCCESS for Linux/Windows Debug/Release/Clippy/format, including the combined 40 Python tests. The separate real source scope/minimum-note experiment [49494880261](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49494880261) is still in progress at this read. Do not claim its result. Earlier exact fe69cb3 integrated Windows and Repairer original weights remain SUCCESS; global-probe still pending at last read.

## Reuse expensive neural predictions

Previous controlled real-source experiment runs a complete native engine for each minimum-note policy. The measured Jupiter native baseline spent 766.592 of 807.859 s inside Transcriber; it is wasteful to repeat that unchanged work for a threshold grid.

Explicit `PIANINO_DETTATO_PARTITION_REPLAY=1` only within the existing instrument-study CLI activates four fixed diagnostic policies (min_notes 1/8/16/24; ordinary baseline 30). The native source, tuning, maps, repairer, Grouper neural predictions and percussion are computed once per context. Reuse the same rows/predictions and actual decoder for each minimum-note alternative, including ordinary naming and local duplicate handling. Store only bounded decoded tracks, clone the already-computed drum tracks into each policy, then use the ordinary source-clock stitcher independently. Empty pitched contexts and cancellation handled; maximum 128s, up to eight contexts, 4096 pitched and 4096 drum notes per context per variant. Reject simultaneous independent partition probe and replay. Ordinary recognition/durable queue and baseline configuration unchanged; no threshold selected, no classifier promoted.

Four MIDI receipts are separate from the real output, ordered and bounded to 512 KiB each. Python explicit `--compare-partition-replay` validates policy/order, actual SMF event count/hash, strict source and upstream GM scores, pitch metrics, per-instrument metrics, exact event/drum identity and existing partition-probe quality. No weakening of original full-composition GM gate. Missing/malformed replay fails rather than inventing a result. The separate process min_notes=1 from the existing controlled scope run will be a useful comparison once its exact MIDI hash is available. Same-prediction replay must not be called verified equivalent to that run until checked.

## Lane breakdown

Actual earlier real measurement identified `lane_post_depthwise` as the biggest inclusive layer profile (418.531 s). Add opt-in `PIANINO_DETTATO_LANE_BREAKDOWN=1` / `--profile-lane-breakdown` for fused path: aggregate pitch mix+norm, pw1, GELU, pw2, residual times locally per worker, one synchronization per worker per block, one aggregate receipt per phase/block. No per-panel output or tensor dumps. Reports validate call counts, nonnegative times and failures. These are summed worker elapsed times, not exclusive CPU or wall-clock shares; no claim of production speedup. This allows a subsequent optimization to target the actual costly operator rather than changing kernels speculatively. No unsafe, new dependency or default profiling enabled.

## QA

Added Rust tests for replay source-clock ownership, drum preservation, distinct policies, missing/empty contexts and cancellation, plus profiled/unprofiled fused grid bit equality and timing aggregation. Evaluator self-test validates incomplete/duplicate/out-of-order/malformed MIDI receipts and lane breakdown. All new code awaits exact CI; no local Rust toolchain in this session. Existing combined Linux/Windows Debug/Release/Clippy and integrated Windows gates retained. Existing URMP workflow now runs shared replay + detailed lane breakdown on push, with manual `scope` mode still available. One native neural pass per context instead of a separate process per policy, not a measured end-to-end speedup. Earlier scope run remains untouched. Next: read both real runs and compare exact baseline/min1 MIDI identity, coverage and strict GM; inspect measured worker cost before proposing a production change. Main/stable/releases unchanged.

## Immediate QA correction

Exact 51d2ad6 [format/offline 49496826436/job 152376846146](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49496826436/job/152376846146): evaluator, corpus and queue self-tests PASS; existing combined Python steps on Windows and Ubuntu PASS. Formatter found layout-only hunks in four Rust files; applied exact CI patch and verified all target Git blob hashes: engine 4625f24c, instrument_study 5831a05d, lane 46bcaea6, lane/tests 51419c80. Native tests and real replay remain in progress; no musical/algorithm change in formatter fix.
