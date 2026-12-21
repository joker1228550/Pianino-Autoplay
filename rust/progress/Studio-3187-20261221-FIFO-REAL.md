# Pianino Studio 3.18.7 — targeted recorded FIFO archive proof

21 December 2026. Parent `cce594cca7cbda690a746f9b40400dbbf7afcf43`. Implementation and validation experiment only.

- New explicit CLI `--dettato-native-lossless-proof` runs one neural inference, emits bounded ordinary MIDI and pre-serialization source rows, and exports the interval-preserving archive. Ordinary and existing lossless modes do not change.
- Independent Python readback permits duplicate pitched programs only on distinct MIDI port/channel routes, never duplicate drum routing. The existing parser remains strict by default.
- The fixed 2382 and 2628 excerpts and original eight assets reuse the pinned mirror staging and are checked against the previous exact five-case measurement SHA-256. Raw intervals are independently quantized; ordinary MIDI must remain byte-identical, all attacks/releases and multiplicities must remain unchanged, and both historical conflict intervals must be present. Each case has one inference, 1800s bound and no retries.
- Offline negative controls and an independent evidence-only CI job are included. The new workflow is branch-scoped; no release, playback acceptance, candidate quality, holdout or production promotion.
- Status at creation: implementation committed for CI; **not measured or accepted**. No local Rust toolchain/repository access in this chat runtime. If a gate fails, retain the failure and correct the cause before integration. The previous focused synthetic result remains valid only for its source revision.

Next: verify both real archives; then separate native/external player routing and candidate scope integration, retaining all frozen quality gates.
