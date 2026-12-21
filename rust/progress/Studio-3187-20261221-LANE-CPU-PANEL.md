# LaneNet CPU cache panel experiment — 21 December 2026

Parent `cce594cca7cbda690a746f9b40400dbbf7afcf43`. Previous original-weight result: Pair median wall 28.546s vs Split 29.397s, under 3% in at least one order; no promotion. Worker elapsed sums are not exclusive CPU.

- Add explicit forced-only `pair-panel` candidate: process 16 input rows across all output blocks, reuse existing Pair accumulation and weight storage, no unsafe code, FMA, changed order of terms, new dependency or default selection. Smaller working panels may improve locality; this is a hypothesis, not a measured improvement.
- Exact scalar bit tests around panel boundaries, representative projections, signed zero, nonfinite refusal, cancellation; legacy calibration remains Wide/Split only.
- Eight original-weight smoke runs in reversed orders, controls Wide/Split/Pair, exact trace/MIDI/geometry gate, GNU time user + system CPU (distinct from elapsed time), RSS, wall and Lane inclusive elapsed. Require >=3% on CPU, wall and lane elapsed against every control in both rounds and <=1% RSS growth before nominating follow-up. Separate readback recomputes evidence, no repeat inference.
- Status: implemented for CI; measurement not yet available. Single synthetic source, no real-recording speedup, production promotion or physical/release acceptance. If candidate fails, retain the negative result; do not adjust gates to promote it.

First run [50800198395](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800198395): offline contracts passed Linux/Windows. Measurement failed before compilation on one pinned rustfmt hunk; no inference. Applied exact CI patch; expected packed.rs blob `75a624484662fa4e63e43eaf9fea64eb1f1a453b`. Repeat required; no speed claim.
