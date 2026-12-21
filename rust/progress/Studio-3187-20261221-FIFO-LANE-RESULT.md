# Pianino Studio 3.18.7 — FIFO archive, mixed clock and LaneNet evidence

21 December 2026. Development only; Ordinary remains UNCONFIGURED, production defaults unchanged. No release or physical acceptance promotion.

## 1. Previous revision: completed checks
- Source `2e90a5810a5c6c46bd6bddb87fcd9b1f5927d04e`: [full matrix](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50786328849) SUCCESS. Linux 2347, Windows 2639 Rust passed per debug/release profile, zero failures, respectively 33 and 38 ignored; 50 targets. Python 265 collected per OS (5 skipped Linux, 4 skipped Windows); Clippy and numeric review passed.
- [M0 Windows/Portable](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50786328801) SUCCESS. Artifact 17431779754 SHA-256 `f6c5b56c23956e002e7342f9f0edbb3886729a16a0405bd4f8ab3b6df218d035`, outer CRC checked. Inner Portable 29566249 bytes SHA-256 `c8b12507130c24b477e90a3cccbe08701c625b2daa7870dd9dcbed591c824fc9`; all 15 files and 14 checksum lines verified. Two exit-zero processes, 22 UIA commands; home/studio/source frames at 880×520, 96 DPI, 125% text viewed, no blocking overlaps; Studio metadata intentionally ellipsized. Physical devices and other display configurations not accepted.
- [Synthetic mixed-clock regression](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50785150463) SUCCESS on d9bfa4d8. Artifact 17432597153 SHA-256 `2e9e7ef6df55ca1a6a879cd2fddfac4ea49d8d43d93348f6755f9eaa43252276`; independently checked seven SMF, 25 notes, exact timing/velocity/drum identity and raw lineage, four program relabelings, ordinary control exact. Three cases retained upstream GM scores 3/7→7/7, 6/6→6/6, 12/12→12/12. Uniform ratios only (v1); not proof of mixed v2 or real quality.

## 2. Five recorded sources: mixed v2 result
[Recorded run](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50785724933), source `d9bfa4d8f830c8c1f77ba73a4f146ee860c73677`: native and measurement SUCCESS; candidate-quality FAILURE. Five reference + five scope + one ordinary processes exited zero, no timeouts. Three candidates, two refusals. 1508 annotated notes, 1451 ordinary notes, 630 candidate notes across three candidate files. All five ordinary baselines byte-identical to de99e691 run 50733848855; Spring/2416 candidate MIDI also unchanged, Jupiter ordinary control identical. Independent readback checked nine actual SMF, 44 process-output file hashes, exact nonprogram counters and raw lineage for all three candidates, 66 changed programs, all four v2 windows' origin and duration using their local ratios. Artifact 17435655489, 364824 bytes, SHA-256 `e94e53f7b265a097a20f931efa0ce3f7e7257c867942b028cafd5608ec1d7f8c`; CRC and 102 members checked. Evaluation JSON SHA-256 `7681127b6d6d099d5c83e18825dd9e2c67c521d5be2821b6d504e2689f6362bf`. Host receipt SHA-256 f89ecd1346a3499baa5cd8eb66398936fb979d1c4157c76781c1c9174b3fffce; not independently rehashed binary in this readback.

| Case | Status | GM onset F1 vs annotations before → after | GM onset F1 vs upstream before → after | Relabeled |
|---|---|---:|---:|---:|
| Jupiter | v2 candidate | .588235→.892734 | .597222→.986111 | 58 |
| Spring | v1 candidate | .889435→.884521 | .980296→.975369 | 1 |
| MusicNet 2382 | FIFO refusal before source decision | .292290→— | — | 0 |
| MusicNet 2416 | v1 candidate | .721934→.735751 | .961268→.982394 | 7 |
| MusicNet 2628 | FIFO refusal before source decision | .890798→— | — | 0 |

Jupiter mixed-tuning refusal resolved (one actual context ratio differs); strict candidate gate passes on this case, but annotation partition merge/split pairs 3995/0→141/246 and upstream 4730/0→55/85; nonregression remains false. Spring worse, 2416 still partition-nonregression fail. 2382 now exposes prior masked FIFO refusal, 2628 remains FIFO refusal. Actual baseline-fifo-conflict-v1 witnesses independently validated against baseline SMF attack/release multiplicities, not reconstructed raw note identities:
- 2382: pitched GM40, pitch58, attack/release/velocity [60530,67260,101], [63919,67147,56].
- 2628: pitched GM0, pitch62, [129931,132780,66], [130904,132275,73].
No automatic bypass of the old scope guard. No candidate accepted; no quality or holdout promotion.
Native 1751.564 s across 181.696 s of audio, RTF 9.640; reference 590.331 s, RTF 3.249. Different runner from earlier 2994.640 s, **not controlled acceleration evidence**.

