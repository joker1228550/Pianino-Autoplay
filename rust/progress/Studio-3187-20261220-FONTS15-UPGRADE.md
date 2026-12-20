# Pianino Studio 3.18.7 · фактический переход на fonts15

Дата: 20 декабря 2026. Исходник helpers/readers:
`69d6383245a256201604f4cf366a566170e8d400`.

**Setup N16 → fonts15-17 → N16, Full/Update candidate и последовательный
deployment завершились SUCCESS.** Это фактические прогоны новых helpers
с прежними закреплёнными приложениями N16 и `8e0a05c`/17. Новый Studio из
исходника `69d6383` в эти пакеты не подставлялся.

## Прогоны и источники результатов

| Проверка | Run | Jobs | Результат |
| --- | --- | --- | --- |
| Setup и retained launcher | [50615684339](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684339) | Windows `156181825781`, Linux readback `156182296032` | SUCCESS |
| Full/Update candidate | [50615684290](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684290) | contract `156181825560`, Windows `156181897785`, delivery `156182538023` | SUCCESS |
| Последовательные обновления и откат | [50615684291](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684291) | Windows `156181825484`, Linux readback `156182276103` | SUCCESS |

Все три exact-source run/attempt 1 и статусы jobs подтверждены непосредственно
API. Сохранены также фактические JSON из Linux job logs:
[API provenance](studio-3187-20261220-fonts15-upgrade/api-provenance.json),
[Setup](studio-3187-20261220-fonts15-upgrade/linux-reader-results.json),
[Candidate](studio-3187-20261220-fonts15-upgrade/candidate-reader-result.json),
[Deployment](studio-3187-20261220-fonts15-upgrade/deployment-reader-results.json).

## Setup: точные пакеты и сохранность профиля

Исходный artifact `17361922633`,
`pianino-rust-setup-proof-50615684339-1`, скачан один раз и проверен целиком:
**122 738 610 байт**, SHA256
`fd8b5b815972b64df2447309402774f22fee9f6c69380a7a450654d03fdbb06f`.

| Слот | Приложение | Схема | Portable SHA256 | Inventory SHA256 |
| --- | --- | --- | --- | --- |
| A, sequence 16 | `b256717b56b2148da06ae710f828b6b07e898fd0` | 8 файлов, PNFILES2 | `9b2afe5edcd9646883badfbb3876ed52fe16cdc0f8943824b96fe46123d0fe8f` | `1bb970b805cc291e51923f90e3fa5910f6b33f583746ac808e0c610b8b6bf489` |
| B, sequence 17 | `8e0a05c98b56e9a619f29ed9d7d14486ffe1bd33` | 15 файлов, PNFILES3 | `c0b0b7853c541b1977c119bea8731684c376ba79eed0dd4f3c89a66f0ed471da` | `2e69a20620649ab0b52ea761a5d40190b8837573ef50b35950d1a4a3eed20e13` |

Размеры Portable A/B — 27 891 458 / 28 583 714 байт. Строгий независимый
разбор подтвердил обе схемы, внутренние sums, source commits и исходные
PNUP4 signatures. Порядок A/B и sequence 16/17 сохранён. Временный тестовый
anchor: `473a6f5fddadccca77d7e7b5407bfb178ef27852513226361e002425f09b650b`.
Подпись издателя или производственный канал не заявляются.

Из точного ZIP выборочно прочитаны и сохранены **9 файлов профиля × 8 стадий**:
`initial`, `first-A`, `launcher-A`, `update-B`, `rollback-A`, `interrupted-A`,
`retry-A`, `final`. Все **72 сравнения полных байтов** совпали с fixture,
построенной из точных исходников `69d6383`; лишних, потерянных или
переименованных профильных путей нет.

Сохранённый разбор PNREVIEW1 имеет 948 байт и SHA256
`635688bbe0997df1b7aed6dac8e45129f070524053ec626a85a74526272874f1`.
Режим обновлений Off остался точными девятью байтами `504e55505245463102`,
SHA256 `37a536d185b4b501f369ea8cd923384dfbff2b9b64b6da564a0915cd0d9d46fa`.
Проверены также shortcuts, одна библиотечная партия и её индекс, настройки
воспроизведения и timing, два непрозрачных файла владельца.

Локальная сверка отдельно проверила два пассивных owner trace:
`PEER_CLOSED → EXIT 0/0 с inactive/cleared/unchanged → NO_APPLY`.
В них нет owner commands; очередь initial Status не объявляется
подтверждением подключения Studio. `owner_client_attached_claimed=false`
и `full_owner_handoff=false` сохранены.

