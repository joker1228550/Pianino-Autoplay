# Verified archive PCM readback — 21 December 2026

Independent candidate from integrated development `ae91e200d7792140c0a67ab99dc80d061f1c1616`. The old exporter already bounded and checked each generated sample but did not independently read back the entire staged WAV against intended bytes before publication.

- Reuse original SHA-256 compression/padding in bounded incremental state (no new dependency); test fragmentation and padding boundaries. In explicit full archive export, hash bytes written, flush and sync, then seek/read back actual staged file header and each PCM16 stereo sample, compare frame count, peak, nonzero count and complete SHA-256 before existing atomic no-overwrite hard link. Cancel in either render or readback refuses publication; cleanup errors remain explicit. Ordinary mono/stereo writer retains old write-only path. Existing archive JSON remains unchanged.
- Versioned companion `--recognition-export-wav-verified[-cancellable]` appends canonical PCM receipt; previous commands retain historical response. Actual UI requires the bound full result and canonical readback receipt before displaying verified success. Detached `--recognition-check-wav PATH RECEIPT` streams a file under existing no-reparse/stable-descriptor checks, requires original expected SHA/stats, never writes or claims original inference verified.
- Tests include fragmented SHA, malformed receipts, sample ceiling, trailing/truncated bytes and an injected stage mutation that prevents publication. Actual native queue fixture verifies new receipt against independent Python RIFF/hash reader, rejects same-length same-absolute-statistics sample sign change and truncation, and retains full long cancellation proof. Existing short UI WAV byte parity gates unchanged.
- No production-default promotion or physical acceptance; new tests must finish. Previous integrated source combined CI proceeds separately. Extra bounded sequential readback adds work, not claimed as a CPU optimization.

Initial [50816868249](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50816868249) stopped at pinned rustfmt before compilation on both OS. Applied exact CI-reported blobs; no functionality or acceptance criteria changed. Repeat CI required.

[50817225294](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50817225294): Linux focused checks reached Clippy, which rejected print! with trailing newline. Replaced with println! preserving exact output bytes. No lint suppression or gate relaxation. Repeat CI required.

[50818172413](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50818172413) stopped at the single println formatting hunk before compilation. Applied exact CI blob 37f8befb0a9c07d3939ec441e37b6ee871929fa9. No output change or lowered gates.
