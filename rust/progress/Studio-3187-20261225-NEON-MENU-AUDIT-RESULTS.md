# 25 декабря 2026 — аудит и единый Neon для меню и настроек

Запрос владельца: проверить все меню, подменю и настройки, убрать пикселизацию и соблюдать единый Neon. Полное ТЗ не закрыто; production registry `5380ad1c108e77fdc87c7394012090a729c45fb1` не изменён, релиз не принят.

## Фактическая работа
- Базовый c835: архив 17812788909, CRC всех 2324 entries, 570 PNG (chunk CRC, размеры, SHA), 27 размеров изображений; визуально просмотрены 28 репрезентативных кадров. Не заявляется ручной осмотр всех 570.
- `6309a64d`: общий native-size raster округлений, кругов, треугольников, rounded strokes; gradient и клавиатура используют общий код. Нет уменьшенного bitmap для интерфейсных примитивов. Системные роли и High Contrast сохраняют исходный fallback.
- `961f278f`: единый native owner-draw кнопок в пяти theme-модулях, сглаженные check marks, bounded reusable RGB tile; настоящие HWND, UIA, клавиатурные состояния и системная доступность сохранены. Оба первых запуска 51699007526/51699201750 не прошли rustfmt; точные исправления `1dccc0d4`.
- `3a1f989b`: гладкое обрезание обложек, нота-заглушка, исходные изображения и premultiplied blend сохранены. Обязательный аудит 19 групп и 104 именованных реальных кадров, CRC/SHA всех PNG, 15 файлов Portable/14 manifest digests, исходники всех canvas и пяти native theme. Первичные Rust/UIA format failures сохранены; `f838b6e0` — точная исправленная композиция с единым дополнительным native build для Help, audio profiles, audio diagnostics, diagnostics export.

## Доказательства текущего кандидата
- Предыдущая иконка 57b5b060: native 5/5 и UIA 3/3 SUCCESS.
- [Focused raster/control](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51699383653): 3/3; Windows 9 appearance, 56 canvas, 3 native checkbox; Linux 8 appearance, Clippy strict both; CRC/SHA логов 17815230130, 17814197608 проверены.
- [Native](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51699954356) 5/5, [UIA](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51699954395) 3/3, [Supplement](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51699954448) PASS всех 4 маршрутов. Точный EXE `ee18c703976e1434dd715758d5a92998341591b1c16b66e000e0ef89315920c0`.
- Локальный независимый readback: 379 responses, 25 PNG, 5 files, 5 clean exits по пяти owner routes; дополнительные 210 responses, 15 PNG, 15 файлов с SHA; итог 589 responses, 40 PNG. Архивы CRC/SHA совпали; визуально просмотрено 20 репрезентативных новых кадров (включая Help, device/voice/target, Assist, P09, collection, diagnostics); не заявляется all-menu visual acceptance.
- [Rust](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51699954483): формат, historical both, Linux PASS; Windows independent release profile ещё выполняется. [M0](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51699954369): выполняется, финального архива и полной визуальной приёмки этого коммита пока нет.

## Производительность
[Test-only benchmark](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51700413070), точный parent f838b6e0, 60 кнопок + панель/иконки, 3 размера, 7 пар ×20. Rust test PASSED; workflow FAILED только из-за grep ^PN_...: libtest добавил имя теста к первой строке. Независимый локальный readback ZIP 17815480135 (SHA 72d5de27b5eb8ef57cc5648408100eb74d3f3acd17c363552bd2963374992e50) подтвердил 21 измерение, 3 GUI проверки и test result. Без повторной компиляции добавлена отдельная [проверка исходного артефакта](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51701183582).
- 880×520: median 0.30024 → 0.732605 ms.
- 1320×780: 0.539195 → 1.528805 ms.
- 1760×1040: 0.82861 → 2.460775 ms.
GDI и USER 2→2 во всех трёх случаях. Это цена AA в изолированном компоненте, не whole-app speedup или strict T34. Test-only FFI redeclaration warnings сохранены.

## Границы
Не меняли системную тему, не подменяли встроенные OS scrollbars/comboboxes, не стилизовали произвольный контент WebView. Нужны полный точный M0, оставшиеся model-manager/physical DPI/owner checks, физический звук и игра, реальный закрытый corpus, T18 качество (26/30), строгий T34 и финальные 65 исторических групп/20 условий. Не публиковать старый c835 как новый интерфейс и не активировать production update.

## Дополнительный исправленный дефект визуального аудита

На текущем реальном `audio-profiles/stable_picker.png` обнаружен тёмный непрозрачный halo вокруг фокуса CTA. Замер x=700: строки 485/486/489/490 почти чёрные (17–42); фокус 487/488 = (8,9,20). `8e11d0a77acdaee57921b0e2850c815cb2526ef5`: световые beam/LED эффекты композитятся поверх реального пикселя, а тёмный фокус на cyan CTA остаётся узким без непрозрачного ореола. [Focused exact native regression](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51701733731) запущен: проверяет яркость градиента вокруг фокуса на фактическом 880×520 capture. Пока отдельный child, без утверждения PASS или включения в f838.

Независимый [retained benchmark readback](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51701183582) завершён 1/1 SUCCESS; артефакт 17815026638, SHA256 9e33fb591a5b717f7fbd611997fe4255f435339a3b79898b25a3943c3e534918. Исходный неудачный grep workflow сохранён. Windows Rust independent release profile и точный M0 f838 ещё выполняются; стабильный EXE не выдаётся.

Первый glow workflow 51701733731 завершился отказом rustfmt (один вызов теста). Без изменения функционального кода внесён точный formatting patch `ad64c4fb3be69c9daeb9f9e0d0a35fe5bdabfdf0`, [focused regression](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51701933667) в процессе. Не засчитывать первый запуск как PASS, не заявлять результат ещё не полученного снимка.