[profile-readback.json](studio-3187-20261220-fonts15-upgrade/profile-readback.json)
содержит все 72 результата, exact package bindings и passive trace identities.
Полный Linux CI reader сообщил 72 native tests, 78 отрицательных controls,
6 запусков Studio, 11 helper commands, 3 PNREADY frames, 20 durable snapshots
и 8 PNG. Этот полный reader локально повторно не запускался; локальная
проверка ограничена пакетами, исходными подписями, профилями и двумя traces.

## Candidate и deployment

Фактический Candidate delivery result связывает previous N16 и candidate
`8e0a05c`/17. В нём 82 native commands, 13 trials, 21 наблюдение, 3 кадра,
37 состояний, 17 staged-file mutations, **16 отказов file lease и 2 отказа
directory lease**. Его собственная fixture содержит пять защищённых файлов
и девять profile inventories; она не смешивается с девятифайловой Setup fixture.

Deployment проверил три реальные версии **M15 → N16 → fonts15-17**,
два последовательных обновления, откат с сохранением high-water, 9 запусков,
20 commands и 40 durable snapshots. Фактические схемы — 8/8/15; подтверждены
**31 удержанный payload file, 7 font assets и 4 проверки состава версий**,
а также 10 profile snapshots. Предшественник M15 имеет commit
`b064b10de240f94a02f046616e20f8f5d6cb39c4`.

Для Candidate и Deployment здесь проверены API и фактические независимые
результаты из Linux job logs; их полные артефакты локально не скачивались.
Точные source pins из коммита сохранены в
[source-pins.json](studio-3187-20261220-fonts15-upgrade/source-pins.json).

## Download/Resume: сохранённый отказ и следующий fixture

Два других прогона того же `69d6383` завершились **FAILURE**:
[Download 50615684317](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684317),
Windows job `156181825721`, и
[Resume 50615684452](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684452),
job `156181825964`. Оба остановились в step 5 до компиляции helper:
`ValueError: setup claim passive_owner_traces type differs`.
Новый строгий Setup reader получил прежние закреплённые receipts C/D и D/E,
в которых этой новой claim нет. Это не успех транспорта; WinHTTP и native
установка в данных двух прогонах не выполнялись.

Подготовлен следующий отдельный блок: оба readers закрепляют проверенный
Setup artifact `17361922633`, exact receipt **208 199 байт** с SHA256
`b8ac4ce14d68ef5e500d25c7184f19cf12060e0eee8ad4485b7dc61a7c3d3082` и его
исходные подписи. Строгие claims сохранены; отсутствие claim не заменяется
значением false. Пакеты не переподписывались и не переставлялись.

Download теперь явно выбирает **B, fonts15** для HTTP body, envelope,
отображённого плана, PNREADY, durable state и установленного payload.
Resume уже использовал B; A остаётся его контрольным другим signed input.
Один исходный Setup artifact достаточен для обоих маршрутов.

Локальные controls: **Download 41, Resume 22 — PASS**. Они включают отказ
при target A, отсутствии target, legacy schema вместо fonts15 и чужом A body
той же длины. Оба реальных `prepare()` повторно прочитали те же packages и
исходные signatures, завершились PASS и сохранили sequence 16/17:
[fixture-prepare-readback.json](studio-3187-20261220-fonts15-upgrade/fixture-prepare-readback.json).
**Новый native Download/Resume с этим B fixture ещё PENDING.**

## Пределы и удержанные файлы

Область подтверждения — установка/обновление/откат точных 8/15 payloads и
описанная сохранность fixture. Новый active owner handoff, новая Studio из
`69d6383`, исправленный маршрут Return/HUD, физический ввод/звук, пользовательский
корпус и полная приёмка продукта этим отчётом не закрываются.
`production_installer=false`, `publisher_trust=false` и `release_accepted=false`
сохранены в фактических результатах.

Компактное доказательство:
`studio-3187-20261220-fonts15-upgrade/` — исходный Setup receipt, pins и public
signatures, 72 профильных файла, два owner trace и связанные command logs,
API metadata, CI job logs и независимые итоги. Каталог содержит 101 файл,
около 418 КБ; [manifest.json](studio-3187-20261220-fonts15-upgrade/manifest.json)
фиксирует их размеры и SHA256. ZIP, EXE и полное исходное дерево не включены.
