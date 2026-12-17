# P09 fixtures

- `synthetic.mp3`: generated 440 Hz sine, 0.12 seconds, 44.1 kHz stereo, FFmpeg/libmp3lame 32 kbit/s, no copyrighted performance. SHA-256: `60f905b2ce34f381e0262a6caec599e068b7e65f57b52180608b9c7a167bd639`. Used by the Windows decoder probe.
- `user-manifest.json`: identity of the two owner-supplied Muse test files. The owner-supplied MIDI is committed byte-for-byte at `user/muse-butterflies.mid` (Git blob `c27e62f08b9e77b9e7d520f86b16a74253789120`). The 12,366,143-byte original MP3 is not committed: the available connector cannot ingest a local binary file directly and the file is too large for manual inline base64 transfer. Extract the provided fixture ZIP at the repository root; then run `python rust/scripts/verify_p09_user_fixtures.py`. The local `user/` directory is ignored by default; explicitly publish originals only if redistribution is authorized.

Independent local inspection of the supplied source: MIDI type 0, 384 PPQ, 4,974 note-on events, one tempo event, 310.956444 s. MP3: 44,100 Hz stereo, attached JPEG artwork, container duration 301.139578 s. Independent FFmpeg mono PCM16 decode produced 13,280,256 frames (301.139592 s). This is not a measurement of the new Media Foundation decoder and does not determine the musical offset. No automatic alignment inferred solely from duration.

### Synthetic format matrix

Original generated sine signals only, no user recording. FFmpeg 7.1 family lavfi sine, 440 Hz; FLAC 44100 Hz mono 0.04 s, compression level 8, metadata padding removed by metaflac; Ogg Vorbis 8000 Hz mono 0.08 s, q=0. Exact checked-in bytes are the authority (Ogg serial is not reproducible by default).

- synthetic.flac: 647 bytes, SHA-256 `649dfe6705541e1846163f1bfaf8af6a936935a9905d48e4e043ac0cf4531061`.
- synthetic.ogg: 2744 bytes, SHA-256 `efcf0e544ad0e42562a1179b153c76873e0fd9c4b6d6a19b910071e49cf6b9f8`.

The Windows integration tests use the actual pinned PreparedVocal and native PCM decoder, not an output endpoint. Explicit UNAVAILABLE means a required OS codec/format is still unverified; it does not close T43.35. WAV rate/channel fixtures are generated in an isolated temporary directory. No additional runtime dependency is introduced.
- stereo-22050.ogg: 6073 bytes, SHA-256 `495f8bdc26386cf9fac58266274735f96699db04bc5202c3cca4bafeced84a33`, Git blob `a320975f7079b62e0891c878189e03ac13a6e46c`. Generated locally with FFmpeg lavfi `aevalsrc=0.11*sin(2*PI*440*t)|0.07*sin(2*PI*660*t):s=22050:d=1.1`, libvorbis q=-1. Four pages, distinct L/R frequencies, final granule 24255, target PCM44100 48510 frames. The exact binary transfer was verified against both local Git blob identity and SHA-256. Tests additionally repage the same setup packet across a continued page with fresh CRCs. No FFmpeg requirement at runtime or in CI.
