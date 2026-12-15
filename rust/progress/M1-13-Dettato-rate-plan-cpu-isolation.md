# Dettato · source-clock rate plan reuse and CPU checkpoint isolation

15.12.2026. Parent `ab346ba353296d821d9a3ce9dd727a23e3ad9d95`. T18 OPEN.

## Completed previous research

Linux whole-host AVX2/no-FMA is now a measured candidate: smoke 34.030→21.729s (1.566x), MusicNet 2628 262.286→169.219s (1.550x), both exact historical MIDI, smoke pre-MIDI trace exact, peak memory effectively unchanged. Full Windows/Linux previous development gates PASS. See [acoustic and AVX2 readback](M1-13-Dettato-acoustic-clock-avx2.md). Independent harmonic timing analysis corroborates 2382's annotation/signal discrepancy, but does not establish an authoritative correction. No altered MIDI or acceptance score.

## Exact reusable resampling plans (production candidate in development branch)

Previous converter rebuilt 1025 polyphase coefficient rows for every context, including the repeated 44.1/48kHz source→16kHz conversion. RateCache stores one immutable table per exact input/output rate pair; job-local pitched and percussion caches created lazily only for computed segments. Retuning remains a separate one-shot conversion (ratio can differ by segment). Drop old plan before allocation, check cancellation before installing, no shared global/cache files. Memory bound two fixed-rate tables per composition plus one temporary retuning table; each table bounded by MAX_TAPS. Preserve existing rate limits, output count, sample indices, interpolation coefficients, zero padding and original f64 sum order. Independent sample partitions use existing bounded 1–4 worker scheduler with absolute output index, no parallel reduction. Same-rate path preserves input bits. Cancelled work returns error, no partial output publication. Existing engine/source APIs remain usable.

Tests compare all output bits with the original serial Kernel::sample calculation across six rate pairs including extreme 8/192kHz and retuning, 1/2/4 workers, repeated rate plan reuse and cancellation. Separate impulse tests verify source-clock peak alignment within one destination sample, not a new musical-annotation timing correction. Release paired cache construction and rendering medians added to existing Windows/Linux QA. Performance and exact full inference to be measured; no claimed gain before actual receipts.

## CPU-target isolation and Windows whole-host replication

For compile-time AVX/AVX2/FMA research workers, Dettato checkpoint manifest explicitly binds CPU target. Portable manifest remains byte-identical to previous format. Different target digest refuses previous segment restore; no migration, deletion or silent fallback. Unit test exercises both directions and FMA variant. This is conservative future compatibility groundwork, not proof of every arbitrary compiler target-feature combination.

Reuse existing Windows original-weight durable queue workflow: generic worker's interruption/recovery/export/independent MIDI gate unchanged. Generic capability executable must confirm AVX2 before any specialized execution; build separate AVX2/no-FMA internal worker and direct host, verify ordinary inventory can be read but portable checkpoint inspection is refused without changing durable bytes. Reproduce prior MusicNet source proof; reuse already acquired eight model files rather than download again. Then existing smoke trace + fixed real 2628 A/B on Windows. Windows high-water working set via process memory counters, with terminal-read flag; live peak is explicitly only a lower bound if final read fails. Such measurement cannot nominate production candidate. Two new Python tests including actual Windows subprocess/memory and timeout. No shipping optimized executable, no automatic selector activation until Windows parity, safe package binding and resume contract are accepted. Compatible Windows operations combined in one workflow. Existing full QA and original-weight checks retained. Main/stable unchanged.

## Status

New source patch awaits CI; previous Linux exact A/B and acoustic diagnostics complete. T18 and release acceptance remain open.

## Immediate QA correction

Exact 52c7ecd [49515067752/job 152439458206](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515067752/job/152439458206) offline evaluator/corpus/queue/projection self-tests PASS. Rustfmt found layout-only differences in checkpoint.rs and resample.rs. Applied the exact formatter patch, verified target Git blob hashes ea2928d7860cc641b58673515906f423b991760e and bbc7b54a29516a45f7eff9033cac47bb44d3ee34. No arithmetic or policy change. The new OS regression, component benchmarks, native checkpoint isolation and original-weight checks remain pending; previous c19ffce Linux host result is not proof of the changed resampler. Main/stable unchanged.

## Completed exact rate-plan QA · 32a2760

[49515297500](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515297500) complete Ubuntu/Windows Debug, Release, Clippy, format SUCCESS. Raw logs [Ubuntu 152440263829](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515297500/job/152440263829) and [Windows 152440264117](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515297500/job/152440264117) confirm exact serial/parallel rate conversion on six rate pairs, impulse source clock and CPU checkpoint boundary tests in both profiles; combined 69 Python test command (platform/dependency-specific skips possible). Two Ubuntu runs replicated component measurement; Windows exact run:

| rate pair | OS | table build ms | serial render ms | parallel render ms | render speedup |
| --- | --- | ---: | ---: | ---: | ---: |
| 44100→16000 | Linux | 13.509 | 21.667 | 10.558 | 2.052 |
| 48000→16000 | Linux | 14.402 | 22.299 | 11.125 | 2.004 |
| 44100→16000 | Windows | 10.696 | 14.976 | 7.181 | 2.085 |
| 48000→16000 | Windows | 11.582 | 15.536 | 7.459 | 2.083 |

All rendered bits exact; reusable table sizes 1,148,000/1,246,400 bytes. Timing for four-second PCM, four workers, medians. Table reuse removes repeated generation, not a measured whole-inference gain. Native original-weight / real Windows queue and specialized host A/B are still active at observation. Do not claim end-to-end parity of changed resampler or Windows AVX2 acceptance yet. Portable checkpoint target remains unchanged.

Next read-only CPU route planning: [journal](M1-13-Dettato-cpu-route-plan.md).

## Confirmed whole-host regression after rate-plan change

Source-equivalent 52c7ecd [49515067680/job 152439457124](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515067680/job/152439457124) SUCCESS. Actual original source/PCM proof and generic/AVX2/no-FMA research builds after resampling changes, same-runner exact historical MIDI, config, segment and stitch receipts preserved:

| Input | Generic s | AVX2 s | Speedup | Peak memory KiB generic / AVX2 |
| --- | ---: | ---: | ---: | ---: |
| pitched-smoke | 37.789 | 21.144 | 1.787 | 278096 / 277932 |
| musicnet-2628 | 290.821 | 164.643 | 1.766 | 463316 / 463200 |

Short full pre-MIDI trace exact between builds; real long pre-MIDI trace not captured. Artifact 16867430862. Prior c19ffce measured 1.550–1.566x on a different runner; do not claim the difference in speedups is caused by resampler. Both independent paired tests support AVX2 investigation. [49515067495/job 152439456753](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49515067495/job/152439456753) original-weight repair suite SUCCESS; global-probe pending. Windows real interruption/host A/B not yet completed.

