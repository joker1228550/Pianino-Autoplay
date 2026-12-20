# Pianino 3.18.7: фактические Download и Resume пакета fonts15

Дата: 20 декабря 2026 года. Исходный commit мастера и проверок: `2de13d0edc3c20beffd75c981e30698bd74fbaa2`.

**Оба native Windows сценария и оба независимых Linux reader завершились SUCCESS.** Получен, проверен и пробно запущен исходный пакет **B / 8e0a05c / sequence 17**, содержащий ровно 15 файлов, включая 7 ресурсов шрифтов. Это проверка загрузки и продолжения получения внутреннего подписанного CI-комплекта. Публичный канал обновления, подпись издателя и полная пользовательская приёмка Studio этим результатом не объявляются.

Компактное доказательство: [каталог](studio-3187-20261220-fonts15-download-resume/), [итоговый JSON](studio-3187-20261220-fonts15-download-resume/summary.json), [manifest](studio-3187-20261220-fonts15-download-resume/manifest.json). Исходные артефакты GitHub были скачаны по одному разу и проверены целиком до выборочного чтения. В репозитории сохранены небольшие исходные receipts, журналы, снимки, API metadata, точные reader-файлы и независимые результаты; ZIP, EXE, DLL, банк и TTF не добавлены.

## Фактические запуски и происхождение

| Маршрут | Run, attempt 1 | Windows job | Linux readback job | Результат |
|---|---|---|---|---|
| Download | [50618692811](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50618692811) | [156191164632](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50618692811/job/156191164632) | [156191641975](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50618692811/job/156191641975) | SUCCESS / SUCCESS |
| Resume | [50618692816](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50618692816) | [156191164605](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50618692816/job/156191164605) | [156191569586](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50618692816/job/156191569586) | SUCCESS / SUCCESS |

API run и artifact привязаны к точному `2de13d0…`; обе пары jobs имеют `completed/success`. Сохранены полные полученные API metadata и сжатый UTF-8 текст каждого job log: [Download provenance](studio-3187-20261220-fonts15-download-resume/download/api-provenance.json), [Resume provenance](studio-3187-20261220-fonts15-download-resume/resume/api-provenance.json). Хеши исходного текста и gzip находятся в соответствующих `log-hashes.json`.

| Артефакт | ID | Размер, bytes | SHA-256 целого внешнего ZIP |
|---|---:|---:|---|
| `pianino-rust-setup-download-proof-50618692811-1` | 17363086723 | 94 503 475 | `36930eb4b7298abe274679e4a79cb3bf4b60ce6c79f405ff6bf3933e3bc4d3b0` |
| `pianino-rust-setup-resume-proof-50618692816-1` | 17363336739 | 94 513 024 | `d2925f422706f5038df635d3e2b5dae576de3394964b230d2d5bd7047391efd1` |

## Точный целевой пакет B

| Поле | Проверенное значение |
|---|---|
| Исходный commit приложения | `8e0a05c98b56e9a619f29ed9d7d14486ffe1bd33` |
| Исходный native run | `50612689036`, attempt `1` |
| Sequence | `17` |
| Portable bytes | `28 583 714` |
| Portable SHA-256 | `c0b0b7853c541b1977c119bea8731684c376ba79eed0dd4f3c89a66f0ed471da` |
| Схема | `pianino-rust-portable-15-v1` |
| Inventory | `PNFILES3`, ровно `15` файлов |
| Inventory SHA-256 | `2e69a20620649ab0b52ea761a5d40190b8837573ef50b35950d1a4a3eed20e13` |
| `Pianino_Studio.exe` SHA-256 | `b8b62ee96e9e374937e4950836766ad4e4aff90bed820ba76cb8aaa66f8843c5` |
| Ресурсы `fonts/` | `7`: четыре TTF, две лицензии OFL и provenance |

