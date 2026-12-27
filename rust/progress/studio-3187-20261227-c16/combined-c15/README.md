# Exact C15 retained CI audit

Source: `77235558c3d8df33aa13608c951003724e255857` (unmodified checkout).

Main run [52056628101](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52056628101): completed, **28 successful / 4 failed jobs**. Focused models [52056628125](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52056628125): **2 successful jobs**.

The four failures are two established producer defects and their strict readbacks: one calibration fixture has no playable second part (85/86 native cases pass), and two catalog controllers click the obsolete Library coordinate before a catalog operation. No material/download acceptance is claimed. The separately captured catalog prefetch was independently verified from its retained EXE, bank, MIDI, input binding, screenshots and fixture pages.

The exact Portable and Linux readback both passed. Ordinary journal: 12 cycles / 60.016 s; handles 267 → 267, GDI 78 → 78, USER 15 → 15; private bytes 52,736,000 → 52,674,560. Separate instrumented journal: 12 cycles / 60.015 s; handles 267 → 267, GDI 78 → 78, USER 15 → 15; private bytes 52,613,120 → 52,547,584. Original 3-cycle warmup and thresholds remain unchanged. Owned Assist/MIDI probe exited 0.

The separate diagnostic captured 84/84 histograms, with 59 stable count brackets and 25 unresolved observations. Every stable histogram agrees. Six histogram differences occur only in unstable brackets; their existence does not establish sustained growth or the earlier C14 failure's cause. Root cause, object identity, full T24/T34, 21,000 seconds, physical audio/game and production acceptance remain unproved.

The ordinary and handle readback reports are byte-identical across Windows native, GitHub Linux and this detached Linux audit. `c15-audit-summary.json` contains exact results and failure locations. `c15-raw-manifest.json` indexes four original GitHub artifact ZIPs (API digest and CI upload digest verified), their run URLs and 81 selected retained evidence files. Full raw archives and API/log snapshots remain at `/workspace/scratch/17e830aa53d1/c15-ci-audit`; they are not copied into this compact progress pack. Raw paths in the manifest are relative to that retained directory.

This pack records C15 evidence only. C16 fixes require their own native CI and readback.

## Repository retention

`retained-raw.zip` additionally preserves all 80 non-product entries from the original selected-file manifest without modifying their bytes. `repository-retention.json` binds this compact archive. Only the already indexed 31 MB product ZIP is omitted from this repository copy.
