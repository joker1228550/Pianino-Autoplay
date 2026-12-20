# Две независимые чистые Windows-сборки — блок §15.3

Дата: 20 декабря 2026 года. **Фактическое сравнение двух независимых чистых
Windows-сборок на commit `7b939feec57de2375fcf53621c532b9efb36623f` — PASS.**
Четыре неподписанных EXE и 25 ресурсов совпали побайтно при одинаковом
проверяемом окружении; исключения и нормализация не применялись. Это результат
узкого блока воспроизводимости сборки, а не приёмка всего выпуска.

## Основание и граница

`RUST_MIGRATION_3.18.7_RU.md`, §15.3 требует:

> Две независимые чистые сборки с одинаковым окружением. Сравнить неподписанные
> исполняемые файлы, ресурсы и состав. Отдельно учитывать документированные
> внешние подписи и метки времени. Любое необъяснённое отличие расследовать
> до выпуска.

Это отдельная часть §15.3. Последующие требования того же раздела — упаковка
уже проверенных файлов без повторной компиляции, сверка общих путей Full/Update,
чтение до и после публикации, решение владельца — данным workflow не закрываются.
Проверка не запускает приложение, UI, модели распознавания, обработку большого
корпуса или физические устройства; не создаёт релизную подпись и не публикует
кандидат. `full_release_accepted`, `publisher_signature_verified`,
`portable_packaged`, `full_update_compared` и `published` остаются `false`.

## Реализация

Новый `.github/workflows/pianino-clean-build.yml` запускается через
`workflow_dispatch` либо намеренное создание/обновление проверочной ветки
`verification/clean-build-*` на выбранном точном commit. Второй путь нужен
клиентам GitHub API, у которых доступно создание refs, но нет
`workflow_dispatch`. Это узкий opt-in trigger: обычные pushes в `main` или
`implementation/neon-studio-20261207`, изменения HUD и pull requests его
не запускают. Содержимое каждой replica закреплено на immutable `github.sha`,
а не на подвижном имени ветки.
Matrix `a`/`b` создаёт две отдельные свежие Windows Server 2022 VM. Каждая
checkout-операция закреплена на `github.sha`; actions закреплены полными commit
SHA. Кэши Cargo/target не восстанавливаются. Коллектор отказывает при уже
существующем `rust/target`, каталоге восстановления или каталоге результата.

Команда сборки дословно совпадает с основным
`.github/workflows/pianino-rust3187-reference.yml`:

```text
cargo build --frozen --release --bin pianino-probe --bin pianino-neon --bin pianino-recognize --bin pianino-profile
```

Рабочая директория — `rust`. Используются текущий `[profile.release]`,
зафиксированный `rust/rust-toolchain.toml` с Rust 1.88.0 и существующий
`Cargo.lock`. После подтверждённого расхождения linker metadata добавлена
общая tracked `rust/.cargo/config.toml`: для `x86_64-pc-windows-msvc` она
передаёт `-C link-arg=/Brepro`. Её получает и основная release-команда из
рабочего каталога `rust`, и оба чистых запуска. Это исправление общего пути
линковки, а не особый флаг проверочного workflow. Файл входит в Git/SHA-256
closure; коллектор допускает только его точные reviewed bytes. Остальные
ambient Cargo configs, `RUSTFLAGS`, remap путей и `SOURCE_DATE_EPOCH` остаются
запрещены. Собранные EXE после линковки не изменяются.

`.github/scripts/rust_clean_build.py` выполняет следующие действия:

- Проверяет точный commit, полный Git tree ID и отсутствие изменений tracked
  файлов. Отдельно сверяет действительные байты исходников Rust, vendored
  зависимостей, связанного кода `Release3187Upgrade/Current`, контрактов и
  workflow со значениями Git blobs; сохраняет их SHA-256 и размеры.
- Проверяет Rust/Cargo 1.88.0, Windows x64 MSVC, runner image/version, системную
  версию, Python, рабочие пути и влияющие на сборку переменные окружения.
  Реальные пользовательская/системная Windows locale читаются через
  `GetUserDefaultLocaleName`/`GetSystemDefaultLocaleName`, ANSI/OEM code pages —
  через `GetACP`/`GetOEMCP`; значения имеют ограниченный размер и строгие типы.
  `LANG`, `LC_ALL`, индивидуальные `LC_*` и `TZ` входят в тот же before/after
  снимок. Любое различие locale/code pages или этих переменных между VM
  исключает успешное сравнение даже при одинаковых EXE.
  Сохраняет хэши реальных инструментов Rust и целевых библиотек, доступных x64
  инструментов MSVC и библиотек/инструментов установленных Windows SDK.
  Состав сравнивается повторно после сборки. Это инвентаризация доступного
  окружения; она не выдаётся за трассировку выбора каждого файла линкером.
  Для каждой версии Windows SDK отдельно фиксируется наличие UM/UCRT/tools.
  Старый отдельно установленный UCRT учитывается полностью, но не выдаётся
  за полный SDK; требуется хотя бы одна версия с обоими x64 UM/UCRT.
  Reader связывает каждую отметку наличия с реальными записями инвентаризации.
