# Full archive WAV export, instrument-scope evidence and integration matrix

21 December 2026. Development evidence only; Ordinary UNCONFIGURED, no release or production-default change.

## Integration matrix — PASS
Source `ccc97009380206aec1081415f0c4135f72966358`, [50800763007](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800763007). Pinned formatter, Linux and Windows debug/release, workspace Clippy and numeric review all SUCCESS. Counts extracted from the two full workspace test phases, excluding additional focused probes:

| OS | Debug passed/failed/ignored | Release passed/failed/ignored | Test targets |
|---|---:|---:|---:|
| Ubuntu 24.04 | 2358/0/33 | 2358/0/33 | 51 per profile |
| Windows Server 2022 | 2650/0/38 | 2650/0/38 | 51 per profile |

Python: 286 collected per OS, 5 Linux / 4 Windows skipped. No ignored or skipped test counted as passed. Focused editor appearance/MIDI output [50800763067](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800763067) and original-weight durable queue [50800763101](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800763101) SUCCESS on the same source. Long Windows M0/Portable [50800762973](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800762973) and original-weight global probe [50800763026](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800763026) still running at recording; keep them intact.

## Full archive stereo WAV — PASS
New verification source [54978646](https://github.com/joker1228550/Pianino-Autoplay/commit/54978646fd658fcce7d31d0186eff1ef64d440c8), branch `verification/fifo-archive-export-20261221`. Reuses the previously proven headroom and adds explicit CLI `--archive-export-headroom classic|expressive BANK INPUT.mid NEW.wav`. Full routes, two bounded passes, constant measured gain, check every actual sample before existing atomic no-overwrite publication. Reject shortening of held voices or release tails, clipping, silence, invalid geometry and destination collisions. Existing ordinary render unchanged; no UI integration claimed.

[50804683381](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50804683381) SUCCESS all three jobs. Initial two formatter failures (50804487936, 50804570267) and parity shell-path typo preserved; corrected exact formatting blob, no relaxed gate. Both OS: 8 native tests each Debug/Release, 4 independent Python RIFF controls, Clippy and formatter PASS. Each of four real archive/tone combinations exported twice on each OS, 16 WAV renders, byte-exact repetition and overwrite refusals. All 4 full WAV and PCM hashes cross-OS identical.

| Recording | Tone | Frames | Gain | Peak PCM16 | WAV bytes | SHA-256 |
|---|---|---:|---:|---:|---:|---|
| 2382 | Classic | 1239210 | 1 | 17576 | 4956884 | 341d0aba95010123194e93e9aa940ed1f61af9e17b68452fc81643467fc423df |
| 2382 | Expressive | 1239210 | 1 | 17576 | 4956884 | 341d0aba95010123194e93e9aa940ed1f61af9e17b68452fc81643467fc423df |
| 2628 | Classic | 1263951 | .7159042 | 29490 | 5055848 | 6ed3b70903173143d8ee59b7a882c2534b855530362e206da1fe165c4e427de1 |
| 2628 | Expressive | 1263951 | .76776654 | 29490 | 5055848 | 9399520062ed147e8cd606ca1f883a7506cded7e4983b82b9b444c9e2ee0ca93 |

Stock bank and MIDI hashes unchanged, 821 notes preserved, 0 clipped samples, 0 shortened tails/held layers. Actual PCM was read and hashed in the CI jobs; generated WAV files not uploaded. Receipt artifacts (GitHub reported, not independently downloaded by this chat): Linux 17439027334, Windows 17439293909, parity 17439985578. This is offline CLI/render evidence, not physical audio, external-player or listening acceptance.

## Lossless source-scope — transport PASS, quality FAIL
Original experiment source [130ebe8d](https://github.com/joker1228550/Pianino-Autoplay/commit/130ebe8da63b237e8141c4b10a718b65abf23487), measure [50802751326](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50802751326) SUCCESS. Both previous FIFO refusals produce candidates with exact raw intervals and unchanged historical ordinary/archive hashes. Old readback job failed because sparse checkout lacked `instruments.rs`. Corrected checkout in [92faad7d](https://github.com/joker1228550/Pianino-Autoplay/commit/92faad7d751bac52bc2fc7bff95865ea75ed86ff). Independent rerun [50805398528](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50805398528) readback SUCCESS: exact original commit, original artifact 17439253365, 17 files rehashed before/after, no changes, zero new inference. Separate quality job intentionally FAIL on unchanged gates.

| Case | Notes | Relabeled | GM onset F1 vs annotation | GM onset F1 vs upstream | Strict upstream | Nonregression/partition |
|---|---:|---:|---|---|---|---|
| 2382 | 414 | 24 | .292290→.287687 | .933495→.943168 | PASS | FAIL |
| 2628 | 407 | 1 | .890798→.888344 | .985185→.985185 | PASS | FAIL |

No candidate accepted or promoted; strict upstream parity is not accuracy against independent annotations. Annotation merged/split pairs 2382 2329/478→3473/152, 2628 362/362→650/433. Preserve these failures for subsequent grouping work. Readback receipt artifact 17438329848, 17 files; evidence unchanged.

## Integration state
The confirmed WAV/headroom source stays in its tested branch until the already-running long M0 and original-weight global probe finish, avoiding cancellation of valid evidence. This main-branch commit updates only project goal, acceptance notes and result journal. Overall T acceptance remains OPEN; physical Windows 10/11, hardware MIDI/audio, independent real-quality corpus, production UI integration, release signature and publisher/feed remain unaccepted.
