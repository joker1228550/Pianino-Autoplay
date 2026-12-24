# Transport proof correction — 2026-12-24

Parent: 526f61a36c58cdecf48bac6a145914c3eff4af8f.

- Retained exact formatting correction from run 51645372171.
- Preserve focused seek priority over Studio shortcuts; handle unmodified F10 system-key delivery like the existing dispatcher, never forward modified card shortcuts.
- The inherited native observation helper intentionally required frame zero on every navigation. Explicit transport tests now require actual matching phase, bounded frame, no audition, and an unchanged paused frame and run generation across navigation. Every unrelated observation still requires frame zero. Evidence records actual frame, phase and generation rather than literal zero.
- Added native volume pointer + UIA restore and focused End/Home checks before starting playback. These are tests, not proof of physical audio or Majestic input.
- Saved edition native run 51643902332 and waveform reuse native run 51644277372 passed on their own source revisions. New transport verification is still required on this exact revision. No release or acceptance claim.
