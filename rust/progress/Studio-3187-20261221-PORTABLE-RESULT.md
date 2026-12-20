# Portable · независимый readback · 21 декабря 2026

**PASS: итоговый Portable из M0 `b45877bc` проверен по фактическому артефакту;
контейнер воспроизведён побайтово без нормализации.** Это отдельный результат
коммита `b45877bc698e0f39061944a00f3ed63ff872cb31`, tree
`23a8a8bf8fa6c85ed20d89b5cd651ea64d91ddea`; прежние сборки не используются
как подтверждение этого архива.

## Точный артефакт

- [M0 run 50684020397](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50684020397), job `156395904450`: `SUCCESS`. Пройдены упаковка, реальный старт извлечённого Portable и fixed/adaptive modes.
- [Артефакт 17389659803](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50684020397/artifacts/17389659803): `windows-piano-proof-50684020397-1`, 80 101 524 байта. Общая загрузка использована совместно с recognition-аудитом, без повторного скачивания.
- ZIP артефакта: `ac1cfd6a088053c6631742a978d1cdb63bd731cd967da3c7ee8ea36b55ff746c`.
- Вложенный `Pianino_Studio_3.18.7_Rust_Portable.zip`: **29 501 915 байт**, SHA-256 **`50a4824cfd28c2026eaa3e96ff8d73e25d52d7abd6b8ea7076e284d93b201c84`**.
- Схема `pianino-rust-portable-15-v1`, inventory `PNFILES3`: `1b6f0149079b0ddf2913ffc885dc0042abdc21d7b7b7e4228079b79a36a3910f`.

Строгий reader проверил все **15 файлов**: EXE, companion, банк, loader,
README, build metadata, notices, семь файлов шрифтов/лицензий/provenance
и `SHA256SUMS.txt`. Проверены 14 внутренних checksum-строк и общий inventory
всех 15 членов. Полный список размеров и SHA-256 находится в JSON-отчёте.

## Provenance и новый bank proof

| Объект | SHA-256 |
| --- | --- |
| EXE | `9470ec1dab2f5ec746fe6db0c9bc2bfdb71cb2249238a448099e3faed489bd44` |
| Companion | `e9e744211cc20807331559c5408190ea729bcd76ff8c316dcf2e964519e2e20b` |
| Банк | `32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6` |
| `build.json` | `5083d737756b4d9c749d94f5d3b259116380e064ee8b09f74e924a4ef2916857` |

EXE, companion, loader и шрифты внутри Portable побайтово совпадают с
сохранёнными native binaries этого M0. `build.json` привязан к фактическим
`window-check.json` и `native-recognition.json`; их SHA-256 отдельно сверены.
Проверен исходный startup contract упаковщика.

`build.json.builtin_bank` в точности совпал с результатом отдельного
exact-source readback **нового M0 bank proof**: 776 source pins, 16 Sound
и два Studio наблюдения, 26 UIA-действий / 48 команд, три штатных завершения,
три кадра и два одинаковых WAV. Это proof данного M0, а не заимствование
editor-focused результата. Его receipt SHA-256:
`6fe8a4b6e978413bc0aaeb470f098287050809367a0bec89c8ce3d82def3086e`.

## Фактический запуск извлечённого ZIP

Независимый `portable_zip_receipt.py` из точного git-снимка проверил
773 source pins и вернул тот же результат, что сохранённый Windows reader.

| Проверка | Результат |
| --- | --- |
| Процессы из извлечённой папки | 2 процесса, 2 штатных завершения; фактические image paths и владельцы HWND совпали |
| Целостность | Inventory до запуска и после выхода равен ZIP; профиль находится снаружи bundle; добавленных dependency files нет |
| UIA и настройки | 22 команды, 0 transient reads; явное сохранение масштаба 125% и его восстановление после перезапуска |
| Кадры | Home, Studio, Source; каждый `880×520`, 96 DPI |
| Измерения текста | GDI из того же submitted paint: 7 / 10 / 14 действий, включая кириллицу |
| CI negative controls | Сохранены 9/9 отказов; локально эти тесты повторно не запускались |

Все три PNG лично просмотрены. В Home читаются действия и пояснение,
в Studio видны transport, HUD и навигация, в Source помещаются детали нот
и действия редактора. Значимого обрезания действий или перекрытия нет;
вторичная строка MIDI-метаданных Studio сокращена многоточием.

Receipt SHA-256:
`f33fdb10d65abc0336b2e0e31bd7ac1ea828018b7eaf4e8a9ca343c4e763aae9`.
Raw UIA transcript SHA-256:
`7aa50cdaa17e0343a1adb6906b7fba5f38064c29e650d14b57c81dc12a46b5f4`.
Хеши трёх PNG и сохранённого CI-readback приведены в JSON.

## Побайтовое воспроизведение контейнера

Функция `package_portable.py::write_portable_zip` из точного `b45877bc`
повторно получила все 15 проверенных **неизменённых** payload-файлов.
Результат совпал с исходным ZIP целиком: те же 29 501 915 байт и SHA-256
`50a4824c…201c84`; содержимое и порядок всех файлов также совпали.
Нормализация ZIP, JSON, текстов или отдельных членов не применялась.

Это проверка воспроизводимости контейнера. Полный `package_portable.py`
локально не переисполнялся: закрепление current-bundle требует настоящего
Windows companion. Этот этап успешно выполнил M0; локально его semantic
gate не подменялся заглушкой. Новые Rust-сборки и native-сценарии не запускались.

## Границы результата

Current-bundle отдельно структурно проверен и явно помечен
`public-one-song-native-proof-fixture`: одна искусственная партия,
без originals и covers. Это не личная библиотека и не приёмка personal Full.

Native-процессы выполнялись в CI-режиме на GitHub Windows runner. Результат
не подтверждает физический звук/MIDI, ручной Narrator и DPI монитора,
чистую установку Windows, акустическую задержку или stable-релиз.
Сборка остаётся без подписи; `release_accepted=false`.

Машинный протокол: [Studio-3187-20261221-PORTABLE-RESULT.json](Studio-3187-20261221-PORTABLE-RESULT.json).
