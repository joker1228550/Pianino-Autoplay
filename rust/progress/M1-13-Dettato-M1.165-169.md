# M1.165–M1.169 · Dettato — фактические результаты и устранение узких мест

## M1.165 — результаты исходных весов, подтверждённые по логам

[49417916619 / lane-plan](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49417916619/job/152110294558): SUCCESS, 8/8 независимых вариантов exact MIDI/trace/stitch. Один forced kernel внутри каждого случая. Результаты одного runner, не сравнивать абсолютные числа с другими runner.

| Материал | Вариант | Wall, s | Peak RSS, KiB | Lane inclusive, ms |
| --- | --- | ---: | ---: | ---: |
| smoke | 64/unplanned | 33.419393 | 332932 | 17472.295 |
| smoke | routes | 33.361315 | 332896 | 17454.861 |
| smoke | 32 | 34.269765 | 332872 | 17902.209 |
| smoke | 128 | 34.233225 | 332952 | 17780.683 |
| sampled | 64/unplanned | 90.720092 | 428328 | 46091.439 |
| sampled | routes | 90.028990 | 428220 | 45727.092 |
| sampled | 32 | 90.989643 | 428328 | 46439.797 |
| sampled | 128 | 90.660398 | 428348 | 45951.145 |

Route wall reduction 0.17%/0.76%; RSS 36/108 KiB. Нет доказанного существенного улучшения. 32 медленнее на обоих; 128 медленнее на smoke и практически равен на sampled. Не продвигаем кандидаты, сохраняем 64/unplanned.

[49417916619 / instruments](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49417916619/job/152110294036): 3/3 composition measured; все pinned baseline/candidate MIDI совпали. Общий diagnostic gate FAIL: full program F1 three-segments 0.428571 (V2 доходит до 1.0, не promoted). Оба distinct-timbre controls по-прежнему collapsed, хотя upstream GM F1=1.0. Ошибка теперь локализована:

| Материал | Контекст | Chain | Global | Refine | Absorb | GM named |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| three-segments | 1 | 2 | 1 | 1 | 1 | 1 |
| three-segments | 2 | 2 | 1 | 1 | 1 | 1 |
| three-segments | 3 | 1 | 1 | 1 | 1 | 1 |
| disjoint-timbres | 1 | 2 | 1 | 1 | 1 | 1 |
| disjoint-timbres | 2 | 1 | 1 | 1 | 1 | 1 |
| dual-timbres | 1 | 2 | 1 | 1 | 1 | 1 |
| dual-timbres | 2 | 2 | 1 | 1 | 1 | 1 |

Distinct-source annotations: 9/36 merged pairs remain, no missed notes in those controls. Stage counts identify the first count collapse, not physical instrument identity. Single-source positive also merges, so unconditional bypass is not a production fix.

## M1.166 — exact memory working set

Grouper spectral profiles previously retained 176 × channels × (frames+1) pairs of F32 moments. New reusable prefix has only (frames+1) pairs, then retains 4 × channels features per actual note, in original note order. At 2550 frames, 9 channels, 4096 notes: original moment cache 32,326,272 bytes (~30.83 MiB); new moment prefix 20,408 bytes plus 589,824 bytes note features, plus bounded lane index and vector overhead. These are component allocation formulas, not process peak RSS. No new full-size tensor; full F64 chronological sums, F32 prefix rounding and original callback order, including validation of unused lanes. Opt-out PROFILE_STREAM=0 reproduces retained cache.

New Rust test compares both paths for signed zeros, one frame, both voices, repeated lane and edge pitch, original callback order, overflow in unused lane and cancellation. Independent local NumPy oracle actually executed: (1,1,5), (20,2,30), (101,9,90), (2550,9,4096) (frames, channels, notes), bitwise equality 4/4. This is a mathematical cross-check, not native Rust or original-weight QA.

## M1.167 — isolated global-merge hypothesis

Three matched processes per composition: original; min_notes=1 only; min_notes=1 and skip global merge. New global override cannot affect ordinary decode or queue; it requires explicit instrument study and small-group probe. Model parameters, local clustering, subsequent refinement/absorption and GM naming unchanged. Stage-counts-v3 includes actual global-probe flag and min_notes. Require unchanged chain count and global==chain for bypass. Original source ownership, pitch, attacks, releases, velocity, drum identity and counts are checked independently. Exact annotation partition and full upstream GM nonregression required even when the group count improves. Controlled synthetic prediction fixture isolates local groups 2 → global 1; no-global branch retains 2 groups before/after refine. No candidate promoted. Actual original-weight results pending. If GM naming still coalesces groups, the next experiment must address naming, not lower thresholds blindly.

## M1.168–169 — acceptance and independent workloads

| Gate | State at read |
| --- | --- |
| M1.158–160 lane-plan original weights | PASS exact; no material promotion |
| M1.158–160 instrument original weights | FAIL full GM parity; 3/3 measured |
| M1.158–160 integrated Windows 49417916587 | PASS |
| M1.158–160 durable queue 49417916815 | PASS |
| M1.161–164 exact 382ef226 [49419556980](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419556980) | PASS format, offline, Linux/Windows Debug/Release/clippy |
| 382ef226 grid-release/partition-probe 49419556831 | PENDING |
| 382ef226 integrated Windows 49419556960 / queue 49419556740 | PENDING |
| New profile-stream and global-probe original weights | PENDING |
| New exact Windows/Linux QA | PENDING |
| Real independently annotated multitrack | OPEN |
| Full T18 | OPEN |

Re-ran independent Python polyphony oracle: 1000 seeded random boundary fixtures and 2×3000-note fixtures, zero mismatches. Native Rust results are separately recorded in CI. Existing combined OS/Windows checks retained, original-weight profile and global suites run independently. Queue env sanitizes both new switches. No paid dependencies or model changes. Stable/main unchanged.

**M1.169 · Immediate QA readback.** e84412f offline evaluator/local corpus/queue self-tests all PASS ([49420800820/job/152120388825](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49420800820/job/152120388825)). rustfmt failed on exactly two layout hunks; applied logged patch, original blob SHAs 6ce0d6c2 / 5bc69ab1, verified target hashes f4866b31 / 5e53e6f0. Prior exact 382ef226 Windows durable queue [49419556740](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49419556740) completed SUCCESS. New exact CPU/Windows checks remain pending.

Follow-up: 3408b07 format/offline and Linux Debug/Release/clippy SUCCESS ([49420938996](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49420938996)); Windows and original-weight profile/global-probe still active. Prior grid-release replicated with actual RSS gain, not to be attributed to this profile-cache experiment. [M1.170–175](M1-13-Dettato-M1.170-175.md).

Follow-up: exact 3408b07 dev [49420938996](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49420938996), integrated Windows [49420939113](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49420939113), source-equivalent queue [49420800694](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49420800694) SUCCESS. Both original-weight profile-stream jobs completed SUCCESS (4/4 exact); component cache preparation 1.36–1.50x faster, no confirmed whole-process RSS gain. Global probe still active at read. [M1.176–181](M1-13-Dettato-M1.176-181.md).

Follow-up: both global-probe jobs 152120865437 / 152120391142 completed, 3/3 measured each, unchanged full GM gate FAIL. In both two-timbre controls local groups survive to absorb but merge at final GM naming; no partition gain. Single-source probe worsens GM parity .42857→.14286. Reject unconditional bypass. See [M1.182–187](M1-13-Dettato-M1.182-187.md).
