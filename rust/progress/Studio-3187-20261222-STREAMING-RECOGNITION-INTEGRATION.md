# Integration of tested bounded PCM WAV intake (T18/T34)

22 December 2026. Development parent f635375d1f814168193465511e68f77cc13d172c, source fc251d17d9a3d7ba7c677749d0393b0e3032fdb9. Fast-forward integration of the exact verified source tree, plus this documentation and two progress headings only. No production/stable/main/ref, signing, release, user files or distribution change.

[51161514936](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51161514936) all three jobs SUCCESS (format, Windows native, Linux native). Windows tests 21 recognition audio + 10 selection + 10 source + 52 queue = 93; Linux 21 + 10 + 9 + 51 = 91. Actual Windows CNG known vectors and incremental comparison PASS in the queue suite, not the extra misnamed filter (zero tests, not evidence). Strict Clippy passed on both. 36 read-only and 8 Add measurement processes per OS; all receipt/file comparisons exact, no source change. Earlier 7a8bf877 [51152369702](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51152369702) all 3 jobs SUCCESS and [51152369632](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51152369632) current bundle native/readback SUCCESS, same staging writer; do not confuse earlier bundle evidence with final exact build.

| Windows 600s/96kHz PCM16 stereo | Parent | Candidate |
|---|---:|---:|
| Range plan peak bytes | 237244416 | 7675904 |
| Range plan CPU s | 2.375 | 0.515625 |
| Range plan elapsed s | 2.3680448 | 0.5045021 |
| Range Add peak bytes | 237256704 | 7688192 |
| Range Add CPU s | 8.4375 | 2.046875 |
| Range Add elapsed s | 9.0880192 | 2.8312605 |

Windows whole Add CPU 3.71875→1.0625s, peak 237899776→7569408 bytes. Linux 600s range Add CPU 5.511091→5.986512s (+8.63%), wall 7.659591603→8.142705039s (+6.31%), peak 236548096→41484288 bytes (−82.46%). Linux publication tradeoff retained openly; target Windows improves both CPU and RAM. These measured fixture processes do not execute a model. No whole-program or inference throughput claim.

Separate Studio PR #23 remains unmerged, exact 005c6fd1 [51149912187](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51149912187): 50/1000 strict resource FAIL (265→278 /257→270 handles). Six-route attribution completed independently: native 235→235 twice; main UIA 257→258 twice; full UIA 264→267 and 257→266. Custom provider retirement 1653/1653, zero disconnect failures. No cause or fix claimed. Manual-feedback PASS and native P09 182 checks PASS. Long T24 remains separate. Dettato PR #24 opt-in grouping unchanged, no full inference acceleration admitted.

Next verified streaming inference is separate and requires its own exact model evidence. Full T18 musical quality, P09 hardware and complete §19 acceptance remain OPEN. Final release is not authorized by this integration. Full workspace CI/M0 on new development SHA required.
