# Current bundle: Full / Update packaging

Состояние: Python producer/reader и optional Portable pin glue готовы. Локально
пройдено 39 тестов из 40; один Windows-only тест подготовлен для нового focused
gate и на Linux пропущен. Это функциональная проверка упаковки и семантического
чтения небольшого комплекта. Музыкальная приёмка и готовый выпуск не заявляются.

## Изменения

- `Release3187Package/current_delivery.py` создаёт только новую целую папку.
  Full содержит `delivery.json`, неизменённый `software.candidate.zip` и два
  файла `resources/current-bundle/{current-bundle.json,current.pianino.zip}`.
  Update содержит ровно `delivery.json` и `software.candidate.zip`.
- Существующий `rust_contract.read_candidate` проверяет программный кандидат,
  внешний SHA, source commit, роль и предыдущую сборку Update. Контракты
  PNFILES3 из 15 файлов и внешнего candidate ZIP из трёх файлов не меняются.
- Full получает expected resource pin из внутреннего `build.json.current_bundle`.
  Проверяются канонический манифест, закрытые пути, размеры, ZIP inventory и
  каждый файл. Затем запускается `--verify-current-bundle` у точных companion
  bytes из проверенного Portable, извлечённых во временную папку. Произвольный
  executable path, готовый receipt или ручное одобрение digest не принимаются.
- Semantic command имеет 60 секунд, должен завершиться с exit 0, пустым stderr
  и точным `PNCURRENT1` с `published=false`. Исходные временные входы перечитываются.
  Ненулевой exit, timeout, иной receipt и изменения входа запрещают публикацию.
- Файлы пишутся и перечитываются в отдельной временной папке. Финальная папка
  появляется через `MoveFileExW` без REPLACE либо Linux `renameat2(NOREPLACE)`.
  Существующая папка, файл или появившаяся во время записи пустая папка не
  заменяются. При ошибке записи финальная папка отсутствует. Power-loss durability
  этим тестом не доказывается.
- `package_portable.py --current-bundle <prepared-directory>` добавляет pin только
  после проверки тем же companion. Уже заданный иной pin не заменяется; source
  commit и остальные утверждения build.json сохраняются. Ресурсные файлы не
  добавляются в Portable. По умолчанию прежняя упаковка остаётся без current pin.

## Ограниченная проверка

`Release3187Package.test_current_delivery`: 14 PASS на Linux, один Windows-only
case пропущен. У controlled candidate fixtures PE-вызов заменён тестовым stub;
никакое production API для обхода worker binding не добавлено. Проверены роли,
предыдущая сборка, pin/type/bounds/canonical order, плохой ZIP, лишние/неполные
вложения, redirected source, выход внутри prepared input, output collision,
публикационная гонка и прерывание записи. Existing candidate + metadata tests:
ещё 25 PASS. Полный журнал: `studio-3187-20261220-current-delivery/bounded-tests.log`.

Отдельный реальный Linux companion прочитал одну открытую MIDI-фикстуру
`rust/fixtures/neon-etude.mid` и канонический synthetic library.json. Его producer
и verifier согласились с Python по точным bytes манифеста и архива: одна партия,
два файла, 1 619 распакованных байт, манифест 451 байт. Negative cases с правильными
наружными hashes получили реальные отказы: явно заданная ручная обложка отсутствует;
ссылка на оригинал не имеет проверенной MIDI-связи; MIDI-партия повреждена.
Для original case сохранён канонический порядок metadata fields и проверен
конкретный original diagnostic, чтобы не спутать его с ошибкой JSON.
После проверки точного .NET exporter уточнён asset contract: один cached
`Entry.HasCover=true` при отсутствии `UserCover` и `CoverHash` не задаёт файл.
Отдельный positive сохраняет такой scalar и исходные bytes без выдуманной картинки;
negative требует именно `UserCover=true`. Declared CoverHash остаётся обязательным.

Windows-only case `test_actual_windows_companion_full_update_and_pin_glue`
встраивает фактический PE companion в controlled candidate, выполняет настоящий
pin glue, Full creation/readback, Update creation/readback и запрет перезаписи.
Focused Windows workflow устанавливает `PIANINO_CURRENT_BUNDLE_COMPANION` на
собранный PE и запускает весь модуль. Этот результат ещё требуется получить;
Linux companion не выдаётся за Windows delivery acceptance.

## Использование

Сначала `pianino-profile.exe --prepare-current-bundle <complete-library.zip>
<new-prepared-directory>`. Далее обычный Portable packager получает
`--current-bundle <new-prepared-directory>`, а прежний candidate builder создаёт
программные Full/Update ZIP с их прежними контрактами.

```text
python Release3187Package/current_delivery.py create full <full-candidate.zip> --software-sha256 <candidate-sha256> --commit <source-commit> --resources <prepared-directory> --output <new-Full-directory>
python Release3187Package/current_delivery.py verify full <Full-directory> --software-sha256 <candidate-sha256> --commit <source-commit>
python Release3187Package/current_delivery.py create update <update-candidate.zip> --software-sha256 <candidate-sha256> --commit <source-commit> --previous-full <previous-Full-candidate.zip> --previous-sha256 <previous-candidate-sha256> --previous-commit <previous-source-commit> --output <new-Update-directory>
```

Приведённые placeholders не являются ручными pin-полями интерфейса импорта:
в приложении expected resource pin читается из build.json автоматически.
Full semantic verification исполняет Windows companion и требует Windows.
Установки, активации, подписания, изменения профиля и автоматического воспроизведения нет.
