# P09 fixtures

- `synthetic.mp3`: generated 440 Hz sine, 0.12 seconds, 44.1 kHz stereo, FFmpeg/libmp3lame 32 kbit/s, no copyrighted performance. SHA-256: `60f905b2ce34f381e0262a6caec599e068b7e65f57b52180608b9c7a167bd639`. Used by the Windows decoder probe.
- `user-manifest.json`: identity of the two owner-supplied Muse test files. Actual owner bytes are not present in this public commit. Extract the provided fixture ZIP at the repository root; then run `python rust/scripts/verify_p09_user_fixtures.py`. The local `user/` directory is ignored by default; explicitly publish originals only if redistribution is authorized.

Independent local inspection of the supplied source: MIDI type 0, 384 PPQ, 4,974 note-on events, one tempo event, 310.956444 s. MP3: 44,100 Hz stereo, attached JPEG artwork, container duration 301.139578 s. Independent FFmpeg mono PCM16 decode produced 13,280,256 frames (301.139592 s). This is not a measurement of the new Media Foundation decoder and does not determine the musical offset. No automatic alignment inferred solely from duration.
