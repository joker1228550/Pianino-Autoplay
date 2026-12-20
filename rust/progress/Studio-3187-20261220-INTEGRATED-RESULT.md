# Pianino Studio 3.18.7 — связанная приёмка 20 декабря 2026

Исходники приложения: `9941657731933ffd7782219d5d6187dab2d44bd5`, дерево
`ab92a2eccb1007dad7cb2817736ac6cd3494bb61`. Предшествующее исправление Windows
сборки — `f6756655c0af5c8c48343b7beb38d181823524c2`. Оба опубликованы в
`implementation/neon-studio-20261207`; дерево GitHub побайтно соответствует
локальному Git tree. Полная приёмка релиза остаётся открытой.

## Последующие ревизии

Этот отчёт описывает `9941657` и сохраняет его фактические результаты.
Исправленная подпись источника и удержание compressed-audio доказательств
опубликованы в `07e7420`; его [основной Portable и независимые читатели](Studio-3187-20261220-PORTABLE-07E-RESULT.md)
прошли. Выявлен отдельный дефект порядка ключей `build.json`: 13/15 raw
совпадений при одинаковых значениях JSON, а не полный PASS воспроизводимости.
Полный прежний HUD, канонический JSON и MSVC `/Brepro` опубликованы в
`7b939fee`; собственные native-прогоны и реализация автоматических обновлений
отслеживаются в [текущей приёмке](ACCEPTANCE_RU.md). Эти новые результаты
не меняют исходный FAILURE старого run `50652513125`.

## Что изменено

- Исправлена связь с Windows SDK Media Foundation GUID library. Реальные
  MSVC сборки прошли; расширение таймаута холодного UIA bootstrap не меняет
  бюджеты отдельных действий и не повторяет изменяющие действия.
- В «Звучание → Выход → Прежний звук…» доступен явный перенос старого
  `preview-audio.json`: просмотр источника, выбор текущего устройства,
  применение и сохранение. Старый waveOut ID не объявляется WASAPI ID.
- Управление моделями принимает подписанный ZIP для preview/install/repair.
  Проверяется существующая доверенная подпись до распаковки весов; одобрение
  связано с точными байтами контейнера. Предыдущая версия сохраняется,
  активация требует отдельного действия. Production trust anchor не подменён.
- Исправлены два отказа проверочной инфраструктуры: точный набор
  унаследованных manifest-тестов и UTF-8 локализованного ответа production CLI.
  Первичные неудачные протоколы сохранены.

Уточнение пользователя об AUTO обложках сохраняется: изображение страницы
MIDI не назначается песне автоматически. Старые неудачные AUTO картинки
повторно не запрашиваются и не блокируют перенос музыки. Это не меняет
правила сохранения явно выбранных ручных обложек.

## Фактические результаты на 9941657

| Блок | Native run | Результат и границы |
| --- | --- | --- |
| Legacy-аудио | [50652513200](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50652513200) | SUCCESS; 25 точных Windows tests; оригинальный CLR serializer; 26 действий, 56 команд, 12 состояний, 6 просмотренных PNG, 734 source bindings; 7 отрицательных контролей. Независимый локальный readback PASS. |
| Подписанный Model ZIP | [50652513068](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50652513068) | SUCCESS Windows и Linux readback; 28 tests в 7 запусках, 31 CLI-сценарий, 6 UI-наблюдений, 2 просмотренных PNG, 9 отрицательных контролей. Fixture trust; production publisher и музыкальный inference не заявлены. |
| Current bundle и музыкальный мастер | [50652513233](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50652513233) | SUCCESS Windows и Linux readback. Music: 1 active +2 trash, 1 missing optional AUTO, 22 наблюдения, 61 команда, 5 PNG, 6 отрицательных контролей. Не является GUI-прогоном всей личной библиотеки 65+90. |
| Rust matrix | [50652513175](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50652513175) | format, Windows, Linux и numeric-review SUCCESS. Последний сохраняет различия ОС и `release_accepted=false`; green не означает разрешённое изменение численной политики. |
| Восемь связанных focused workflows | [focused-readback.json](studio-3187-20261220-integrated-native/focused-readback.json) | Все 11 jobs успешны: доступность/поиск, редактор, dual output, Piano Roll, перенос, сохранённое исполнение, версии, update prefs. Точные scope flags сохранены. |
| Основной Windows Portable | [50652513125](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50652513125) | FAILURE на проверке подписи источника обложки `library_online.ps1:79`, до упаковки. Этап native recognition и compressed input SUCCESS. Portable этой ревизии не создан; первичный отказ сохранён для исправления и повторного запуска. |

Подробные результаты: [legacy](Studio-3187-20261220-LEGACY-PREVIEW.md),
[Model ZIP](Studio-3187-20261220-MODEL-ZIP-NATIVE-RESULT.md).
В workspace Debug и Release Windows получены по **2 486 passed, 0 failed,
37 ignored**; Linux — по **2 205 passed, 0 failed, 32 ignored**. Подсчитаны
только соответствующие полные workspace steps, по 50 test-binary summaries;
последующие focused probes не прибавлялись к этим числам. Форматирование и
Clippy всех целей также прошли. Исходные vendor warnings остаются в логах.
Доказательства root находятся в `studio-3187-20261220-integrated-native/`;
`* -text` сохраняет исходные байты Windows и переводы строк. Сжатые job logs
получены декодирующим GitHub connector; это явно отличено от оригинальных
stdout/stderr внутри Actions artifacts.

## Как трактуются focused diagnostics

Поиск настроек, UIA TextPattern и версии в отдельных workflows запускаются с
`--diagnostic-only`. Поэтому `scenario_completed=true` сочетается с
`main_window_bound=false` и `native_acceptance=false`/`native_passed=false`.
Это заданный scope успешного harness, а не обнаруженный дефект продукта.
В основном Portable workflow те же drivers запускаются без diagnostic flag,
связывают commit/EXE/bank/MIDI с `window-check.json`; package повторно вызывает
строгие readers без разрешения diagnostic receipt. Для такого результата
нужен фактический основной run, один source wiring его не заменяет.

## Незакрытые условия

Физические Windows 10/11, слышимый звук и реальные MIDI/audio устройства,
Majestic input и голос, Narrator/IME, физические DPI и длительная аппаратная
нагрузка не подтверждены Windows Server CI. Полный перенос личных настроек
требует отсутствующего выбранного `settings.json` и соответствующих источников;
независимый перенос музыки работает без них. Production signing publisher,
модельный канал и обновление стабильной установки не выдуманы. Dettato
historical MIDI/quality conflict и GM42 на MusicNet2382 остаются открытыми.

Статусы полной матрицы не повышены: 43 основные строки, 42 действующих маршрута,
0 полностью принятых. Исторический инженерный ориентир 93% не является долей
закрытой приёмки.
