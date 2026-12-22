# Единый кандидат Studio 3.18.7 · P09 / диагностика / компактный интерфейс · 22.12.2026

Верифицированные компоненты, не равные полной приёмке:
- PR #17 merged в verification: `94ded97f`, native [51066025874](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51066025874), diagnostics [51066025466](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51066025466) SUCCESS, точный исходник 01731d9c.
- MIDI-only core exact `237dbb53` [51060241231](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51060241231) Windows/Linux SUCCESS; physical T43 OPEN.
- PNDIAG02 rotation exact `93dec54f` [51064438780](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51064438780) SUCCESS.
- Maximum-volume compact report exact `17c1aac9d3c9920c1a0600d1bcb1cbccde2ab346` [51067360396](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51067360396) Windows/Linux SUCCESS: Windows 28 tests, 349512 checked records, first and last findings, no private comments in export.
- Native diagnostic Close exact `4526a49442b2369727191ba3a52f8beb06b77468` [51067266086](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51067266086) all SUCCESS: 17 CLI cases, 8 native observations, 4 archive readbacks, 4 user findings. The added test retains original PID/owner/exit/panic evidence; it did not change runtime close code. Prior failure 51065038707 remains historical, no claim about root cause or eliminated intermittent race.
- Prior combined e9bbbcbc: actual compact/P09 test PASS, 182 native P09 checks; overall failed at diagnostic Close.

Merge combines disjoint changes from maximum-volume and owner-close branches plus working-branch historical CI repair `b1ca8553423c02e2b4898b70039fdbe4d21f917e`, preserving exact previously tested blobs. Full Rust matrix also enabled on combined verification branch so integration can be tested BEFORE merge to development. Separate combined native acceptance stays enabled. No stable/main/release changes; no final EXE. New exact CI OPEN; physical devices, musical and T24 gates not closed.