- Отказывает при непредусмотренных compiler/linker flags, wrappers, профилях,
  путях target, переменных PN/PIANINO и ambient `.cargo/config{.toml}`. Текущий
  lockfile должен содержать только workspace/vendored зависимости. Добавление
  внешнего registry/git dependency требует отдельного пересмотра условий.
- Восстанавливает штатные закреплённые ресурсы через существующий
  `Release3187/native.py prepare`; этот вызов не запускает старый EXE.
  Проверяет дерево исходников 3.18.7, сжатый piano bank, разжатый bank, точные
  fonts и loader. Установка loader использует существующий
  `rust/baseline/tools/webview2_loader.py`.
- Сохраняет реальные `pianino-neon.exe`, `pianino-profile.exe`,
  `pianino-probe.exe`, `pianino-recognize.exe`; последние два — диагностические
  продукты той же команды, их наличие здесь не меняет состав Portable.
  Также сохраняются bank, loader, fonts, исходные тексты лицензий и upstream
  provenance. Проверяются PE32+ x64, границы секций и отсутствие PE certificate
  table у четырёх собственных EXE. Внешний loader проверяется по существующему
  byte pin; проверки доверия подписи издателя данный блок не заявляет.
- Сохраняет stdout/stderr трёх реальных команд и `collection.json` с их
  аргументами, cwd, exit code и составом. Изменение исходников или окружения
  во время сборки запрещает завершение коллекции.

Независимый Linux job скачивает оба набора результатов и запускает
`.github/scripts/rust_clean_build_receipt.py` из того же commit. Reader заново
читает реальные сохранённые файлы; не принимает заявленный hash без чтения.
Он сверяет исходники со своим checkout, resource pins, состав, фактические
байты, условия чистой сборки, два разных SMBIOS UUID и runner identity, один workflow
run/attempt, одинаковое окружение и ровно штатные команды с exit code 0.

Состав файлов и каталогов точный. Дополнительный/пропавший файл, неожиданный
пустой каталог, symlink/reparse, duplicate JSON key, неверные размеры,
неподдерживаемая PE структура и подписанный собственный EXE приводят к отказу.
Ограничены размеры отдельных файлов, JSON, журналов и всего раскрытого набора.

## Что означает сравнение

Успех возможен только при одинаковых исходных байтах всех четырёх EXE и всех
ресурсов, одинаковом составе и равном проверяемом окружении. Журналы команд
проверяются по фактическим байтам каждого запуска и сохраняются; их текст с
разным elapsed time не является частью сравнения файлов продукта.

`comparison.json` сохраняет оба набора исходных SHA-256/размеров, PE headers и
секции. При различии сохраняются имена файлов, оба хэша, разница длины,
количество различных байтов общей части, первые 64 различающихся смещения и
отдельные PE-поля/секции. Список различающихся полей окружения ограничен; полный
состав каждой среды остаётся в соответствующем `collection.json`.

Поле `normalization_applied` всегда `false`; список разрешённых исключений
подписей/меток времени пуст. Даже единственное различие `TimeDateStamp` сейчас
даёт nonzero exit и `comparison_passed=false`. Диагностическая классификация
не превращает отличие в PASS. Если реальный запуск выявит такое отличие,
оно должно быть расследовано и документировано отдельно. Исключение не
добавляется автоматически.

Артефакты `pianino-clean-build-a-<run>-<attempt>` и `...-b-...` сохраняются на
14 дней с реальными файлами и журналами. `pianino-clean-comparison-<run>-<attempt>`
содержит независимый вывод. Исходники/код приложения и другие gates этим
изменением не меняются. Потребление локального диска при разработке — только
скрипты и небольшие синтетические fixtures; Windows сборки выполняются в двух
отдельных VM GitHub Actions.

## Ограниченная проверка reader

```text
python -B .github/scripts/test_rust_clean_build_receipt.py -v
```

