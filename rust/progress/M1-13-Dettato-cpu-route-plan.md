# Dettato · verified, checkpoint-aware CPU routing preflight

15.12.2026. Parent `32a2760e5673281f5a1af571bf348f6e06a708fe`. T18 OPEN.

## Completed source-clock optimization QA

Full exact development matrix SUCCESS for previous candidate. [Rate plan results](M1-13-Dettato-rate-plan-cpu-isolation.md): approximately 2.00–2.09x sampling component speed at four workers on Linux/Windows, exact FP32 output, verified impulse clock. Existing original-weight and Windows A/B still pending at observation. Retain previous resampler candidate; no whole-recognition gain attributed to it.

## Read-only native route planner

New `pianino-profile --recognition-dettato-cpu-plan ROOT JOB ATTEMPT MODE PACKAGE EXPECTED_SHA256`. Modes fresh/checkpoint/resume. Explicit caller-supplied manifest digest pins an internal inventory, not a signature or release authorization. Strict canonical version/model lock/portable and optional AVX2-no-FMA file sizes and hashes; fixed executable basenames, bounded stable reads and x64 PE header validation. Reject changed/malformed inventory, duplicate executable identity, wrong version, missing/corrupt listed worker. Uses existing directory identity, queue lease, current-attempt transition lease and immutable input verification.

Fresh or new-checkpoint route prefers verified optional AVX2 when CPU/OS reports capability; otherwise portable. New-checkpoint mode refuses an existing generation. Resume must use the precise saved target: generic process verifies exact portable or specialized manifest against job, source, version, platform, geometry and model identity, then validates every committed segment and PCM binding without running specialized code. Unavailable or unsupported required target refuses; no hidden fallback or recomputation. Ordinary checkpoint writer/restore still uses its own compiled target; the cross-target constructor is explicitly for read-only inspection. Unknown targets fail. No process launch, queue mutation, package publication, download or UI automatic activation. Future launcher must revalidate before execution and obtain trusted package identity from distribution chain; the caller-pinned digest does not authenticate a signer or guarantee post-check path immutability.

Tests exercise both CPU capabilities, optional variant absent, exact inventory, malformed/mismatched PE/digest, actual queue state, wrong engine and missing cache, both real checkpoint-format target fixtures and tampered committed block. New portable Windows CLI smoke uses actual built pianino-profile.exe, temporary portable-only pinned manifest, actual queued WAV and unchanged queue file hashes, verifies stale/missing resume and tamper rejection. This is a read-only CLI probe, not specialized-worker execution or complete T18 acceptance. Integrated into the existing Windows release matrix; no separate new Windows job. Existing original-weight queue and full regressions retained. New native QA pending.

## Release constraints

Linux whole-host AVX2 improvement already measured, but Windows full inference and specialized queue execution/compatibility still need evidence. Do not put optimized binaries in ordinary portable package or activate automatic dispatch. Main/stable/release unchanged.

## Immediate QA

Exact c77e9dd [49516637796/job 152444893327](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49516637796/job/152444893327): offline evaluator/corpus/queue/projection checks and combined Python step on both OS SUCCESS. Rustfmt found layout-only differences in recognition_cpu_plan.rs; applied exact patch and verified target blob 33eb89c153092d87d829004723b17ef2407edfe9. New native route tests and actual portable CLI probe pending. No activation or publication.

## Confirmed whole-host regression after rate-plan change

Source-equivalent 52c7ecd [49515067680/job 152439457124](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515067680/job/152439457124) SUCCESS. Actual original source/PCM proof and generic/AVX2/no-FMA research builds after resampling changes, same-runner exact historical MIDI, config, segment and stitch receipts preserved:

| Input | Generic s | AVX2 s | Speedup | Peak memory KiB generic / AVX2 |
| --- | ---: | ---: | ---: | ---: |
| pitched-smoke | 37.789 | 21.144 | 1.787 | 278096 / 277932 |
| musicnet-2628 | 290.821 | 164.643 | 1.766 | 463316 / 463200 |

Short full pre-MIDI trace exact between builds; real long pre-MIDI trace not captured. Artifact 16867430862. Prior c19ffce measured 1.550–1.566x on a different runner; do not claim the difference in speedups is caused by resampler. Both independent paired tests support AVX2 investigation. [49515067495/job 152439456753](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515067495/job/152439456753) original-weight repair suite SUCCESS; global-probe pending. Windows real interruption/host A/B not yet completed.

New route planner c77e9dd [49516637796](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49516637796): Ubuntu Debug unit/integration/doc step SUCCESS, Windows native jobs ongoing at read; combined Python PASS both OS. Corrected format exact b8d50b8 [49516826448](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49516826448) launched. Actual portable Windows CLI probe pending. No optimized worker activated, no signed package or promotion.


**Windows source proof fix + dual CPU inventory.** Two real durable queue runs and specialized cross-target refusal PASS, full A/B blocked by different staged corpus JSON SHA (Windows CRLF likely). Fix producer UTF-8 LF, keep exact prior full proof/hash, add bounded mismatch fields and 3 tests; source preflight now before costly inference, actual dual executable inventory/tamper test in same Windows workflow. [Journal](M1-13-Dettato-cross-os-proof.md). Corrected planner Ubuntu/format PASS; Windows/new exact source gate pending. No automatic activation. T18 OPEN.

