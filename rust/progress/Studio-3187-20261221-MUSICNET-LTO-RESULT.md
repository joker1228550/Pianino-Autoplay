# Windows isolation regression PASS; expanded recorded measurements and portable build candidate

21 December 2026. Development parent `2a5830c7f75451131b3c741b316d2d1d42b6ed97`. No production changes, no acceptance status promotion.

## Windows concurrency fix verified; independent formatting remains
[50830023146](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50830023146): both workspace Rust jobs and numeric-review SUCCESS. 51 test targets per profile; Linux Debug/Release each 2369 passed/0 failed/34 ignored, Windows each 2663/0/40. Total 10,064 successful test executions, not unique tests. Same-clock 16-thread archive fixture isolation test passed both profiles on both OS; no previous ERROR_ALREADY_EXISTS recurrence. Formatter separately FAIL on one line wrapping (no semantic issue). Exact CI-reported blob 24da5c3e5d16b6bb68c0a6bb372d81c54c46e2b1 staged in verification/portable-lto-20261221. Do not mark combined matrix SUCCESS. Main M0 [50830023161](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50830023161) still active at recording; avoid cancelling for a formatter-only change. Production application is unchanged by this fixture correction.

## First real expanded MusicNet results
[50829654678](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50829654678): actual frozen 30 PCM fragments/10 sources and 6214 notes prepared and independently reread. Three complete recording shards (9/30 fragments) confirmed from finished job logs and their actual MIDI readback markers. All nine measured; 8/9 pass the original strict parity predicate, one fails GM. Macro mean across each recording's three fixed fragments (annotation F1, not upstream-parity metric):

| Source | Rust onset / upstream onset | Rust offset / upstream offset | Strict parity pass | Mean native / upstream wall seconds |
|---|---:|---:|---:|---:|
| MusicNet 2191 | .708225 / .713109 | .531986 / .525232 | 3/3 | 198.667 / 86.869 |
| MusicNet 2106 | .676319 / .680900 | .487065 / .486441 | 2/3 | 174.248 / 76.437 |
| MusicNet 2298 | .606912 / .620247 | .505792 / .516038 | 3/3 | 176.481 / 83.273 |

For 2106 first interval (9694–893406 samples): pitch-onset parity .997519 and offset parity .977667, but GM onset parity .873449 below .90 threshold. This is a new real example of classification disparity, not a clock or note-count regression by itself. Retain failure without changing labels or thresholds. All 30 results and aggregate not yet complete. Wall measurements are separate native/upstream processes and not normalized CPU benchmark; no actual CPU improvement claim. This development set is not independent final holdout; no evidence of all required classes, both engine versions or physical acceptance.

## Portable generic compiler optimization
[1e8786c3](https://github.com/joker1228550/Pianino-Autoplay/commit/1e8786c3e186593ee446ffa2b49a671d6592a33b) verification/portable-lto-20261221: opt-in Cargo release-thin inherits release, uses ThinLTO and one codegen unit. Explicit generic CPU, no AVX2 requirement or arithmetic/overflow weakening. Ordinary release unchanged. Official Cargo profile documentation describes these as compiler optimization settings with possible performance benefits, not guaranteed. Test both exact original-weight hosts, both original graph receipts, candidate recognition library/FIFO and eight paired fresh inference processes in reversed order over pinned smoke and sampled-dusk; independent actual MIDI/trace/CPU/RSS review. Require >=3% CPU and wall gain in all four comparisons and <=1% RSS growth. [50833000849](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50833000849) offline controls passed Linux and Windows; actual Linux build/measurement open. No speedup or Windows runtime performance claim, no default promotion.

Full T acceptance remains 41 partial/1 open out of 42 active, P09 41 partial/5 open, 0/18 final checks. Historical engineering estimate ~93%. Ordinary UNCONFIGURED, owner hardware checks and final publication open. Documentation-only commit retains all running long jobs.

## Subsequent verified status

M0 50830023161 SUCCESS at 2a5830c7, Portable 29,649,032 bytes, SHA-256 8a2b18c65c73605cf9f97b6fa0ed8cd814c6fee342f3aa2f1ce0359d6b8832ef, 15 files, 128 legacy imports, four speeds and 9 exported ranked rows. GitHub-reported artifact 17452542149 (80,418,813 bytes, archive SHA-256 f5de55a05ea80123819d18d2c9c4c5042c747f6a44065ad47de473bac407515b). Exact formatting-only correction now copied to main after completed M0. New checks bind their own commit; prior full matrix remains formatter FAIL.

MusicNet five completed shards: 15 measured, 13 strict passes; 1759 3/3, 1819 2/3 (third fragment pitch .997067, offset .967742, GM .868035), plus previous 9. Native/upstream actual musical quality remains open; no cherry-picking. No promotion.
