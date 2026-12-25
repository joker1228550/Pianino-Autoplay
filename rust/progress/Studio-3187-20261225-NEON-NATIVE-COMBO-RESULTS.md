# 25.12.2026 · Дополнительный аудит Neon и нативный dropdown

Сохранены результаты существующей independently verified measured ветки e211051f и её интеграции a0e10913 с ad64c4fb. Не заменять их консервативным вариантом 3705be6cd6563a46b26027f79cd704cab4da27e2: core 51704985979 остановился на rustfmt, migration 51704985867 2/2; вариант не продвигается. При попытке создать formatted ref обнаружена уже существующая более сильная ветка; её не перезаписывали.

- Полный f838: 570 PNG CRC/SHA, 104 обязательные миниатюры просмотрены, 19 групп, 128 stock и точный Portable. Halo ad64 PASS, интегрированный кадр подтверждает те же значения RGB (яркость вокруг двухпиксельного фокуса).
- a0e10913: Rust 6/6, UIA 3/3, owner 5/5, migration 2/2, supplementary 4 routes, measured 2/2. Локально 627 response SHA, 44 PNG и 23 retained file SHA. M0 51704344948 продолжается.
- Реальные кадры обнаружили белый native dropdown в настройках октавы и обновлений. 0887a17cedaa46eb8216cd41f394de207372dcef: плавная закрытая face и стрелка, сохранены native HWND/selection/keyboard/UIA, системный high contrast. Первый run 51705772889 остановился на форматировании. c79dd9af4fb64d4155c73e4d0e12affb45015662: точный rustfmt. [Run 51706131654](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51706131654): шаг exact formatting/native controls/strict Windows lint PASS. Реальная сборка и снимки normal/corrupt octave ещё не завершены. Popup selection, scrollbars и внешние WebView остаются системными. Нужен реальный кадр update policy. Нет заявления об отсутствии всех визуальных дефектов.

Прежние T18/T34, physical owner, private corpus, signer и production gates остаются открытыми. Product registry 5380ad1c108e77fdc87c7394012090a729c45fb1; full acceptance false, stable/live publication не выполнены.
