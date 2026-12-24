# 24 December 2026 — queue owner fix, exact manual package and real negative model result

## Exact new manual package

`28ad431f73d6365c36d7a4988fcdff96bded3594` completed all four software workflow suites (full Rust 6/6, M0 verify, owned UIA 3/3, migration/readback 2/2). Original [M0](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51564452617) optional internal update/soak jobs were skipped, not accepted. Actual extracted 15-file Portable, 128 stock imports in ZIP/folder/Rust-folder, four ranked speeds, nine exported rows and manual feedback SUCCESS. Artifact 17761382564, 83641397 bytes, SHA-256 e2b4914b744c1eb4910c4fadc9ae87bfe612180b287dbc94ba7eef72500744c7. Downloaded and independently checked exact outer hash, extracted original inner 30204421-byte archive, SHA-256 046730577056ef0b413eae42367dc2875ff35c4731ab2c86aa50f89f4d30b82c; all 15 CRCs, all 14 SHA256SUMS members, build.json exact commit/version and exe SHA afc7ac8292c7de113d5cec5e52d113ba2b4b98eac3e58c6da7012fb6cb8cbef8. No package files rewritten. This is an unsigned separate test version with waveform reduction, audio object identity and borrowed UIA. Latest selected-cursor and queue disposal not included. No production update channel or release acceptance.

## T12/T15/T34 actual queue source repair

Pending boxed work was destroyed under the persistent owner mutex; this could execute captured destructor under the lock. Move retirement outside mutex, notify owner, preserve cancellation, one active+one pending bound, stale result refusal, panic policy and non-joining close. [Exact candidate 51568261383](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51568261383) SUCCESS on both OS, 6 lane and 14 queue tests each, 2 ignored total, full Clippy/format/native build. New deterministic barrier test asserts captured resource disposal can acquire the state lock during replacement and closure; retired work never executes. Exact two source blobs integrated at 5380ad1c108e77fdc87c7394012090a729c45fb1; current full gates launched, no physical/UIA resource claim.

## Exact combined staging

All-safe source `73ffee25` created with prior 28ad and exact 8dbf759c cursor blobs, no overlapping product edits. Initial branch name did not activate full Rust/M0; corrected explicit workflow path and branch filters at `22c522451355c222b3dead392cb77a7e4ccb4fa2` on `verification/current-retirement-transfer-combined-all-safe-20261224`. Seven exact combined gates, 5/7 SUCCESS at observation. Preserve current 5380ad1c and previous soak jobs. This composition excludes the later queue repair. Do not promote before exact current acceptance.

## T18 real result, reject unchanged candidate

[51567150096](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51567150096) all 9 jobs SUCCESS as diagnostic. Six pinned MusicNet excerpts: all six historical native baseline MIDI byte-identical, regenerated upstream metric records exactly reproduced for 1819/2106/2416 only; 1759/2303/2382 failed historical equality. Candidate actual splits 0, changed outputs 0. Previous `eligible=3` means only identity/nonregression eligibility, not improvement or admission. 0 cases justify promotion. Preserve ordinary strict 26/30 failure. No weights/threshold change. Summary artifact 17759464342.

## T34 stable query-family diagnostic

[51568153713](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51568153713) both jobs SUCCESS diagnostic; twelve fresh processes, 600 actual samples. Native idle stable 213/207. Enumerate 247→247 / 245→247, properties 245→247 / 247→247, parents 247→247 / 245→247, patterns 247→247 both, full snapshot 247→247 both. Event histogram changes +3 enumeration round2, +2 properties round1, +2 parents round2; other deltas zero. All ten final UIA handle medians 247; no provider generation retirements, raises, listener probes or API failures; cached properties had no additional return calls. No consistent family cause; three strict bounded screens fail. Preserve original 50/1000 failures; do not warm up until stable merely to mask a problem. Evidence artifact 17761825544.

## Optional physical owner observer

Standalone passive PowerShell script, independent reader and tests at `0e065ba0`, [51569429261](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51569429261) 2/2 SUCCESS. Selected exact Studio PID and package hashes, numeric resource samples, elapsed duration and OS build; no keystrokes, audio, profile inspection, machine identifiers or game automation. Real hosted short smoke: 3 samples, elapsed 10143ms, max gap 5007ms, complete and exact final bundle binding. It does not establish physical usage, workload equivalence, T24/T34 or release acceptance. Owner can opt in to a continuous eight-hour measurement. Original long 21000-second CI soak remains separate.

No main/stable changes, production signer, public release, or final acceptance.

## New targeted T18 experiment after negative result
Actual four retained failed-case artifact ZIPs downloaded and SHA-256 verified. Group stages in second context: 1819 21→5→1, 2106 11→3→1, 2416 13→4→1; 2382 first context 8→2, mixed learned head scores for GM41/42. New pre-global tracklet recovery candidate `59fbba63` after exact test-format correction, no changed ordinary route or thresholds. Three fixed development cases; actual positive change now explicitly required for eligibility. New runs 51570798387. No musical-quality claim before readback.
