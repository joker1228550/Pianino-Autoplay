# Personal music Full v2 — контракт реализации

Статус: реализация и регрессии проверены в Linux/Windows Rust matrix исходника
`d170aa182f0221fb625c3890f0a61fe97b38227f`:
[run 50691903710](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50691903710).
[Настоящий music-only корпус](Studio-3187-20261221-PERSONAL-FULL-RESULT.md)
прошёл отдельный полный Linux цикл с сохранением 65 active + 90 inactive в
Prepared; 155 active получены только явным восстановлением в тестовом профиле.
[M0/Portable d170](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50691906373)
завершился SUCCESS, все 7 workflows этой ревизии прошли.
Публичный синтетический [Windows/Linux Full v2](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50695609886)
на исходнике проверки `5b52eba7` с тем же приложением B=`d170` — SUCCESS:
27 действий, 17 наблюдений, 26 отрицательных контролей; две разные сохранённые
записи восстановлены, отмена сохраняет профиль, повтор не даёт дублей.
Визуальная проверка **9 кадров Full при 96 DPI — PASS**: 5 Studio 960×600
и 4 Setup 924×665; управляющие подписи читаемы, перекрытий не обнаружено.
[Повторный read-only reader 50696785886](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50696785886/job/156436318798)
снова прошёл с 26 отрицательными контролями. Это не физическая проверка
разных DPI или Narrator. Первый capture FAIL run
50694515294 и границы нового результата сохранены в [общей сводке](Studio-3187-20261221-FULL-V2-INTEGRATION.md).
Этот документ сохраняет контракт формата и не закрывает личный Windows Full,
все legacy settings, Full release или физическую приёмку.

## Назначение и совместимость

V2 доставляет уже проверенный **музыкальный** комплект: активную библиотеку,
неактивную прежнюю корзину, исходные индексы, исходные MIDI и метаданные вместе с
резервными копиями. Он использует существующие `music_transfer::Manifest`,
проверку исходников, импорт библиотеки, mapping, immutable initial snapshot и
backend восстановления прежней корзины. Отдельный мигратор настроек не создаётся.

Публичный `pianino-current-bundle-v1`, `PNCURRENT1`, `PNFULL1`, `PNINITIAL1` и
producer `--prepare-current-bundle <library ZIP> <новая папка>` сохраняют прежние
байты и ограничения. Подписанный `build.json.current_bundle.schema` выбирает
строго определённый reader: несовпадение v1/v2 не исправляется предположениями.
Неподписанный selector не предоставляет доверие к исполняемым файлам.

## Файлы и поля v2

Ресурсы Full по-прежнему находятся в двух фиксированных файлах:

| Путь | Содержимое |
| --- | --- |
| `resources/current-bundle/current-bundle.json` | Canonical JSON `pianino-current-bundle-v2`, LF в конце |
| `resources/current-bundle/current.pianino.zip` | Закрытый ZIP готовой music-transfer директории целиком |

Порядок полей JSON: `schema`, `archive`, `archive_bytes`, `archive_sha256`,
`tracks`, `trash`, `optional_auto_missing`, `package_manifest_sha256`, `files`.
`archive` всегда равен `current.pianino.zip`. `files` упорядочен по ASCII-пути;
каждая запись содержит `path`, `bytes`, `sha256`. В ZIP включён исходный
`music-transfer.manifest`; его точные байты закреплены полем
`package_manifest_sha256` и обычной записью `files`.

Музыкальный пакет содержит только уже предусмотренные прежним music-only
форматом пути: `library.pianino.zip`, `music-transfer.txt`,
`legacy-preservation.v1.zip` при наличии корзины, `source/library.json`,
необязательный `source/workspace.json`, `source/original-midi/*`,
`source/metadata/*` и известные пользовательские/автоматические обложки. Новый
ZIP-профиль использует тот же список путей и размеров из
`rust/crates/neon/src/music_transfer/paths.rs`. Настройки, команды, двоичные
программы, произвольные пути и дополнительные члены запрещены.

Ограничения: внешний manifest ≤512 KiB; внешний ZIP и суммарный распакованный
объём ≤256 MiB; активных партий 1…1024; прежняя корзина 0…10000; не более 20001
члена ZIP, включая transfer manifest ≤4 MiB. Каждый член имеет собственный
существующий music-only предел. Обязательная ручная обложка не становится
необязательной; отсутствующий AUTO cache остаётся явной сохранённой ссылкой.

`tracks` означает только активные партии. `originals` и `covers` в отчётах
считаются по внутренней активной библиотеке. `metadata_files` считает
`source/metadata/*.json` и `*.json.bak`, исключая изображения. `bytes` — сумма
распакованных внешних членов, включая `music-transfer.manifest`.

## CLI и отчёты

Новый producer:

```text
pianino-profile.exe --prepare-personal-current-bundle <готовая music-transfer папка> <новая папка>
```

Вход создаётся существующим явным `--export-legacy-music` либо является уже
проверенным готовым музыкальным комплектом. Producer не пересканирует профиль и
не выбирает настройки. `--verify-current-bundle`, `--preview-current-bundle`,
`--import-current-bundle` и `--install-initial-library` сохраняют прежние аргументы.
Verifier/installer берут version и manifest pin из своего `build.json`.

