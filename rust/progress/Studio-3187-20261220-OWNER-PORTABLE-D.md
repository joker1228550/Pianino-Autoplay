# Pianino Studio 3.18.7 · настоящий Portable D и пара C/D

Дата: 20 декабря 2026. Ветка: `implementation/neon-studio-20261207`.

**Portable D из успешного основного Windows-прогона `82674441` проверен.
Два различных настоящих пакета C/D закреплены для отдельных owner gates.**
Проверка выполнена reader из точного commit приложения; текущие незавершённые
изменения рабочего дерева для неё не использовались.

## Точная привязка D

| Поле | Значение |
| --- | --- |
| Исходник приложения | `82674441acbc4ceac19db8bbeb1580fbdc2585e6` |
| Native workflow | [run 50627975007](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50627975007), attempt 1, SUCCESS |
| Windows job | [156220104497](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50627975007/job/156220104497), `verify`, SUCCESS |
| Artifact | `windows-piano-proof-50627975007-1`, ID `17367453378` |
| Размер artifact | 72 674 377 байт |
| SHA-256 artifact | `78d3a4733aa4e0fbdd32a3c828d500aaae95c8fa63a5768e18229984846e1ee8` |
| Фиксированный член artifact | `Pianino_Studio_3.18.7_Rust_Portable.zip` |
| Размер Portable | 28 619 867 байт |
| SHA-256 Portable | `b0c6781df043dc6e7ac6a7a8641b73aca6ea83aedbed0815ea47e011ab2cce4a` |
| SHA-256 приложения | `7862288e1c59d2271ba32ec0704255bb5ee326c397965f3b4342b37c5769dc5a` |
| Схема / inventory header | `pianino-rust-portable-15-v1` / `PNFILES3` |
| SHA-256 inventory | `867f57bf68c8aeb4569afda0c55b97c448a9b4eef1e70aafb542b7a007d184a3` |

Свежие API exact attempt, jobs и artifacts подтвердили завершённый успешный
прогон, исходник и единственный ожидаемый artifact. Его фактические размер и
SHA-256 совпали с API. Из 2 134 членов выборочно извлечены только Portable,
post-ZIP proof и короткие журналы: 16 файлов, 28 992 902 байта.
Исходные ответы сохранены в
[api-run.json](studio-3187-20261220-owner-portable-d/api-run.json),
[api-jobs.json](studio-3187-20261220-owner-portable-d/api-jobs.json) и
[api-artifacts.json](studio-3187-20261220-owner-portable-d/api-artifacts.json).

## Независимая проверка фактического ZIP

682 source bindings post-ZIP proof, общим размером 9 835 223 байта, сверены с
точными Git-объектами `82674441` по списку, размеру и SHA-256. Из этих объектов
создан отдельный source checkpoint. Его `portable_zip_receipt.py` прочитал
фактический пакет и Windows proof; PE локально не запускался.

| Проверка | Результат |
| --- | --- |
| Strict Portable inventory | Ровно 15 файлов, PNFILES3, все 7 закреплённых font assets и member checksums |
| Build/source binding | Точный commit D, приложение, companion, loader, bank и inventory |
| Self-test exact reader | 16 отрицательных случаев отвергнуты |
| Искажения фактического native proof | 9 отрицательных контролей отвергнуты |
| Сравнение с Windows readback | Полное равенство JSON |
| Нативные процессы из распакованного ZIP | 2 различных процесса; оба завершились с кодом 0 |
| UIA-команды | 22, transient snapshot reads: 0 |
| Кадры | 3, 880×520, 96 DPI, масштаб текста приложения 125% |
| Дополнительные зависимости | Не копировались; inventory до запуска и после выхода совпадает |
| Профиль и настройки | Профиль вне bundle; масштаб сохранён явной командой Settings |

Сохранены [exact-reader-result.json](studio-3187-20261220-owner-portable-d/exact-reader-result.json),
[exact-self-test-result.json](studio-3187-20261220-owner-portable-d/exact-self-test-result.json)
и [source-binding.json](studio-3187-20261220-owner-portable-d/source-binding.json).

Все три PNG просмотрены. На Home читаются русские подписи и разделены основные
действия. В Studio видны десятинотная fixture, транспорт, HUD и клавиатура;
второстепенная строка формата сокращена многоточием. В Source видны список нот,
свойства и нижние действия. Блокирующего перекрытия основных кнопок в этих кадрах
не обнаружено. Точные изображения, хеши и границы просмотра перечислены в
[visual-inspection.json](studio-3187-20261220-owner-portable-d/visual-inspection.json).

## Настоящие входы owner gates

После проверок создан
[`rust_owner_return_inputs.json`](../../Release3187Package/rust_owner_return_inputs.json).

| Slot | Настоящий пакет | Commit | Run / attempt | Internal-test sequence |
| --- | --- | --- | --- | ---: |
| A | Проверенный C | `69d6383245a256201604f4cf366a566170e8d400` | `50615684351` / 1 | 18 |
| B | Проверенный D | `82674441acbc4ceac19db8bbeb1580fbdc2585e6` | `50627975007` / 1 | 19 |

Для A сохранён SHA-256
`28d7c93d88e0cbb1467ac9c25ed89666dbf848dadf08013bd6564d35c584a474`.
Оба фактических ZIP повторно прошли `inputs()` prepared-return reader с новым
файлом pins. Проверены различные commits, run IDs и digests, возрастающая
sequence и точный inventory каждого пакета. Приложения не пересобирались и
исходные идентичности пакетов не менялись. SHA-256 файла pins:
`8d15efbbffe9e59dacf847646496fab87fd58afed94eaec82b4f2c998d1871be`.
Подробности — [pin-generation.json](studio-3187-20261220-owner-portable-d/pin-generation.json).

## Границы и хранение

Это проверка входного Portable и создание настоящих pins. Prepared return,
ordinary dirty-close Cancel, применение D и rollback C должны пройти отдельные
Windows gates. `production_acceptance=false`; физические устройства, звук,
игра, чистая установка Windows, другие DPI и пользовательский плейлист здесь
не принимались.

Компактный каталог содержит 27 файлов общим размером 426 377 байт, не считая
[manifest.json](studio-3187-20261220-owner-portable-d/manifest.json). ZIP, EXE,
bank и полный source checkpoint в репозитории не дублируются. Для повторного
полного reader нужны указанный artifact и exact source commit. Результат и
точная команда сохранены в [result.json](studio-3187-20261220-owner-portable-d/result.json).
