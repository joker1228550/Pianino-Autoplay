# Workspace motion — 24 December 2026

Base: 799e631bf598197192925c8d02e055be931709e6.

- Expanded the existing bounded smoothstep hover renderer to score actions, Studio mode/audio controls (including Assist selection), and six native landing pages. No new playback, game-input, or UIA command owners.
- Reuse one window-owned transition timer. No timer when a transition ends. Existing motion policy, system animation settings, high contrast rendering and focus-loss reset remain in force. Hidden/disabled controls cannot retain a hover target. Existing hit rectangles are unchanged.
- Added distinct slot coverage and exact endpoint / retarget / fade-out tests; the focused Windows workflow executes them.
- Earlier registration prototype 2d171d99 native proof timed out at changed-file rejection (run 51640831741); its test queried a nonexistent status node. The parent 799e631b exposes the actual library notice and uses the real compact node, and also pins the document generation. That is a correction, not yet proof of a pass.

Pending: exact native CI and owner visual acceptance; physical device tests and final release gates remain open.

## Follow-up on actual CI

- Parent 799e631b reached the recognition launch after the registration negative/positive controls and HUD navigation; native run 51641375635 failed at the owned recognition-window assertion. Source inspection identified the required adjacent `pianino-profile.exe` (recognition::companion), which the focused job had not built. Build both real binaries, retain the strict existing window assertion. No product guard is bypassed.
- The parent text-scale check (51641375809) and focused migration + readback (51641375668) passed. Rail pixel comparisons remained exact at both sizes; CPU measurements were variable, including regression in the compact sample, so no overall CPU improvement is claimed.
- Added full clean-profile MIDI → explicit exact library registration → actual MP3 attachment → explicit enable/save → readback with original bytes preserved and no game input. It is an additional test, not a claimed pass.
- Applied all six exact Rust formatter diffs from job 159627924536. Earlier CI retained; no prior results overwritten.
