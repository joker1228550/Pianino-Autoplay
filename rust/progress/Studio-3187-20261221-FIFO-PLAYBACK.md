# Pianino Studio 3.18.7 — full archive audition / route verification

21 December 2026. Independent branch from `cce594cca7cbda690a746f9b40400dbbf7afcf43`. The earlier recorded two-case run 50797678048 has passed preparation and native build/contracts, but inference is still running at the start of this block.

- Explicit `pianino-probe --archive-audit classic|expressive BANK INPUT.mid`. Read-only, offline: verifies bounded format and independent port/channel routes, checks static program bindings, renders the **full archive**, not its separate piano projection. Bounded stereo buffers, sample-exact seek checks at selected attack/release boundaries and fixed timeline positions. Records clipping and voice shortening without automatic normalization or acceptance.
- Four cross-crate integration tests use the actual Dettato interval writer and actual local preview engine. Include two historical conflicting pairs shifted to origin, a split program crossing MIDI ports, a negative route-collapse test, and an ordinary-byte/PCM control. Synthetic piano bank is used only for routing, not timbre acceptance.
- No production default, physical audio device, external MIDI player, installed program, or release change. The optional diagnostic mode does not write the input or output files.
- Implementation committed to CI; **no results claimed yet**. Independent Linux/Windows jobs check debug/release integration tests and existing preview tests. After the real FIFO workflow completes, apply the read-only probe to its actual archives with the shipped bank and record any clipping or voice-limit refusal before integration.

### First CI and correction

[50799117653](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50799117653) failed before compilation on both systems: Windows checkout exceeded path length; Linux pinned rustfmt reported two files. Applied the exact logged formatting patch and the existing FIFO writer workflow's pre-checkout `core.longpaths=true` environment. No functional gate relaxed. Repeat CI required.
