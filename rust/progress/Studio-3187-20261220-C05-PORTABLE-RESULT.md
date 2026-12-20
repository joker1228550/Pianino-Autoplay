# Независимый readback Portable из c05e4a8

**PASS для фактического Portable из Windows run `50637236368`, commit `c05e4a8e4c835b0dd1003132f49ee7ef9afb87c4`.** Точный reader этого коммита проверил исходный ZIP, пятнадцать файлов, шрифты, процессы распакованного приложения, сохранение масштаба и три кадра. Дополнительно на Linux пересчитаны все 38 reader-функций упаковщика; Windows PE локально не исполнялись.

Этот результат относится к `c05e4a8`. Последующие изменения owner-стенда, legacy-маршрутов и остальных подсистем в него не включаются. Он не заменяет их отдельные нативные gates.

## Источник и идентичность

| Объект | Значение |
|---|---|
| Run | [50637236368](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50637236368), attempt 1, success |
| Windows job | `156249137274`, `verify`, success |
| Artifact | `17371422961`, `windows-piano-proof-50637236368-1` |
| Исходный artifact ZIP | 72 929 597 байт; SHA-256 `a6e5cbad1abf90d6dfacddad65f13aecbae182a58bbd85efd6ba5aa8e9b1534d` |
| Фактический Portable | `Pianino_Studio_3.18.7_Rust_Portable.zip`, 28 736 774 байта |
| SHA-256 Portable | `e316586dbb194aaeb4d3b5427c911ec41fdaad7f8a11aa47f1bb42fc24aa6433` |
| Контракт Portable | `pianino-rust-portable-15-v1`, инвентарь `PNFILES3` |
| SHA-256 инвентаря | `7ef56fcb8f97b6b1e3821b955da56482045da9fc6157570f4c19c51fae72b746` |

Исходный artifact ZIP повторно хеширован локально: размер и SHA-256 совпали с GitHub API и upload log. В нём 2134 файла; все присутствуют в извлечённом оригинале. Привязки сохранены в [api.json](studio-3187-20261220-c05-portable-result/api.json) и [archive-verification.json](studio-3187-20261220-c05-portable-result/archive-verification.json).

Исходники readers получены отдельным `git archive c05e4a8…`. Изменяемое рабочее дерево не использовалось. Все **703** source entries Portable receipt совпали с закреплёнными байтами; дополнительно сверено объединение **772** путей из retained source manifests полного артефакта. Исторический timing oracle использует `git show` с тем же полным commit, читая объекты Git, а не текущие рабочие файлы. [source-bindings.json](studio-3187-20261220-c05-portable-result/source-bindings.json) содержит хеши.

## Прямой Portable reader

Исполнен закреплённый вызов:

```text
python3 -B rust/baseline/tools/portable_zip_receipt.py OUTPUT ZIP c05e4a8e4c835b0dd1003132f49ee7ef9afb87c4 --negative-controls
```

Результат — `passed=true`. Все девять повреждённых вариантов отвергнуты: отсутствующий, заменённый и лишний шрифт; другой ZIP; чужой владелец окна; другой image path; изменённый инвентарь после запуска; профиль внутри bundle; GDI-измерения, привязанные к другому кадру. Отдельный self-test прошёл **16** ограниченных parser controls. Результаты: [exact-readback.json](studio-3187-20261220-c05-portable-result/exact-readback.json) и [reader-self-test.json](studio-3187-20261220-c05-portable-result/reader-self-test.json).

Пятнадцать файлов состоят из четырёх бинарных компонентов (`Pianino_Studio.exe`, companion, bank, WebView2 loader), семи font assets и четырёх файлов документации/метаданных. Семь font assets — четыре TTF, две OFL-лицензии и provenance JSON. Их размеры и SHA-256 равны закреплённому контракту. Дополнительных файлов нет; инвентарь после двух запусков не изменился. Полный список — [portable-inventory.json](studio-3187-20261220-c05-portable-result/portable-inventory.json).

Нативные записи подтверждают два разных процесса, запущенных из новой распаковки того же EXE: Home PID `6980`, document PID `5984`. PID процесса, process handle, HWND owner, QueryFullProcessImageName и SHA-256 изображения согласованы. Оба процесса завершились с кодом 0. Профиль расположен отдельно от bundle, дополнительных зависимостей в него не копировали.

В первом процессе через настоящие UIA-действия выбран и сохранён масштаб текста **125%**; второй процесс стартовал с этим значением. Проверены 22 UIA-команды без transient snapshot reads, исходная десятинотная MIDI fixture, неизменность документа при переходе Studio → Source, настройки и GDI-измерения кириллицы из тех же submitted paints. Транспорт и звук в этом сценарии не активировались.

## Полный Windows job и привязка build

