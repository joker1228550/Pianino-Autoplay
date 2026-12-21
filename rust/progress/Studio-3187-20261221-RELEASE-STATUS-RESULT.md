# Release readiness, integrated matrix and WAV readback follow-up

21 December 2026. Current implementation source ae91e200d7792140c0a67ab99dc80d061f1c1616, documentation parent `c668c1045c629c998ea3335878c1dcc6409df62d`. No release or publication authority.

## Latest combined matrix
[50815777762](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50815777762) SUCCESS all four jobs. Full workspace only, 51 test targets per OS/profile, focused repeats excluded:
- Linux Debug 2365 passed / 0 failed / 34 ignored; Release same.
- Windows Server 2022 Debug 2659 / 0 / 40; Release same.
- Total 10,048 successful test executions; not 10,048 distinct tests. Pinned rustfmt, Clippy, numeric-review passed.
- Native original-weight durable queue 50815777744, dual output 50815777701, editor appearance/MIDI 50815777792, settings/text 50815777905, current bundle 50815777888 and signed models 50815778525 SUCCESS, including designated independent readbacks.
- New Windows M0/Portable [50815777897](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50815777897) still running at recording. Do not claim its packaging/physical acceptance.

## WAV readback
Fixed Clippy print-with-newline and exact follow-up rustfmt; no receipt bytes, assertions or thresholds changed. Candidate [fef2ca18](https://github.com/joker1228550/Pianino-Autoplay/commit/fef2ca18282d2ad99eeab529dd62e8cda7eb4109) [50818423807](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50818423807) Linux SUCCESS, Windows running. Linux verified fragmented SHA, staged PCM/header/sample checks, injected corruption refusal before publication, 8 FIFO playback tests, old/new actual companion receipt parity, same-statistics changed hash refusal and truncation/noncanonical receipt refusal, full cancel during partial file. Prior short Multiport/Drums byte hashes unchanged. Not yet integrated.

## Exact release inventory and mixed soak
The active matrix has 41 partial, one open (T24), zero fully accepted among 42 active routes; T31 removed by owner. P09 41 partial and 5 open of 46, zero accepted. Section 19.2 has all 18 final conditions unchecked. Earlier engineering estimate about 93% reflects code volume/readiness for a unified manual test, not a measured fraction of release gates; no new quantitative estimate is warranted by the test count.

[83c5961d](https://github.com/joker1228550/Pianino-Autoplay/commit/83c5961df52a057e09e421aa44e1e6fdc3d39868) adds exact committed-document inventory and new mixed software soak harness in verification/release-readiness-20261221. Linux audit and Windows 4 negative-control tests passed initially, Windows byte comparison caught checkout EOL conversion. Fixed core.autocrlf=false instead of weakening exact binding. [50819406500](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50819406500) matrix jobs SUCCESS both OS. New short soak job still running at recording.

First actual native soak [50819213477](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50819213477) native-soak SUCCESS independently of the first audit checkout failure: exact older Portable 486c5d5, 12 real local F2/Pause/Resume/Stop and HUD Cancel cycles, 60.015 s, no fixture/profile/package corruption or failed cleanup. Same-state medians after warmup: private bytes 47,665,152 → 47,603,712 (−0.129%), working set 63,594,496 → 63,557,632, handles 214→214, GDI 64→64, USER 12→12. This short synthetic fixture only validates resource observation and harness; no CPU speedup, physical, clean Windows 10/11 or eight-hour T24 claim. Explicit longer mode remains untested.

T30 program evidence corrected: [50808800063](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50808800063) named built-in-bank selection step SUCCESS on 486c5d5; actual Apply/Cancel/reopen and independent readback present. The previous statement of missing program route was stale. No formal T30 acceptance promotion.

## Release blockers and order
1. Finish remaining code-level Dettato §13.4 historical/strict numeric disagreement and actual instrument quality on a held-out recorded corpus; no speedup promotion without process CPU evidence.
2. Complete current integrated source tests, resource/mixed-duration program checks, final exact candidate Full/Update and independent rollback/readback. Reuse already tested components instead of adding unrelated features.
3. Only after software work, owner performs final unified hardware/Windows 10/11, audio, MIDI, authorized game/P09, accessibility and eight-hour acceptance with final candidate. Actual old profiles/complete user corpus where needed.
4. Production trust/signature/Ordinary feed and explicit approval of exact files; publication and verification of return separately. All final conditions remain open, Ordinary UNCONFIGURED.

Documentation-only update to main retains ongoing M0. New readback and release QA code remain in verification branches until their full focused gates and deliberate integration. No background promise or release.
