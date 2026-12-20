# Независимый readback Portable из 35d693b

**PASS для фактического Portable из Windows run `50640617204`, commit
`35d693bb8835039b59ce1269c576ac3f4bd619fb`.** Reader получен отдельным
`git archive` именно этого коммита. Он проверил исходный ZIP, пятнадцать файлов,
семь font assets, запуск из распаковки, сохранение масштаба и три исходных PNG.
Дополнительно на Linux повторно прошли все 38 reader-функций упаковщика;
Windows PE локально не исполнялись.

Результат относится только к `35d693b`. Новые профили WASAPI, диапазон WAV
и music-only transfer из последующего рабочего блока сюда не включаются.

## Идентичность исходного артефакта

| Объект | Значение |
|---|---|
| Run | [50640617204](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50640617204), attempt 1, success |
| Windows job | `156259763505`, `verify`, success |
| Artifact | `17372798340`, `windows-piano-proof-50640617204-1` |
| Исходный artifact ZIP | 72 934 106 байт |
| SHA-256 artifact ZIP | `78b3891c6e18aaa39d5da182e6ae511b70f0f283e654295a744651b4b86d4e4b` |
| Фактический Portable | `Pianino_Studio_3.18.7_Rust_Portable.zip`, 28 736 124 байта |
| SHA-256 Portable | `6f222570674300ac4d3e7259278ca51240b70a70ca0b43c2afe62e60b4acac32` |
| Контракт | `pianino-rust-portable-15-v1`, инвентарь `PNFILES3` |
| SHA-256 инвентаря | `c84f9a3366c657037ef22591c2c20429fc03dcbd885b40554553c0125974cd7e` |
| SHA-256 EXE | `50b97e09d30cf8fae0943f6edccb04511801961fb4deddb3ce176fd4c9e2c11d` |
| SHA-256 bank | `32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6` |

Хеш и размер ZIP повторно пересчитаны локально и совпали с GitHub API.
Проверены все 2134 исходных ZIP members: каждый файл извлечённого оригинала
побайтово совпал с архивом. Исходный архив и извлечение не изменялись.
Привязки: [api.json](studio-3187-20261220-35d-portable-result/api.json),
[archive-verification.json](studio-3187-20261220-35d-portable-result/archive-verification.json).

Все 703 source entries Portable receipt совпали с закреплёнными исходниками.
Дополнительно проверено объединение 774 путей из retained source manifests
полного артефакта. Исторический timing oracle читает `git show` с тем же полным
SHA из object database; изменяемые рабочие файлы не используются.
Хеши находятся в [source-bindings.json](studio-3187-20261220-35d-portable-result/source-bindings.json).

## Прямой readback и реальные процессы

Исполнено из закреплённой копии исходников:

```text
python3 -B rust/baseline/tools/portable_zip_receipt.py OUTPUT ZIP 35d693bb8835039b59ce1269c576ac3f4bd619fb --negative-controls
```

Результат `passed=true`. Все девять повреждённых вариантов отвергнуты:
отсутствующий, заменённый и лишний шрифт; другой ZIP; чужой владелец окна;
другой process image path; изменившийся после запуска инвентарь; профиль внутри
bundle; GDI-измерения от другого кадра. Отдельный self-test прошёл 16 ограниченных
parser controls. Результаты: [exact-readback.json](studio-3187-20261220-35d-portable-result/exact-readback.json),
[reader-self-test.json](studio-3187-20261220-35d-portable-result/reader-self-test.json).

В ZIP ровно 15 файлов: четыре бинарных компонента, семь font assets и четыре
файла документации/метаданных. Шрифтовая часть содержит четыре TTF, две лицензии
OFL и provenance JSON. Лишних членов нет; размеры и хеши совпадают с контрактом.
Полный список: [portable-inventory.json](studio-3187-20261220-35d-portable-result/portable-inventory.json).

Нативные записи относятся к двум процессам распакованного EXE: Home PID `3632`,
HWND `10158602`; document PID `5844`, HWND `5570672`. Process handle, HWND owner,
`QueryFullProcessImageNameW`, рабочая папка и SHA-256 image привязаны к той же
свежей распаковке. Оба процесса завершились с кодом 0. Проверены 22 UIA команды;
transient snapshot retries — 0. Масштаб текста изменён со 100% на 125% явным
сохранением, следующий процесс стартовал уже при 125%. Профиль находится вне
bundle; после двух запусков инвентарь пятнадцати файлов не изменился.

