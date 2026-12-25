# 25 декабря 2026 · отдельная готовность запуска, проверенная семантика и T18

## Закрытые программные проверки предыдущего кандидата

- `8417eb36f12167da78c25394a0edb2fa480e9e21`: [Rust](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51685451977) 6/6, [native](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51685451961) 5/5, [UIA](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51685451956) 3/3, [migration](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51685452062) 2/2, [M0](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51685452114) verify SUCCESS; шесть дополнительных closure jobs SKIPPED, не PASS. Скачан архив 17810341363, CRC 2324 записей; вложенный Portable 15 файлов, CRC и 14 SHA-256 по манифесту, 128 stock ZIP/folder/Rust, scale 100/110/125, exact extracted Portable manual-feedback. EXE SHA-256 4c1a785e3b78300be72f339e9b216906acf63e542b2215eeb8d3a8b05e649eb8; Portable SHA-256 921625245d454dc1d9fd50fa618c56e3ff9c7def81efdb1242eaa6ef6095eb37.
- Все пять native архивов имеют тот же EXE: независимо прочитаны CRC, SHA-256 и 378 сырых ответов (точные CRLF), 25 PNG и 5 сохранённых файлов, 5 clean exits. Физические input/sound/game и owner acceptance остаются false. 

## Новые независимые блоки

### T33/T34 · семантическое дерево

`39fa41f42acef63f7ebb772cd40a40b26e377112`, [контракты и измерение](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51691831853), [миграция и readback](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51691831581), [settings/text](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51691831614). Прежняя валидированная топология используется только при точном совпадении упорядоченных ID/parent/identity/role/mask/context. Сцена закрыта для внешней мутации. Все изменяемые поля, размеры, прокрутка, serial overflow проверяются; при изменении структуры полный исходный валидатор. Никаких изменений уведомлений или disconnect. В обоих архивах CRC и SHA сверены, семь пар exact=true, 10066 узлов, 20 повторов в каждой паре. Медианы компонента: Windows 15.418→10.4724 мс (−32.08%), Linux 26.618902→21.570969 мс (−18.96%). Это не замер всего процесса, строгие T34 50/1000 не закрыты.

### P09/T43 · раздельная готовность запуска

`30f2185fe59403a070e2e9c964d7291de3dae7bb`, [native](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692253701) SUCCESS. После просмотра launch-880 предыдущего кандидата устранена дублирующая подсказка: для вокала и MIDI отдельные реальные условия и клавиши запуска, строка текущих MP3, профиля, выхода и микрофона. Общая read-only проекция для canvas и UIA. Guard фактического запуска не ослаблен. Первый кандидат `2988e53b` получил rustfmt отказ и E0502 в тестовом helper; исправлены формат, lifetime и лишнее копирование строки. Проверены контракт, геометрия, сборка и actual performance route. Архив 17810633886 SHA a395140edc095ec5b825acd7b823379a3e8fc19b15cd294dcffdc398350690f5; локально CRC, 107 response SHA, 9 PNG SHA/dimensions, 2 saved file SHA и 1 clean exit. Нет физического запуска/звука/игры.

### T18 · frozen FIFO v2

`25ae1ce8d0db5d87f79ab08a0c13ed5221ecf6c1`, [проверка](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51691470684). До просмотра результатов фиксированы оставшиеся пять recording IDs 1759,2191,2298,2556,2628, окно index 1, вне пяти development recordings данной политики. Исторический MusicNet, не независимый held-out, training exposure не подтверждён. Core Windows/Linux PASS. Четыре скачанных архива CRC/SHA и actual MIDI bytes проверены: 1759,2191,2298,2556 — baseline/reference exact, strict PASS до/после, ноль изменённых нот, ни одного улучшения. 2628: HTTP 503 до inference, aggregate SKIPPED. Запрошен повтор только failed jobs; успешные кейсы не перезапускать. Полный T18 не закрыт, прежние строгие 26/30 не подменены, production default не изменён.

## Композиция

`c835d2cd67910bec3d52ea1f858699866e7ba86c`, tree `a9c6f173351dc93d5796d19ef7d6bd0069a8f8d6`: две независимые проверенные ветки объединены точными 13 blobs, без конфликтов и исследовательского кода. [Rust](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692907158), [native](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692907098), [UIA](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692907040), [migration](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692907073), [M0](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692907112). Новые интеграционные gates ещё не пройдены. Не изменять product registry, main/stable, подпись, live-update или требования. Финальное ТЗ не принято.
