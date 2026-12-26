# 2026-12-25 — Studio text-scale receipt alignment

- Actual failure: run 51666055505, Windows verification job 159706729318, artifact 17802216474 (SHA-256 2171ded742b111429c1dd753da8ed143f12c80f4c256b941887208d4f591eb23).
- The retained Studio 125% glyph receipt and UIA snapshot show the new compact action names: + Новая (66/74 px), Адаптация (92/108 px), Majestic / MP3 (120/156 px), Assist (ПК) (94/100 px). The old reader expected + Новая партия and Игра / вокал. This is a reader mismatch for that observed failure, not evidence of clipping.
- Require all thirteen essential Studio text actions, explicit accessible-name/caption pairs, and the original unique glyph, non-overlap, bounds, natural width, font scale and HUD toggle checks. Add negative controls for missing performance glyph, clipped Assist and old adaptation caption. No acceptance relaxation.
- Fresh 100/110/125% native and independent reader checks are still required; retained partial trace is not a full text-scale or M0 pass.
