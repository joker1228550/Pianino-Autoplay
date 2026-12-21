# Recognition WAV user interface, full matrix and cooperative cancel follow-up

21 December 2026. Development `486c5d501984afae6481528a229ff925417893e0`. No release, physical acceptance or production channel change.

## Integrated archive renderer — full workspace matrix PASS

[50808800002](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50808800002) completed SUCCESS: pinned formatter, Linux/Windows workspace tests and Clippy, independent numeric review. Full workspace phases only (51 test targets each, focused repeats excluded):

| OS | Debug passed/failed/ignored | Release passed/failed/ignored |
|---|---:|---:|
| Ubuntu 24.04 | 2362/0/33 | 2362/0/33 |
| Windows Server 2022 | 2654/0/38 | 2654/0/38 |

[50808799911](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50808799911) focused editor/MIDI output SUCCESS. New full Windows M0/Portable [50808800063](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50808800063) still running at recording.

## Native recognition WAV UI — PASS

Exact source [6b0b814f](https://github.com/joker1228550/Pianino-Autoplay/commit/6b0b814f03e6a889e6fd45e920e88387b945320f), [50809999035](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50809999035) Linux and Windows SUCCESS. Two writer-backed Ready fixtures, stock bank, actual companion exports, stale-receipt/no-overwrite refusals and unchanged queue inventory. Windows actual button action reproduces CLI PCM exactly. Two Linux and three Windows targeted tests passed per Debug/Release; formatter/Clippy PASS. These fixture results are not new recognition inference or a multi-instrument soundfont fidelity claim.

| Ready case | Notes | Frames | Peak PCM16 | WAV bytes | WAV SHA-256 (same both OS) |
|---|---:|---:|---:|---:|---|
| Multiport | 21 | 88200 | 29490 | 352844 | 094c1b80283ca2cc544b103669410963de617bb3016b73ab38cfeb0516e4dba4 |
| Drums | 2 | 88200 | 9801 | 352844 | ceaf3c0e37c560928ed509e1c91d87dab0c04427ca90ec9a87c1ad8a56fa045a |

Native geometry: 764x570 at 96 DPI, all 38 controls inside client, zero overlaps, 28 measured labels fit, 38 fonts checked in both cases. Two native PNG receipts retained: Multiport SHA 346e00d0f0000aaeec0691bfbeaed486bee8ed06c2d60cd24c9a18969c4aa9f7, Drums SHA 0f4055c424fa92c65221e645062edfe15d9ecb668add04d52418d20756260bfd. Automated capture/geometry confirmed; this chat did not download or manually review the PNG pixels. [50809999171](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50809999171) signed models focused and independent readback SUCCESS on the UI source.

## CPU — repair parallel comparison, no speedup
The finished original-weight repair-parallel arm of [50800763026](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800763026) reports exact controls. Forced Wide, same runner, synthetic pitched-smoke: serial 32.806138 s / parallel 32.950355 s; sampled-render dusk: serial 88.959652 s / parallel 89.021279 s. This is elapsed wall time, not process CPU cycles. Neither case demonstrates speed improvement; do not change production policy based on these two controls. The global-probe arm remains running. Artifact 17438437579 retained. No new quality claim.

## New cooperative cancellation
[3dc72448](https://github.com/joker1228550/Pianino-Autoplay/commit/3dc72448fb77b618720d09e1f1c55d6c21d626ac) implements private authorized stdin pipe, EOF cancellation, exact acknowledgement, bounded cleanup and explicit uncertain state on forced termination, and preserves cleanup errors. Long 120-second writer fixture, actual partial-file observation, Win32 action, stale/foreign protection and existing short export tests. Initial formatter-only failure corrected via exact CI blobs, [50811624476](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50811624476) running at recording. No new cancellation success claimed yet. The previous UI source passed but both UI and follow-up remain in isolated branches so the ongoing M0/Portable test is not cancelled. Full T acceptance OPEN, Ordinary UNCONFIGURED.