Проверен 31 тест (PASS): положительная пара маленьких синтетических PE,
изменение code byte и timestamp с пересчитанными receipt hashes, overlay,
старый receipt hash, разное окружение и toolchain bytes, неверный compiler,
неполная SDK inventory, одна машина для двух replicas, изменённый source/run,
аргументы и exit code команды, cache/dirty/target и scope laundering,
замена обоих ресурсов, дополнительный/удалённый файл и пустой каталог,
duplicate/nonfinite JSON, symlink, подписанный PE, секция за границами файла,
traversal, oversized manifest, неверная identity исходных assets и изменённый
raw build log. Проверка разных окружений дополнена Windows locale/code pages,
`LANG`/`LC_ALL`/`TZ`; отдельные случаи отвергают отсутствующий locale snapshot,
слишком длинное/пустое имя, boolean вместо code page и выход за границу UINT16.
Положительная пара также содержит старую UCRT-only версию рядом с полным SDK;
отказ проверяет фиктивную отметку UM и пропущенную версию в component catalog.
Проверены Python AST и структура YAML: только `workflow_dispatch` и push на
единственный шаблон `verification/clean-build-*`,
две replicas, отсутствие cache actions. Ни один из этих локальных тестов
не запускает Rust build или реальные модели.

## Первый нативный запуск: обнаружение частичного SDK

Run `50656199509`, commit `89fa249e150bc1b177371ae2a50ad8de49219ef5`,
tree `d7fe34e03c0828eb3a85c62d6fcbd2290a70c6a3`.
Обе Windows VM (`156308550406`, `156308550612`) остановились до компиляции:
на hosted image установлен UCRT-only каталог `10.0.10240.0`, у которого нет
`um/x64`. Первоначальный коллектор ошибочно требовал обе секции у любой
обнаруженной версии. Оба `failure.json` сохранены штатными artifact steps.
Независимый job `156308885686` выполнил все 27 прежних reader tests и правильно
отказал из-за отсутствия законченных `collection.json`; PASS не был выставлен.

Исправление учитывает каждый реально установленный компонент отдельно и
сохраняет явный каталог наличия. Он проверяется reader, входит в равенство
между VM и before/after. Требование полного доступного SDK, хэшей всех найденных
библиотек, точной команды и равенства исходных EXE не ослаблено. Результат
повторного нативного запуска пока не заявлен.

## Второй нативный запуск: точное расхождение линковки

Run `50656718208`, commit `e51a5ec9125914eb0b29c5be02167514e47c01ce`,
tree `a91ebe1f6413415366b410db6dceb2156213a117`.
Обе Windows сборки успешны (`156310168380`, `156310167981`), независимый reader
`156311828206` правильно оставил `comparison_passed=false`. Окружение совпало:
829 source files, 60 файлов Rust toolchain, 3367 MSVC/SDK files, Windows locales
`en-US`, ACP 1252, OEMCP 437. Состав и все 25 ресурсов также совпали.
Каждая сборка сохранила 49 506 050 байт payload.

По настоящим ZIP artifacts и всем действительным байтам четырёх EXE установлено:

| EXE | Отличающиеся байты | Изменённая секция | Необъяснённые смещения |
| --- | ---: | --- | ---: |
| `pianino-neon.exe` | 24 | `.rdata` | 0 |
| `pianino-profile.exe` | 19 | `.rdata` | 0 |
| `pianino-probe.exe` | 20 | `.rdata` | 0 |
| `pianino-recognize.exe` | 20 | `.rdata` | 0 |

Все 83 различия находятся в COFF TimeDateStamp, TimeDateStamp трёх
IMAGE_DEBUG_DIRECTORY records и RSDS CodeView GUID. `.text` и остальные
секции кроме `.rdata` идентичны; длины и PDB basenames совпадают. Это
классификация исходного FAIL, не разрешение игнорировать перечисленные байты.
Оригинальные `comparison-e51a5ec9.json`, обе `collection-e51a5ec9-*.json`
и `pe-diagnosis-e51a5ec9.json` сохранены под `* -text`.
`replay_pe_diagnosis.py` повторяет разбор из двух исходных artifact ZIP,
проверяя их точные SHA-256/размеры и связывая все EXE с исходным comparison.
Общий `pe_details`/`diagnose_pe_difference` в reader выполняет этот разбор,
не меняя файлов и не создавая исключения для сравнения.

