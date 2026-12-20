# Pianino Studio 3.18.7 · фактический Portable с 15 файлами

Дата: 20 декабря 2026. Проверенный исходник:
`8e0a05c98b56e9a619f29ed9d7d14486ffe1bd33`.

**Фактический fonts15 Portable и его отдельный post-ZIP proof прошли проверку.**
[Main run 50612689036, attempt 1](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50612689036),
[Windows job 156172382542](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50612689036/job/156172382542)
завершились SUCCESS. API подтверждает успешные шаги 43 «Package the exact tested
portable binary», 44 «Verify the actual extracted Portable and its private fonts»
и 45 «Exercise the fixed and adaptive modes in the exact extracted ZIP».
История реализации и первого отказа упаковки сохраняется в
[предыдущем отчёте](Studio-3187-20261220-PORTABLE-FONTS.md).

## Точные pins

| Объект | Значение |
| --- | --- |
| Artifact | `17360919531`, `windows-piano-proof-50612689036-1` |
| Artifact bytes | `72620596` |
| Artifact SHA256 | `91dce77379022664497cbb632d44dbcf43befbde0fd898068b254cf67e92b104` |
| Portable bytes | `28583714` |
| Portable SHA256 | `c0b0b7853c541b1977c119bea8731684c376ba79eed0dd4f3c89a66f0ed471da` |
| Portable schema | `pianino-rust-portable-15-v1` |
| PNFILES3 inventory SHA256 | `2e69a20620649ab0b52ea761a5d40190b8837573ef50b35950d1a4a3eed20e13` |
| Studio EXE bytes | `10392576` |
| Studio EXE SHA256 | `b8b62ee96e9e374937e4950836766ad4e4aff90bed820ba76cb8aaa66f8843c5` |
| Worker SHA256 | `a70639c2686985d953d49852ad5a58c2504d193f5167b700dec1d1373a7524e8` |
| Bank SHA256 | `32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6` |

Артефакт скачан один раз; локальные размер и SHA256 совпали с API. Из него
извлечены только Portable, post-ZIP proof и относящиеся к нему логи.
Строгий reader подтвердил ровно 15 членов, канонический PNFILES3 и все семь
закреплённых ресурсов: четыре TTF, две OFL и provenance. `build.json` содержит
тот же source commit, схему, font pins и хеши бинарных файлов;
`unsigned=true`, `release_accepted=false` сохранены.

API provenance и полный inventory:
[api-provenance.json](studio-3187-20261220-portable-fonts15/api-provenance.json),
[summary.json](studio-3187-20261220-portable-fonts15/summary.json),
[portable-input-readback.json](studio-3187-20261220-portable-fonts15/portable-input-readback.json).

## Независимый post-ZIP readback

Reader выполнен из checkpoint точного `8e0a05c`, полученного из Git object
database. Проверены 671 declared source file; с transitive imports checkpoint
содержал 708 файлов. Рабочее дерево не подставлялось. Локально Windows PE
не исполнялись. Результат reader полностью совпал с сохранённым результатом
Windows CI:
[postzip-reader-result.json](studio-3187-20261220-portable-fonts15/postzip-reader-result.json),
[readback-comparison.json](studio-3187-20261220-portable-fonts15/readback-comparison.json).

Подтверждены два процесса из извлечённого пакета, PID `1136` и `1856`, их
retained process handles, HWND `8192590` и `14942282`, точный image path и
два выхода с кодом 0. Все 22 команды UIA связаны с этими владельцами;
stale snapshot retries отсутствовали. Первый процесс штатными controls
сохранил 125%, второй восстановил это значение. Настройки имеют точные байты
`504e4150505231007d`; профиль расположен вне bundle. Состав пакета до и после
запусков совпал, дополнительные зависимости не копировались.

Все девять отрицательных вариантов отклонены: отсутствующий, изменённый и
лишний шрифт; чужой ZIP; неправильные owner и image path; изменённый конечный
inventory; профиль внутри bundle; измерение glyphs, отвязанное от кадра.

## Три фактических кадра

| Поверхность | Подписей действий проверено | Минимальный запас ширины |
| --- | ---: | ---: |
| [Home](studio-3187-20261220-portable-fonts15/portable-zip/home_125.png) | 7 | 65 px |
| [Studio](studio-3187-20261220-portable-fonts15/portable-zip/studio_125.png) | 10 | 16 px |
| [Source](studio-3187-20261220-portable-fonts15/portable-zip/source_125.png) | 14 | 15 px |

Все три PNG просмотрены исполнителем и повторно независимо root. Основные
действия и кириллица читаемы; пересечений основных кнопок и обрезанных
подписей этих действий не обнаружено. На Studio строка описания композиции
имеет видимое сокращение, которое не затрагивает основные действия.
UIA geometry и GDI advances относятся к тем же сохранённым paint.
`second_root_visual_review=true` имеет только этот ограниченный смысл:
[visual-review.json](studio-3187-20261220-portable-fonts15/visual-review.json),
[root-visual-review.json](studio-3187-20261220-portable-fonts15/root-visual-review.json).

## Что остаётся открытым

- Этот Portable содержит приложение `8e0a05c`. Новая owner-bridge реализация
  в него не входит и этим proof не подтверждается.
- Известный дефект маршрута Return/HUD в `8e0a05c` не закрыт. Три кадра fonts
  не заменяют проверку всего маршрута сохранённого разбора.
- Последующая [проверка обновления и отката](Studio-3187-20261220-FONTS15-UPGRADE.md)
  на `69d6383` подтвердила **N16 → fonts15-17 → N16** и deployment
  **M15 → N16 → fonts15-17**. Это отдельные фактические Windows-сценарии,
  а не расширение области трёх post-ZIP кадров. Download/Resume нового
  signed fonts15 fixture ещё ожидают повторного native.
- Scope кадров: Home/Studio/Source, **880×520, 96 DPI, текст 125%**. Точное
  имя выбранного GDI face отдельно не измерялось. Другие DPI/страницы,
  физический ввод и звук, чистая установка Windows и полная UI-приёмка
  этим блоком не заявляются; `production_acceptance=false` сохранён.

Компактное доказательство находится в
`studio-3187-20261220-portable-fonts15/`. Оно содержит исходные check/readback,
UIA transcript, три PNG и layout, настройки/fixture, API metadata и
независимые итоги. [manifest.json](studio-3187-20261220-portable-fonts15/manifest.json)
фиксирует размеры и SHA256 всех удержанных файлов. ZIP, EXE и полное исходное
дерево в этот каталог не включены.
