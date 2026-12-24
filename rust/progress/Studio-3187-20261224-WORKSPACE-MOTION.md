# Workspace motion — 24 December 2026

Base: 799e631bf598197192925c8d02e055be931709e6.

- Expanded the existing bounded smoothstep hover renderer to score actions, Studio mode/audio controls (including Assist selection), and six native landing pages. No new playback, game-input, or UIA command owners.
- Reuse one window-owned transition timer. No timer when a transition ends. Existing motion policy, system animation settings, high contrast rendering and focus-loss reset remain in force. Hidden/disabled controls cannot retain a hover target. Existing hit rectangles are unchanged.
- Added distinct slot coverage and exact endpoint / retarget / fade-out tests; the focused Windows workflow executes them.
- Earlier registration prototype 2d171d99 native proof timed out at changed-file rejection (run 51640831741); its test queried a nonexistent status node. The parent 799e631b exposes the actual library notice and uses the real compact node, and also pins the document generation. That is a correction, not yet proof of a pass.

Pending: exact native CI and owner visual acceptance; physical device tests and final release gates remain open.