`PNCURRENT2`, затем именованные строки строго в таком порядке:
`manifest_sha256`, `archive_sha256`, `tracks`, `originals`, `covers`, `trash`,
`optional_auto_missing`, `metadata_files`, `package_manifest_sha256`, `bytes`,
`published`; последняя строка `END PNCURRENT2`. Все строки заканчиваются LF.

`PNFULL2` содержит позиционные строки: SHA Portable, размер current manifest,
его SHA, размер current ZIP, его SHA, tracks, originals, covers, bytes, trash,
optional_auto_missing, metadata_files, SHA transfer manifest; затем
`END PNFULL2`. Максимальный размер selector — 1024 байта. Имена файлов и пути не
передаются selector-ом.

## Атомарная начальная установка

Начальная установка допустима только в отсутствующую
`PianinoStudio/NeonPreview/Music`. Существующая Music не объединяется и не
перезаписывается. При отсутствии Music, но наличии native seal или прежней
music-only origin в родительском профиле v2 отказывается смешивать происхождения.
Неприменимые настройки и существующие личные файлы сохраняются.

В новой приватной staging-папке общий importer создаёт библиотеку и полностью
проверяет сохранённый источник. Затем прежний receipt, mapping, initial snapshot
и `MusicTransferSource` перемещаются в `Music/MusicTransferOrigin`:

| Член `MusicTransferOrigin` | Формат |
| --- | --- |
| `music-transfer.receipt` | Прежний `PIANINO-MUSIC-WORKING-1` |
| `music-transfer.mapping` | Прежний проверяемый mapping |
| `music-transfer.initial.pnlib` | Неизменяемый снимок первоначальных активных записей |
| `MusicTransferSource/` | Полный исходный музыкальный комплект без изменения байтов |

В `Music/initial-full.v2` записывается `PNINITIAL2`, затем SHA current manifest,
SHA current ZIP, SHA transfer manifest, active, trash, SHA первоначального
`music.pnlib`, `END PNINITIAL2`, с LF после каждой строки.

Непосредственно перед публикацией повторно проверяются source/build pins,
готовая библиотека, marker, весь retained source и отсутствие конфликтующего
происхождения в целевом профиле. Один `move_new` публикует целую Music вместе с
origin; двухфазной публикации Music и отдельного sibling source нет. Полная
библиотека повторно открывается по окончательному пути. Незавершённая staging
не считается установленной и никогда не принимается повторной попыткой.
Очистка касается только известных временных файлов и пустых каталогов.

Обычный origin reader принимает либо прежнее sibling-расположение v1, либо
фиксированное embedded-расположение. Два происхождения, повреждённое одно из них,
дополнительный embedded-член или существующая native seal приводят к отказу;
fallback на другое происхождение отсутствует. Прежняя корзина открывается и
восстанавливается через существующую панель и её backend. Повторное восстановление
не создаёт дубликаты. Из retained source работает прежний обратный экспорт.

## Неактивные данные и границы приёмки

Очередь сохраняется как исходные данные; новая `queue.pnq` не создаётся и задания
не запускаются. Звук, E, голосовая клавиша и внешние устройства не включаются.
Переносимые параметры вокала, если они присутствуют во внутренней библиотеке,
проходят обычный `Binding::from_portable`: сохраняются как `needs_relink=true`,
без локального пути и без права использовать даже одноимённый аудиофайл.
Пользователь отдельно выбирает и подтверждает точный аудиофайл.

Новые регрессии охватывают exact package bytes и version separation; отказ после
пересчёта внешних hashes при повреждении метаданных/партии; закрытый ZIP и budget;
install → перенос папки → reopen → restore двух различных trash ID с одинаковыми
музыкальными bytes → повторный restore → обратный экспорт; изменение staging,
source, native origin и гонку существующей Music; отсутствие fallback; PNFULL2
и data-only copy; подтверждение PNCURRENT2; невозможность автоматического
подключения вокала. Эти регрессии прошли Linux/Windows debug и release в
[Rust matrix d170](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50691903710).
Фактические 9 команд на настоящем музыкальном пакете описаны в отдельном
[Linux music-only результате](Studio-3187-20261221-PERSONAL-FULL-RESULT.md).
Нативный публичный Windows Full v2 и независимый Linux reader прошли в
[run 50695609886](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50695609886);
визуальная проверка 9 кадров Full при 96 DPI — PASS; физическая приёмка и Narrator остаются открытыми. Первый capture FAIL не удалён из истории.

Публичная native fixture должна использовать синтетический источник: 1 active,
2 trash, 1 pending queue, metadata primary/backup и raw MIDI. Реальные личные
файлы не должны попадать в публичный artifact. Проверка этого fixture не означает
проверку личного корпуса 65 active + 90 trash. Полный перенос всех старых настроек,
отсутствующий выбранный реальный settings.json, физический звук/клавиатура/игровое
окно и публикация окончательного Full остаются отдельными открытыми условиями.
