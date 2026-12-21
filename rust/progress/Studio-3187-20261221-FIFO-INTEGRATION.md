# Pianino Studio 3.18.7 — FIFO recorded and preview integration

21 December 2026. Development only. Parent `cce594cca7cbda690a746f9b40400dbbf7afcf43`; exact tested source blobs from recorded `8ce9c4517ffd54c5b03ff43fc47ef5b9b71381ad` and preview `14f76cd1ca7a64d36d30c9fe849d3f1efb2231aa` are integrated without altering their functional code. No release publication or production default change.

## Recorded proof
[50797678048](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50797678048) SUCCESS measure and independent readback. Native graph and historical bytes gates passed. 205 Rust tests / 0 failed / 15 ignored in the focused debug run. Both actual fixed recordings processed once.

| Case | Raw intervals | Ordinary/Archive tracks | Archive SHA-256 |
|---|---:|---:|---|
| MusicNet 2382 | 414 | 3/4 | 492779edd8fec477932a0a9afd0b96523073a2791d55238d187c0b4ba1f4a488 |
| MusicNet 2628 | 407 | 3/4 | 232298312a5181f24cf5016b85ae731bae6f871f77ba2091f41cb4f72ff1e4e9 |

All 821 intervals exactly matched independently quantized raw rows; attack/release multiplicities and historical ordinary bytes identical. Both historical witnesses present. Evidence artifact 17437410996 (91901 bytes), GitHub reported SHA-256 99f1ac783474476c040ed2597a426b57b9fa3c5136b0d523a58cc641cd519a7c. Independent readback log 156771323810 reported both PASS. Artifact not downloaded or independently rehashed by this chat. No claim of instrument-recognition quality or playback yet.

## Preview proof
First [50799117653](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50799117653) failed before compilation: Windows Git long paths and Linux exact pinned formatting. Correction `14f76cd1ca7a64d36d30c9fe849d3f1efb2231aa` applied the exact formatted blob identities and configured Git longpaths before checkout. [50799771290](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50799771290) SUCCESS Windows/Linux, 4 archive integration tests each debug/release per OS, 81 other preview tests per OS, 3 ignored. Both Clippy and pinned formatter passed. Synthetic bank and shifted historical pairs only.

## Next targeted verification
Read the exact two real archive files from the previous verified run and the exact shipped stock bank from the already validated Portable 50786328801; no new model inference, no artifact executable launched. Rebuild the probe from the integration source and run both Classic/Expressive on both OS. Record per-case raw diagnostics, seek parity, clipping and shortening; physical audio and external players remain untested. Full integration matrix required separately. CPU cache-panel experiment remains isolated pending measurements. No relaxed gates, no promotion.