Общий флаг линковки выбран по первичному исходнику Rust bootstrap, где
`-Clink-arg=/Brepro` используется для детерминированных MSVC COFF данных:
https://doc.rust-lang.org/stable/nightly-rustc/src/bootstrap/core/build_steps/compile.rs.html
Сам bootstrap не включает этот режим автоматически для обычных приложений.

Дополнительно обнаружено, что обе fresh VM сохранили шаблонное имя
`runnervm4wwbs`, хотя runner identities различны. Проверка уникальности одного
COMPUTERNAME была ошибочной. Теперь до/после сборки читается SMBIOS Type 1 UUID
через `Win32_ComputerSystemProduct.UUID`; reader требует различные ненулевые
UUID и различные runner identities, а hostname оставляет диагностическим.
Первичные источники:
https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-computersystemproduct
https://docs.github.com/en/actions/concepts/runners/github-hosted-runners

Focused tests дополнены запретом ambient/config overrides, отказом для одной
VM/runner, допустимым шаблонным hostname при разных UUID и проверкой, что
diagnostic helper не превращает timestamp/code-byte difference в PASS.
Результат двух новых сборок после общего linker исправления приведён ниже.

## Третий нативный запуск: raw bytes совпали

Run `50659096152`, commit `7b939feec57de2375fcf53621c532b9efb36623f`,
tree `8973e02f80e25a42a2cdd02caa6f30b354df8dfd`.
Обе чистые Windows VM завершили точную основную release-команду успешно:
replica `a` — job `156317647016`, replica `b` — job `156317646701`.
Независимый Linux reader `156319994540` перечитал фактические artifact files,
выполнил все 31 проверку reader и получил `comparison_passed=true`,
`raw_equal=true`, `environment_equal=true`, `inventory_equal=true`.
Списки errors, различий файлов/окружения и исключений пусты.

| Неподписанный EXE | Байт в каждой сборке | Один и тот же SHA-256 обеих сборок |
| --- | ---: | --- |
| `pianino-neon.exe` | 11 043 328 | `263e4f7d56a17b83823b23f9c4a6f1d2958cba6957f7f2f3ca04ea58df7c82a1` |
| `pianino-profile.exe` | 5 980 160 | `7821fd73fcaad822ed607f1a38b9ba505484eb208b76058d8c4eab130a5405c2` |
| `pianino-probe.exe` | 401 920 | `9e6636de2f855f9b426dabf95f1dba16c434f0741b57b3ce9e5b39ac7f67582a` |
| `pianino-recognize.exe` | 2 377 728 | `b601109a919fee23785e6dde6e2cd2c6941ba15ba0c566b1096b658967430756` |

Все 29 файлов продукта — четыре EXE и 25 ресурсов — совпали; каждая replica
содержит 49 518 850 байт этих файлов. Шесть настоящих command logs каждого
запуска проверены отдельно по своим сохранённым байтам; их elapsed-time текст
не является продуктом и не входит в заявление о побайтном равенстве.

Независимость VM подтверждена двумя разными SMBIOS UUID:
`16f162d409fa489eb63d32e7b70e9026` и `7be766b28a1244c994ca0d92e902d8bf`,
а также runner identities `GitHub Actions 1000003674` и
`GitHub Actions 1000003671`. Совпавший шаблонный hostname `runnervm4wwbs`
остался диагностическим полем. До/после каждой сборки machine identity,
исходники и инвентаризация окружения оставались неизменными.

Исходный `comparison-7b939fee.json` сохранён без преобразования: 46 280 байт,
SHA-256 `2c3620a04587de471883209a8bd1b94f3d214a3a2dae3e54333f7ee7cd8da49a`.
Малый comparison artifact `17379461932` имеет 5 975 байт и SHA-256
`ded3d3ca610cfa6e5ee9dcc4cc83f8546eeaf95f5cbfc1fa2cf5662cba392753`;
его фактические ZIP bytes скачаны и сверены локально. `result-7b939fee.json`
сохраняет job results, исходные timestamped log excerpts, artifact metadata,
хэши и точный scope. Полные бинарные artifacts повторно не скачивались:
действительное независимое чтение всех их файлов выполнил Linux job.

Первоначальный `e51a5ec9` FAIL остаётся неизменным доказательством обнаруженного
недетерминизма. Новый PASS получен изменением общего MSVC release build;
timestamp/GUID bytes не вырезались и не переписывались. Для этого запуска
по-прежнему `normalization_applied=false`, `full_release_accepted=false`,
`portable_packaged=false`, `published=false`, `ui_executed=false`,
`inference_executed=false`, `physical_devices_tested=false` и
`publisher_signature_verified=false`.