## Независимый просмотр трёх исходных кадров

Каждый PNG открыт отдельно и сопоставлен с receipt, PID/HWND и номером команды.
Геометрия всех трёх — 880×520, системный DPI 96, масштаб текста 125%. Reader
также проверил same-paint GDI-измерения кириллицы и размеры элементов.

| Кадр | Наблюдение |
|---|---|
| [home_125.png](studio-3187-20261220-35d-portable-result/home_125.png) | Заголовок, описание и все семь действий читаемы; длинная подпись распознавания помещается. |
| [studio_125.png](studio-3187-20261220-35d-portable-result/studio_125.png) | Сохраняются документ `fixture`, десять нот, временная шкала, клавиатура и transport. Вторичная строка метаданных имеет явное многоточие. |
| [source_125.png](studio-3187-20261220-35d-portable-result/source_125.png) | Первая C4 из десяти, дорожка, время, сила 96, длина 480 тиков и темп читаемы; таблица, детали и нижние действия разделены. |

Блокирующих перекрытий и обрезки существенного текста не обнаружено.
Точные хеши и наблюдения: [visual-review.json](studio-3187-20261220-35d-portable-result/visual-review.json).

## Полный job и повторение упаковщика

GitHub API подтверждает SUCCESS всех 48 steps Windows job. В decoded job log
есть `M1_WINDOW_PASS` с 295 client-кадрами, 13 HUD-кадрами и 159 clean exits.
Это результат Windows job; локальная проверка не выдаётся за повторное выполнение
всего GUI. [main-gates.json](studio-3187-20261220-35d-portable-result/main-gates.json)
сохраняет статусы, [windows-main.log.gz](studio-3187-20261220-35d-portable-result/windows-main.log.gz)
— decoded UTF-8 log, происхождение указано в
[job-log-origin.json](studio-3187-20261220-35d-portable-result/job-log-origin.json).

Закреплённый `package_portable.py` заново успешно выполнил все 38 своих
reader-функций. Бинарники, банк, исходные данные, receipt и companion взяты
из фактического артефакта. Итоговый `build.json` имеет те же значения.

Два технических обстоятельства отражены отдельно:

1. GitHub artifact ZIP не содержит записей пустых директорий. Его связанный
   `window/draft-profile/check.json` объявляет `parent_before={}` и
   `parent_after={}`. Только во временной копии доказательств восстановлены
   `window/draft-profile/parents/before` и `…/after`. Файлы и инвентари не изменялись;
   оригинал остался нетронутым.
   [empty-directory-restoration.json](studio-3187-20261220-35d-portable-result/empty-directory-restoration.json)
   фиксирует основание и хеш receipt.
2. 13 из 15 повторно упакованных членов совпадают побайтово. В `build.json`
   отличается только порядок ключей объекта `selection_tracks.projects`;
   значения, массивы и остальные структуры идентичны. Оба файла точно соответствуют
   одному compact JSON serializer с завершающим LF. В `SHA256SUMS.txt` отличается
   только производная строка `build.json`. Повторный ZIP не публиковался как
   исходный и не объявляется побайтово воспроизводимым.

Полный результат: [package-reconstruction.json](studio-3187-20261220-35d-portable-result/package-reconstruction.json).

## Сохранённые доказательства и границы результата

[native-evidence.zip](studio-3187-20261220-35d-portable-result/native-evidence.zip)
содержит 20 исходных entries без изменения байтов: Portable receipt, UIA transcript,
layout/GDI JSON, три PNG, профиль масштаба, синтетический MIDI, native logs и
основные привязки сборки. ZIP — 292 491 байт,
SHA-256 `351c5901956a1caa4d3e3798a50eb69b68679911c1d15b3adf305943600aaa55`.
[native-inventory.json](studio-3187-20261220-35d-portable-result/native-inventory.json)
и [manifest.json](studio-3187-20261220-35d-portable-result/manifest.json) фиксируют хеши.
Большие PE, банк, шрифты и исходный artifact ZIP повторно в Git не включаются;
для полного повторения упаковщика нужен оригинальный артефакт.

Это приёмка неподписанной внутренней сборки и контролируемого Portable-маршрута.
Используются `--ci`, изолированный профиль и синтетические десять нот. Физические
аудиоустройства, мониторный DPI, чистая установка Windows, пользовательский
плейлист, музыкальная пригодность и производственный выпуск не приняты.
`production_acceptance=false`, `release_accepted=false` и
`dettato_real_model_accepted=false` сохранены.
