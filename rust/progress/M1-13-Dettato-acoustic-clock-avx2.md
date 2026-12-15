# Dettato · независимая акустическая проверка времени и AVX2 host A/B

15.12.2026. Parent `5030a6a332f115fd4a576183fdab26298fe82654`. T18 открыт.

## Evidence-driven decisions

Completed [projection lab](M1-13-Dettato-projection-and-clock.md): all original arithmetic tests and bitstream comparison passed across Windows and Ubuntu. Generic interleave rejected, existing Wide when compiled with AVX2/no-FMA roughly 1.97–2.05x Linux and 2.41–2.65x Windows at component level. No production instruction-set or dispatch change. Need full-host same-runner evidence before selecting a safe optional optimization. The original source-clock issue on MusicNet 2382 is unresolved; do not change official annotation/MIDI or loosen thresholds.

## Acoustic time evidence

Recreate exact three measured MusicNet WAV/CSV pairs and staged excerpt proof with prior importer. Compare the whole proof to previous artifact, including exact PCM and CSV identities; verify source again afterwards. On original PCM16 clock use centered STFT at 2048/4096 samples, hop 220 source samples, positive log-energy rises across first four pitch harmonic bands, robust positive-rise scaling, bounded FFT batches. Stereo energy averaged without destructive waveform downmix. Fixed interior pitch/onset cohorts with exact duplicate and boundary counts, ±250 ms controls, fixed offset/drift grid and cross-half transfer. Analyze annotated notes and existing native onsets separately, no refitting the earlier MIDI matching score. Centered-window spectral rise may peak before an attack; polyphonic harmonic activity cannot identify physical instruments or by itself prove erroneous annotation. No source transforms, no changed accuracy metrics, no inferred source-alignment correction.

Four tests (two stdlib geometry/dedup, two numeric synthetic including anti-phase stereo/known 120ms offset and silence). Local independent NumPy implementation of core spectral/fit predicates verified both resolutions on the generated stereo fixture: known delayed events have much lower unshifted contrast, constant fit -130/-150ms, held-half contrast improves in both directions. This is not the full repository test or real acoustic finding. Numeric tests run with pinned NumPy in dedicated job; combined OS suite also runs them when NumPy available.

## Whole-host build comparison

New standalone diagnostic harness uses existing native model inventory, graph checks, measured subprocesses, source geometry, canonical SMF and single-context trace identity. Compare generic and compile-time AVX2/no-FMA internal executables with the same forced Wide operator and sanitized diagnostic environment. Generic CPU capability test before specialized binary build/execution; no unsupported CPU risk or change in shipped flags. Reuse verified real corpus and exact eight original assets. One fixed pitched smoke trace and one fixed real 2628 excerpt, alternating run order, no simultaneous inference. Exact status, historical MIDI bytes, native config, segment/stitch and short trace required; long case explicitly not a pre-MIDI trace gate. Measure wall and high-water RSS; nominate only for further independent replication if all exact, >=3% gain and <=1% RSS increase on both. Do not ship binary or claim universal CPU support. Four new stdlib receipt tests. Linux A/B first; compatible Windows Python tests integrated into existing matrix. Windows full-host run needed before a Windows production decision.

Workflow uses one source acquisition for acoustic and build comparisons, no Torch or upstream inference repeat. Prior artifact finite retention; fails on absent or changed evidence. New source/host QA pending. Main/stable/release untouched.

## Initial exact QA readback · c19ffce

[Real research 49512707750/job 152431318401](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49512707750/job/152431318401): pinned numeric environment and all eight new tests step success; previous exact measured artifact download success; reproduced three original pairs and staged PCM success; independent two-resolution harmonic activity review success. This last mandatory successful step includes prior proof equality and post-verification. Actual per-case acoustic contrasts still need reading from completed job logs/artifact, not inferred from step success. Generic capability check success, weights success, compile pending, native comparison pending. No new full-inference speedup claim.

[Combined OS 49512707635](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49512707635): formatter success, rust (ubuntu-24.04) combined Python command success, job in_progress/open; rust (windows-2022) combined Python command success, job in_progress/open. Test command contains 67 cases, numeric fixtures may skip if NumPy absent in default OS environment; dedicated pinned environment runs them. Main/stable unchanged; T18 remains open.

## Confirmed real acoustic and whole-host results (c19ffce)

[49512707750/job 152431318401](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49512707750/job/152431318401) SUCCESS. Verified exact re-acquisition of all three PCM/CSV pairs, original graphs, and both native research builds. Actual raw logs:

| Input | Generic s | AVX2/no-FMA s | Speedup | Peak KiB generic / AVX2 |
| --- | ---: | ---: | ---: | ---: |
| pitched-smoke | 34.030 | 21.729 | 1.566 | 277860 / 277964 |
| musicnet-2628 | 262.286 | 169.219 | 1.550 | 463084 / 462988 |

Both historical MIDI hashes, status, configuration, segment/stitch receipts exact; smoke full pre-MIDI trace exact. Long 2628 pre-MIDI trace not collected. Linux single runner paired results nominate specialization for Windows replication; no global runtime activation or signed package. Artifact 16866751129 upload SHA256 b40dabc4cc57743a946bc46e78c3c0d79d580d5d510955fbcfc501a7d5f558a3.

Acoustic contrast (normalized harmonic flux, not F1): 2382 annotation 2048 FFT .16216→.42065 with fitted +110ms/-3000ppm; 4096 FFT .18845→.47153 with +175ms/-6000ppm. Native onsets strongest near original source clock, +10ms/0ppm and +5ms/0ppm, .60904→.68171 and .74135→.75598. Both fixed annotation halves improve under cross-half fitted shift/drift at both resolutions, unlike 2416/2628 mixed or negative transfer. This corroborates annotation-vs-signal discrepancy in 2382 independently of neural matching. Centered FFT, harmonics in mixture, selection bias and unverified official-archive equivalence prohibit claiming definitive annotation error or correcting the production clock. Official MusicNet 2382 pitch F1 .363636 unchanged.

[49512707635](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49512707635) complete Windows/Linux Debug, Release, Clippy, format and projection lab SUCCESS. Dedicated numeric eight-test environment SUCCESS. Prior global bypass rejected; no new classification threshold selected.