Оба исходных A/B Portable проверены строгим schema-aware контрактом. A остаётся legacy8 / sequence16 / commit `b256717b56b2148da06ae710f828b6b07e898fd0`; порядок A/B и исходные пакеты сохранены. Все **15 удержанных файлов реально установленного B** побайтно совпали с исходным ZIP B. Полный список размеров и SHA-256 каждого файла находится в [Download readback](studio-3187-20261220-fonts15-download-resume/download/independent-readback.json) и [Resume readback](studio-3187-20261220-fonts15-download-resume/resume/independent-readback.json).

Использована неизменная signing fixture успешного Setup69: run `50615684339`, commit `69d6383245a256201604f4cf366a566170e8d400`, artifact `17361922633`, размер `122 738 610`, SHA-256 `fd8b5b815972b64df2447309402774f22fee9f6c69380a7a450654d03fdbb06f`. Исходный receipt имеет `208 199` bytes и SHA-256 `b8ac4ce14d68ef5e500d25c7184f19cf12060e0eee8ad4485b7dc61a7c3d3082`. Сохранённые исходные подписи проверены относительно прежнего внутреннего ключа с anchor `473a6f5fddadccca77d7e7b5407bfb178ef27852513226361e002425f09b650b`; повторной подписи пакетов для этого readback не было. Это ключ CI, не ключ издателя.

## Native поведение и независимая проверка

| Наблюдение | Download | Resume |
|---|---:|---:|
| Native cases | 16 | 8 |
| Записанные HTTP requests | 39 | 51 |
| Фактические PNREADY frames | 1 | 1 |
| Native PNG | 2 | 2 |
| Policy tests в CI | 6 | 6 |
| Negative controls reader в CI | 41 | 22 |
| Проверенные ссылки на файлы receipt | 143 | 145 |
| Source closure, byte-equal exact commit | 70 | 70 |

Download проверяет ненастроенный обычный канал, ordinary-helper, чужой ключ, неверную подпись, oversized manifest, redirect, auth, content encoding, неверную длину, обрыв, неверный hash, Cancel, deadline, некорректный URL, просмотр плана и отдельное подтверждение. Подпись проверяется до получения архива. Для Cancel и deadline сохранены actual worker ownership и завершение; очистка owned staging подтверждена. Обычный канал не отправил запросов.

Resume проверяет обычный канал, корректный Range, перезапуск через ответ 200, неверный Range, изменённую идентичность, deadline, owned-file guard и Stop. Зафиксированы три отдельных отказа доступа к принадлежащему worker файлу: write-open, replace, delete. После обрыва сохранены `1 048 576` bytes из `28 583 714`; продолжение явно запрашивается пользователем, повторно проверяет подписанную идентичность и приводит к тому же исходному ZIP. Stop удаляет частичные данные. Проверка подписи предшествует Range.

Native Resume сохраняет историческое имя сценария `resume-E` и путь `Resumed-E-Studio`. Это только label: `slot=B`, commit, sequence, Portable SHA-256, EXE SHA-256 и 15 файлов независимо связаны с указанным выше B/8e/17. Имя не использовалось как доказательство идентичности.

| Реальная trial identity | Download | Resume |
|---|---:|---:|
| Studio PID | 5172 | 6544 |
| Helper PID | 5244 | 4804 |
| Manager PID | 5948 | 5380 |
| Manager HWND | 1376444 | 1048704 |
| Studio/helper exit code | 0 / 0 | 0 / 0 |
| Финальное active / sequence | B / 17 | B / 17 |
| `launch.pending` после завершения | отсутствует | отсутствует |

Сырые `PNSETUP-COMMAND1` и PNREADY сверены с ожидаемыми PID, package и nonce. Журналы durable state независимо разобраны на стадиях waiting, ready, finished: до фактического завершения active отсутствует; затем записана единственная инициализация B/17 и очищен pending. В trial checkpoint manager ещё жив (`manager_exit_code=null`); его выход не приписывается этим наблюдениям.

### Защищённый профиль