## 3. LaneNet profiling
[First run](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50793336940) failed one negative test because RSS of comparator rather than candidate was altered; corrected test only, no gate relaxed. [Final run](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50793479995) SUCCESS all jobs on `50bc78513e479c977175925d7f1ce7f0a361bb2d`. 48 Python tests each OS (21 added, 27 existing), seven isolated original-weight native processes on identical host and pinned 1.5s smoke, forced two workers, 57 Lane calls each; no retries and no additional upstream inference. Independent readback job SUCCESS. Artifact 17433469170, 53670 bytes, SHA-256 `2f51b6347d0d9a88fe600f7eabe08a4f1d075d7f99a18895d1a40653ea85d956`; 35 file bindings and raw per-call worker ordering independently checked. Seven MIDI SHA-256 equal `21e0e205a98ee037b382a8c3b0d04da15457f4942f1a240ddd72a3f1ddc3905a`; exact raw trace and geometry.

| Kernel | Round 1 wall s | Round 2 wall s | median wall s |
|---|---:|---:|---:|
| Wide | 33.684556 | 34.129466 | 33.907011 |
| Split | 29.377896 | 29.416363 | 29.397129 |
| Pair | 28.471963 | 28.620738 | 28.546351 |

Wide control without worker breakdown 33.935694 s. Peak RSS all arms 275636–275956 KiB. Pair ~2.89% lower median wall than Split, not >=3% in both reversed rounds; no qualification/promotion. Worker pw1+pw2 ~78–82% of worker elapsed sums; GELU ~15–18.5%; these sums are not exclusive CPU or wall and must not be added to outer stage. ExplicitFour also slower than Wide in four measured shapes (repair-parallel 156725235983 passed); global-probe is separate. No default/kernel or actual production speedup claim. One synthetic source, not normalized full real recordings.

## 4. Interval-preserving MIDI archive (explicit experiment)
Functional source `efdb9e28496a93075bc3bff5d7ae01aafb05d353`, formatted `c2ae67cf4342f030eaffdad22f0961f1e7be2ec4`.
Extract canonical interval quantization; add deterministic greedy nondecreasing-release lanes per GM/pitch, share lanes across pitches and use same-program independent channels. Preserve original full-archive note multiplicities, ticks, velocity, GM and drum flags; verify with actual parsed output. FIFO-compatible pitched cases retain original ordinary bytes, old ordinary entry point remains unchanged. Up to 135 melodic routes / nine ports; ambiguous drums and route exhaustion reject rather than alter notes. Existing separate Studio piano preview may merge intervals; no claim of lossless preview or actual player routing. Bounds and cancellation retained.
Explicit CLI `--dettato-native-lossless MODELS INPUT.wav NEW.mid [--cancel-file FLAG]`; no overwrite, incompatible-probe preflight, ordinary and scope guard unchanged. Not integrated into production playback or scope default.
[Initial CI](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50795004661): native Linux/Windows debug/release, Clippy, 21 Python tests each PASS; formatter alone failed two test-file whitespace hunks. Exact pinned rustfmt patch verified by target blob f47cccf67a8f3b7b2bd4e9cafde4f428e94187d7. [Final focused CI](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50795605148) SUCCESS all three jobs. 205 Rust passed per OS/profile, zero failures, 15 ignored; six added writer tests, one added CLI test, including 4096 release sequences checked against independent minimum-lane oracle, equal-onset velocity, original full GM range, route cap and drums refusal. New explicit archive still needs real 2382/2628 inference/serialization comparison and external/native player acceptance; cannot claim these recordings repaired just from synthetic tests.

## Next gated direction
Targeted actual 2382/2628 archive proof, then separate candidate integration with validated multi-route reader (no relaxed quality gates); real independent 30+ corpus and quality acceptance; controlled CPU improvement targeting pw1/pw2, no promotion until reproducible; physical Windows/audio/MIDI/playback and release signature/production feed are OPEN. Full §13.4 remains OPEN. No intermediate release published.
