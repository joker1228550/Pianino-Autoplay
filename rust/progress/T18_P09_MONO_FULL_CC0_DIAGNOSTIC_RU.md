# C35 P09 full CC0 MP3 mono packet observation

Diagnostic only, separate branch from C35 `c93ead567b7360d22d45aea4da3d1199ad59de94`. No modification of the working branch, decoder, recognition or game behavior. Actual source and test entry unchanged. The existing `system_compressed_mp3_flac_keep_full_scan_and_exact_pcm_across_recent_seeks` tests embedded synthetic MP3/FLAC only, not this full-length source or its packet geometry.

**Question:** Does the same full CC0 MP3 that triggered legitimately oversized source-rate float stereo recognition packets also trigger C35's existing mono PCM16 P09 guard? Do not infer from stereo data. Mono requests exactly 44100 Hz PCM16 one channel, stride 2; the 256 KiB packet bound is checked before contiguous-buffer conversion.

## Exact proof

- [Author v1.0.0 track metadata](https://github.com/carf-coder/keynata-commons/blob/v1.0.0/release/tracks/rock_standard_10001/metadata.json): generated content CC0-1.0, similarity screening passed.
- Author MP3 bytes 2,806,765, SHA256 `ee72aba0c12284fd6b93c2c947ad4e012540330abcaf24375ea07ee2ca89052c`, downloaded only directly into temporary native runner. SHA before/after unchanged; source deleted after run. No music/PCM artifacts uploaded.
- [Tested commit 3971bfe9fec89113dc2e36bc3344df326c440ca7](https://github.com/joker1228550/Pianino-Autoplay/commit/3971bfe9fec89113dc2e36bc3344df326c440ca7), [Windows run 52623491926](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52623491926), job 162843681904, PASS.
- Workflow verifies C35 original decoder and P09 scan source blob SHAs. Independent Windows SDK observer initializes same MTA/MF version, selects audio only, requests same WAVEFORMATEX, revalidates on type change, queries sample total and per-buffer lengths and checks EOS, never locks/copies sample payload. Product test calls unchanged MediaReader and PreparedVocal::attach (the full local verification path), validates bounded blocks and exact sequential replay versus another independent product reader, no devices/game input/output.
- Actual independent SDK mono: 44,100 Hz PCM16, 1 channel, **6,045,168 frames**, 356 nonempty packets/357 events, min 25,344 and max **165,888** bytes, 1 buffer maximum, **0** packets larger than 262,144, EOS true.
- Actual product mono: accepted full source, same frames, 1,476 blocks, max 4,096 frames, exact 1,476 replay blocks, zero-padded drained EOF. Product diagnostic test 1/1 success, 2.54 seconds native test after compilation, no whole-song PCM persisted.
- Previous separate float stereo native proof max 663,552 bytes is exactly 4 × this observed mono maximum; distinct stride/layout. That result is not evidence of a P09 mono overflow.

## Conclusion

This exact source does not reproduce a P09 mono failure. Do not merge or change the mono packet bound based on the float stereo report. This is one format/source/Windows runner only, not a mathematical proof that all legal mono packets always fit or real device acceptance. Leave the independent strict validation and product unchanged. If a future exact mono packet exceeds the bound, require the same kind of direct native source observation and product error/zeroed failed block evidence before a targeted fix.