Все **48** шагов job завершились `success`, включая 43 основных шага подготовки, сборки и проверок с номерами 3–45. Последние обязательные проверки: упаковка точного протестированного бинарника, запуск фактически распакованного Portable со своими шрифтами, fixed/adaptive modes из того же ZIP. Native log содержит `M1_WINDOW_PASS` для 295 client и 13 HUD кадров, 159 clean exits; заключительный `PORTABLE_RANKED_PASS` подтверждает четыре скорости, Stop, tie, switch, backup и девять экспортированных строк. Это данные исходного Windows-прогона, не локально повторённое GUI-исполнение. Сводка: [main-gates.json](studio-3187-20261220-c05-portable-result/main-gates.json).

Для независимой проверки `build.json` исходный `package_portable.py` из c05 повторно прочитал полный комплект native receipts. Все **38** его reader-функций прошли: в том числе основной startup, browser, переносы и восстановление, настройки, UIA, appearance/text scale, MIDI output, attempt review, update settings, timing oracle и recognition Studio. Хеши основного `window-check.json` и `native-recognition.json` совпали с записями в оригинальном [build.json](studio-3187-20261220-c05-portable-result/build.json).

У повторной локальной упаковки **13 из 15 файлов побайтово совпали** с оригиналом. Значения `build.json` равны полностью, включая порядок массивов; изменился только порядок ключей объекта `selection_tracks.projects`. Обе сериализации соответствуют исходной compact-JSON функции. В `SHA256SUMS.txt` поэтому отличается только производная строка `build.json`. Побайтовая воспроизводимость ZIP не заявляется, локально полученный контейнер не публикуется; принимаемый Portable остаётся исходным `e316586d…`. Различие явно отражено в [package-reconstruction.json](studio-3187-20261220-c05-portable-result/package-reconstruction.json).

### Восстановление пустых каталогов для полного readback

Actions artifact содержит только файлы, без directory entries. `draft-profile/check.json` объявляет `parent_before={}` и `parent_after={}`, но соответствующие пустые `parents/before` и `parents/after` не представлены в ZIP. Reader этого маршрута требует существование корней.

Для полного упаковочного readback создана отдельная временная копия извлечённого evidence. Только эти два явно пустых каталога восстановлены по привязанному receipt. Файлы, исходный ZIP, исходное извлечение, код readers и их проверки не изменялись. Это условие воспроизведения записано в [empty-directory-restoration.json](studio-3187-20261220-c05-portable-result/empty-directory-restoration.json). Прямой Portable reader выше прошёл на исходном извлечении и такой подготовки не требовал.

## Независимый визуальный просмотр

Все три исходных PNG просмотрены отдельно и сверены с capture records. Размер — **880 × 520**, системный DPI — **96**, масштаб текста — **125%**.

| Кадр | Наблюдение |
|---|---|
| `home_125.png` | Заголовок, описание и семь действий читаемы. Длинное «Распознавание локального WAV» помещается, основные кнопки разделены. |
| `studio_125.png` | Десятинотный документ, шкала, клавиатура, основные действия и transport читаемы. Вторичная строка метаданных использует явное многоточие. |
| `source_125.png` | Выбрана C4, первая из десяти нот. Дорожка, время, сила 96, длина 480 тиков и темп различимы. Таблица, детали и нижние действия не перекрываются. |

Блокирующих наложений и обрезки критичного текста не найдено. Совпадение размеров кириллических надписей и доступных областей дополнительно проверил reader по GDI-layout того же кадра. [visual-review.json](studio-3187-20261220-c05-portable-result/visual-review.json) содержит покадровые хеши, HWND/PID и замечания. Все остальные кадры полного Windows job этим отзывом не объявляются визуально просмотренными.

## Компактные доказательства и границы

Соседний каталог содержит исходный build, полный инвентарь, source hashes, API metadata, локальные readback, три PNG, сжатый журнал job и `native-evidence.zip`: **20 оригинальных элементов, 286 111 байт ZIP**. Их байты и переводы строк сохранены; опись — [native-inventory.json](studio-3187-20261220-c05-portable-result/native-inventory.json). Job log получен как декодированный UTF-8 текст GitHub connector, что отдельно записано в `job-log-origin.json`. Хеши всего комплекта — [manifest.json](studio-3187-20261220-c05-portable-result/manifest.json).

Большие PE, bank, аудио, шрифты и исходные ZIP в Git повторно не включены. Для полного повторения packaging readers нужен оригинальный artifact; его полный ZIP и извлечение сохранены во временной рабочей среде.

Это проверка внутренней неподписанной сборки и контролируемых нативных сценариев. Portable font route использует `--ci`, изолированный профиль и синтетические десять нот. Чистая установка Windows, физические устройства и мониторный DPI, пользовательский плейлист, музыкальная пригодность и производственный выпуск не приняты. `production_acceptance=false`, `release_accepted=false`, `dettato_real_model_accepted=false` сохранены. Результат **не переносится на последующие коммиты**, включая новые legacy-изменения.
