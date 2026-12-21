# Pianino Studio 3.18.7 — bounded LaneNet worker profile and FIFO witness readback

Prior mixed-clock code 2e90a581; no Rust inference, model or production default changes in this block.
Existing archived profile has 2856.733 seconds inside Transcriber, 1563.059 seconds
nested lane_post_depthwise, but no per-worker decomposition. The latest isolated
ExplicitFour microbench from repair-parallel job 156725235983 measured 7073756 vs
8015848 ns (368→736), 6991589 vs 7945020 (736→368), 10643852 vs 12070824
(368→1104), 2930722 vs 3340560 (192→576); all exact, ExplicitFour slower.
Do not activate it on that evidence.

## Bounded source-bound experiment
Run on the already pinned 1.5 s synthetic pitched-smoke WAV, fixed two workers,
same fresh release binary, original eight asset hashes and four graph check.
Seven serial native processes: wide with layer profiling and trace but no
worker breakdown; then wide/split/pair, then pair/split/wide with worker
breakdown. No upstream processes, repeats beyond this fixed plan or automatic
promotion. 180 s per-process timeout, 35-minute job limit. Every result must
match the historical exact smoke MIDI, actual complete raw trace, source
geometry and configuration (except forced kernel), stage sequence and lane
call count. Validate each lane invocation's five worker rows in order rather
than only aggregate call counts. Report actual wall/RSS, lane inclusive wall
and sums of worker elapsed times for mix/norm, pw1, GELU, pw2, residual.
Do not add nested times to parent stage or describe worker sums as CPU usage.
A candidate Pair qualifies for further testing only if both reversed orders
beat BOTH wide and split in wall and lane time by at least 3%, with peak RSS
growth at most 1%. One synthetic source and two repetitions cannot establish
real-recording quality, physical-device performance or speedup acceptance.
Independent CI readback recomputes from uploaded raw logs and MIDI; no
second inference. Original source WAV and weights are not uploaded.

## FIFO evidence
The separate readback checks native baseline-fifo-conflict-v1 witnesses.
It binds early refusal and actual ordinary MIDI hash, same drum/program/pitch,
strictly ordered attack tick/velocity with inverted releases, and verifies
attack/release multiplicities in the serialized track. No inference, no
invented original owner identities, no change to timing or pairing guard.
A missing witness is recorded as not observed, not fabricated.
Run on the completed fixed-five artifact with:
python -B rust/baseline/tools/dettato_pairing_witness.py --evidence PATH --output NEW.json
The new native mixed-clock five-case run must finish before its raw witness can
be accepted. Full TZ remains open.
