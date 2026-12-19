# Block I — independent final native artifact audit

**PASS for the bounded artifact and receipt audit.** Source `9a5e6316158607cd95200c7d0a14501c996e3bf2`, native run **50527306003 / attempt 1**. This does not add physical, public-release, or visual acceptance.

## Exact evidence and packaging

- Outer ZIP: **58,088,017 bytes**, SHA-256 `4a184074a39dfcc7a14aa5e20dac428aec4a713994a5f6cd9c16fdeb113d6e6b`, independently matched to the artifact API. All **914 members** were read with ZIP CRC verification and compared byte-for-byte with the extracted files and inventory hashes.
- Final transfer receipt: **166,728 bytes**, SHA-256 `48f27a009962cb4450c459956bf2f54bae4ef55eec97a3d1c3c8cac716f8b603`, unchanged. Its parent-window digest and exact source/EXE/bank/MIDI identities agree.
- All **102 source pins** and **155 trusted Python file pins** match exact Git objects and current source bytes. The application readback's source tree agrees with the commit.
- Portable: **27,645,469 bytes**, SHA-256 `fb1e86329844f8935fb6f1b23a820d2ee251375016ed227088a792bc0b51e97f`; all **8 members and 7 internal checksums** independently checked. Actual EXE and bank bytes match both receipts. The Portable build summary, application report, and unique CI transfer-success summary agree. Repacking was not rerun in this audit.

## Actual saved state and transitions

All **17 retained files** match their pins. All **10 PNPROJ07/LRT1 projects** were decoded independently with envelope checksums, embedded original source, UTF-8 view bounds, exact text, timings and manual bits checked.

- Source before/after is the same **90 bytes**. Profile before/after is the same **9 bytes**, `PNTIME1\0\x01`; every observation preserves both digests.
- Baseline contains manual `;=55`, automatic `:=0`, no comma, normal/fast **55/95**, hold **25**, space **20**, and `@=77`.
- Append preserves these rules and concatenates `q;w r:s` with `a;b:c\n` without a separator. Replace produces normal/fast **500/250**, manual semicolon **55**, automatic colon **875**, recreated comma **1500**, while preserving hold/other pauses/mappings.
- Cancel and Undo reproduce baseline project bytes; Redo reproduces Replace bytes. The transcript records single Undo/Redo commands. Untimed `e;f\n` preserves the current rules. A stale proposal leaves the explicit **501** rules edit intact; subsequent rule Undo restores **500**.
- Preview/transfer saves contain no replacement active project. Only the explicit music Apply adds active PNTR MIDI. Its exact bytes survive the invalid `e;f\n[` draft and restart: duration **1,055,000 us**, pitch **57 at 0–25,000 us** and pitch **76 at 555,000–580,000 us**, four PNTR channel events. Restart observations preserve the error and last-good duration and remain idle.

## Native transcript, material and MIDI

**30 observations, 134/134 successful UIA commands, 135 raw transcript lines, 4 owned processes, 4 clean exits, 0 forced exits, 6 native actions** are present and bound to exact PID/HWND identities. All raw response hashes agree. Seven preview pairs give **14 bound native nodes**: the text is the actual Win32 Document with Text+Scroll, and Apply is a Button with Invoke. No UIA Value or TextRange text-read claim is made.

Captured/live HTML hashes and generations agree for valid proposals; the retained 120 BPM page supplies `a|b| c`, while the untimed page contains `e|f` and no timing metadata. The stale preview keeps its original HWND/captured digest while its material owner disappears. This is the combined native stale scenario, not isolated rules-only native coverage.

The exact Git MIDI fixture is **983 bytes**, SHA-256 `f1a54737b6b68650a7b27110043a0d8bf4c91d5274a5eea1c0ce07149c7fc403`, matching parent/case receipts and all three MIDI observations. The prepared MIDI catalog has visible enabled positive controls, lacks legacy/transfer routes, and the native production refusal returns **1** without changing project or editor state. No original MIDI disk before/after copy is retained, so that separate claim is not made.

All **6 PNG pins, dimensions and owner bindings** agree. This audit did not provide a visual opinion; root and peer visual reviews are separate. Physical input/audio/game, live network, real user playlist, full corpus, isolated rules-only native proof, and production acceptance remain explicitly false.

No tests, PE, workflows, reruns, full receipt-verifier entry point, or repository mutation were performed. Only this review and its JSON sibling were created outside the repository. Final receipts and historical failure evidence were left byte-for-byte intact.
