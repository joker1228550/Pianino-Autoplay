# Caller-blocks measurement and full WAV readback candidate

21 December 2026. Integration commit `ae91e200d7792140c0a67ab99dc80d061f1c1616` includes tested recognition WAV export and cooperative cancellation. No production release or profile changes.

## CPU: measured, no promotion
Experimental source [e8045fd5](https://github.com/joker1228550/Pianino-Autoplay/commit/e8045fd5c60c491e38ebc746e38dea2fd9f03de0), [50813743566](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50813743566) SUCCESS all four jobs. Offline contracts both OS; Linux native exact tests Debug/Release, formatter and Clippy. Eight original-weight processes with reversed order, exact pinned MIDI, trace, configuration and geometry; independent readback SUCCESS. Actual thread-start receipts confirmed 25% fewer newly spawned threads, without a process CPU/wall gain.

| Source | Thread launches before/after per run | Median user+system CPU seconds before/after | Median wall seconds before/after |
|---|---|---|---|
| Pitched smoke | 660 / 495 | 167.185 / 167.310 | 44.727306 / 44.804518 |
| Sampled dusk | 2108 / 1581 | 444.865 / 445.335 | 120.143902 / 120.374493 |

Both rounds on both sources failed >=3% CPU AND wall acceptance. No promotion, default unchanged. Thread count alone is not a CPU savings result. Artifact 17444502149, SHA-256 ffefa878e2f365bce6d9f4e4eaaf63a2a7d51bf2ceaaa7919638e0a32d9f148a (GitHub-reported; not independently downloaded here).

## Next verified WAV candidate
[32a76a0a](https://github.com/joker1228550/Pianino-Autoplay/commit/32a76a0a149fc130a26fb4500db83179722b7b43), branch verification/recognition-wav-readback-20261221. Stream intended PCM SHA-256 during write and independently read staged WAV after sync before atomic hard-link publication. Check full byte identity, canonical RIFF header, duration, all sample values, peak and nonzero count. Detached read-only checker reuses stable-descriptor identity/no-reparse checks. Versioned receipt required for GUI success; prior CLI receipt unchanged. Fault injection and same-statistics sign-mutation negative controls, existing cancellation and stock-byte gates. New [50816868249](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50816868249) running; no success claimed. Added bounded sequential readback cost is not a CPU optimization.

## Main integration status
[50815777744](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50815777744) original-weight durable Windows queue SUCCESS on integrated source. [50815777762](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50815777762) full matrix and [50815777897](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50815777897) Windows M0 still running at recording. This journal-only commit does not intentionally restart them. No full §13.4, physical audio, Windows 10/11 hardware or production release acceptance.
