# Кандидат · компактная библиотека, транспорт и UI Automation

Base: 2f71bb9446568d08fd96df4e69d10fdc4054839b. Candidate only; no promotion or manual acceptance.

- Compact menu owns click routing while open, bounds scale to the logical panel, keyboard context-menu key / arrows / Enter / Escape, Home/End row navigation; filtering and rename do not activate hidden actions. The deletion confirmation is cleared on dismissal.
- Separate focus identities for seek and source, keyboard Home/End, range control with seconds and same owned seek handler. Compact buttons/list items use current song identity, shared action guards and scroll geometry.
- Updated native manual-feedback proof and added a geometry regression for 96/120/144 DPI. Exact build and Windows proof still required; no physical game or audio test claimed.
- No stable/main publication, no EXE delivered. No changes to models, weights or game input worker.

## Повторный блок · 22 декабря 2026

Первый нативный прогон [51037720106](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51037720106) собрал приложение, но Home seek не прошёл. Причина в приоритете глобальной команды HUD (Home) над фокусом перемотки; обработка перенесена до общего разрешения клавиш. Migration diagnostics [51037720079](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51037720079) SUCCESS.

Добавлены прямой переход из компактного меню к P09 после асинхронной подготовки, видимая кнопка «Игра и акапелла», единая предварительная проверка готовности, UI Automation всех четырёх экранов P09 с изоляцией владельца/страницы, тест реального UIA клиента и запрета неявного запуска. Не менялись правила подтверждения, физическая проверка и транспорт. MIDI без вокала и проверка реальной игры остаются OPEN. Новый кандидат требует точного нативного прогона; основная ветка не изменена.
