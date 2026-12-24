# Workspace, T18 and T34 session evidence — 2026-12-24

No release approval or complete owner acceptance. Keep exact evidence commits separate from candidate branches. No production recognition defaults changed.

## Product and Preview
- Base 609dbdcbff4eeba01f45b677ebf02f284eb51549: native 51649114016 PASS, Rust 51649114015 all six jobs PASS.
- Earlier f568338b exact M0 verification 51648000413 PASS; six current-package update/soak/lesson jobs skipped, not passed.
- New local original manual preview and explicit keys/wave/mixer routes: cac718986334d5c3f11182d8352ac856cad6d8c1. f2ca88cb7fcfac95cca8a00223f3676f18570f27 corrects the library/binary imports and queued Start/Cancel node identity.
- f2ca88cb: text scale 51651653504 PASS, migration and readback 51651653506 PASS, Rust 51651653509: format, both historical controls and Linux PASS; Windows final profile building at observation. M0 51651653529 in progress.
- Native 51651653494 failed waiting for manual controls. Downloaded artifact 17795667290, SHA-256 7c88bd5e3dd3059c26d8ebcb36f23b6a641b35acc26a2a4f3c4799704558a140. Real UIA state: manual rehearsal selected, Start enabled, zero progress, four guide steps / 32 notes, frame 0, audition 0. Both manual control names were absent from the collector's prefix allowlist. Production manual scene provides the controls. c535250611863cfdd1cd1f96caa145197af0d860 adds only the intended namespace to the real collector and registers the proof branch, with no weakened assertions. Native rerun 51653535053 in progress at observation.

## T18
- 4556d958d660f929d8dc2b17bc5f8d7b798e3fef, run 51650025823, all eight jobs PASS, including five actual MusicNet model replays. Artifact 17794942769 SHA-256 a181c7b885de73d0c190e0fcbb72bb4b36c0b61c8137b8bdfe91b308e5a0269a verified on downloaded ZIP. Baseline exact 5/5; 10/10 local contexts exact; four altered cases, three identity admitted (including unchanged 2628), only 1819 eligible for further validation. 2382/2106 fail internal and serialized identity; 2416 has exact identity but musical regression. No quality acceptance.
- bcafca38399399aaf11b1eb2587f76d36e0910ec implements independent frozen-origin research, preserving original stitch ownership and avoiding nearest-event label assignment. First core run failed formatting only. 789e4cd7c0f91d2496b62e7dfbad95dcbf453b78 applies exact rustfmt diff; run 51653057274 both OS core jobs PASS; five original-model measurement jobs in progress. Strict 26/30 historical acceptance remains open; not holdout or production promotion.

## T34 measured result
Exact comparison commit e3ee051cda55034c820509f513ec8c78ac2b60b8, run 51651974570, independent same-binary reference/stable arms. Downloaded artifact 17794819593, SHA-256 2b7d70b96def8c57bcd5a5679b72eb18404b36aa8cf1d99fdb45185af7f21973. ZIP CRC valid. Both 50-cycle arms completed with client/application clean exits. Actual counts:
| metric | reference | stable |
|---|---:|---:|
| rail replacements | 1100 | 0 |
| created/disconnected providers | 2100/2100 | 1000/1000 |
| measured process CPU seconds | 8.046875 | 7.125 |
| handles median | 259→260 | 253→254 |
| private byte growth | 4.32257% | 6.97423% |
| GDI median | 68→68 | 68→68 |
| USER median | 13→13 | 13→13 |

Independent inspection of retained per-cycle numeric handle histograms shows the only median histogram change in either arm is numeric type index 18, 54→55. Total handle count steps once at cycle 7 (reference) and cycle 18 (stable), then plateaus through cycle 50. No assertion about the owner or type name from this numeric index alone. Provider registry after settled cycles is 22, pending retired providers 0, disconnect failures 0. This confirms 1100 fewer real provider creations and disconnections in the stable arm; does not establish cause of the +1 OS handle or a global memory improvement. Both strict screens fail. The 1000-cycle paired run and independent reader remain pending. Do not relax resource limits or count an unfinished run as a pass.

## Remaining gate
Physical Windows/game/audio/loopback/MIDI/Narrator/mixed-DPI and prolonged soak with the actual user environment, real owner acceptance, full T18 quality, strict T34 and final integration/release remain open. Workspace remains opt-in; no public EXE published. Re-check exact CI receipts before further changes or promotion.