В каждом маршруте проверены **5 файлов × 3 этапа = 15 точных побайтовых сравнений**: `music.pnlib`, исходная `.autoplay` композиция библиотеки, `shortcuts.v1`, неизвестный приложению `opaque-new-format.json` и `original.txt`. Для каждого native case дополнительно совпали точные inventory профиля до и после. Это объём данных именно Download/Resume; проверку девяти файлов профиля, включая PNREVIEW1 и режим Off, выполнил отдельный Setup69 и этот отчёт её не присваивает.

## Просмотр четырёх исходных PNG

Все четыре исходных снимка `924×665` просмотрены отдельно через `view_image`. Основные тексты, состояние плана и кнопки читаемы; в этих кадрах не обнаружены пересечения основных элементов. Это ограниченный визуальный просмотр четырёх состояний мастера, без утверждения о других масштабах или полной UI-приёмке Studio. SHA-256 и наблюдения сохранены в [visual-review.json](studio-3187-20261220-fonts15-download-resume/visual-review.json).

| Снимок | Наблюдаемое состояние |
|---|---|
| [Download: обычный канал](studio-3187-20261220-fonts15-download-resume/download/retained/setup-download-unconfigured.png) | Канал не настроен, план запрещён, подтверждение и запуск недоступны. |
| [Download: проверенный план](studio-3187-20261220-fonts15-download-resume/download/retained/setup-download-reviewed.png) | B/8e/17 и исходный SHA-256 показаны до отдельного подтверждения. |
| [Resume: частичный файл](studio-3187-20261220-fonts15-download-resume/resume/retained/setup-resume-partial.png) | Показаны сохранённые bytes и явная команда «Продолжить»; установка не изменена. |
| [Resume: проверенный план](studio-3187-20261220-fonts15-download-resume/resume/retained/setup-resume-plan.png) | После продолжения показан тот же B/8e/17; подтверждение остаётся отдельным. |

## Способ локального readback и границы результата

Полные штатные readers фактически выполнены в Windows и Linux CI; их итоговые JSON совпали. Локально выполнена дополнительная **выборочная независимая проверка** исходных ZIP: целые SHA-256/размеры, все ссылки receipts, exact source closure, строгий контракт A/B, неизменные внутренние подписи, все 15 файлов B, профиль, HTTP transcript, workers, PNREADY/PID/nonce, durable state и PNG raster. Большие payload читались потоком или в памяти; повторной большой распаковки не было. Локальный полный CI reader и PE не запускались, новых native прогонов для readback не создавалось.

Точный код reader checkpoint находится в `source/`; все 70 source bytes дополнительно сверены с git-объектами `2de13d0…`, перечни сохранены в двух `source-closure-readback.json`. Скрипт выборочного readback можно повторить после получения двух внешних артефактов с указанными точными API digest. Имена локальных файлов должны быть `download-2de13d0.zip` и `resume-2de13d0.zip`:

```sh
python3 rust/progress/studio-3187-20261220-fonts15-download-resume/read_artifacts.py \
  --repo /path/to/Pianino-Autoplay \
  --artifacts /path/to/exact-artifact-zips
```

Исторический отказ Download/Resume на 69 сохранён в [FONTS15-UPGRADE](Studio-3187-20261220-FONTS15-UPGRADE.md): предыдущая фиксированная fixture не содержала обязательное поле `passive_owner_traces`. Здесь использован новый фактический Setup69 artifact с точными pins; отсутствие поля не объявлялось эквивалентом `false`, reader не ослаблен. Download теперь целится в B/fonts15; Resume уже использовал B. Свежие четыре успешных jobs закрывают этот конкретный pending native переход.

`production_download_channel=false`, `publisher_signature_verified=false`, `full_owner_handoff=false`, `release_accepted=false`. Пакет B построен из 8e, поэтому результат не подтверждает новые owner bridge возможности C/D, полный возврат владельцу, обновление A→B с согласованным return ticket или полную приёмку приложения. Эти сценарии имеют отдельные proofs и статусы.
