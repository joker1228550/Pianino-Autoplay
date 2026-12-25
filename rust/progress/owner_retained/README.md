# Retained Full fixture и owner routes текущего Portable

## Назначение и текущий статус

Независимый consumer использует те же проверенные A/B Portable, что retained T23,
и проверяет существующие native Full/Setup/owner маршруты текущего EXE.
Приложение не пересобирается. Исходные native controllers, resource identity
и thresholds сохранены. Ниже явно перечислены три proof-файла, исправляющие
точные устаревшие ожидания reader для проверенных A/B.

`input.json` имеет `binding_state: "bound"`. Он привязан к actual M0 B3:
product `31200a25d22203023a32f539ea68419c6e5d81ca`,
tree `8bb83dbea3c6a5fe9ece1523e028b48d42d44fab`, run `51835570954`,
attempt `1`, native verify job `160254135036`, artifact `17869646791`.
Исходный ZIP содержит 85 256 197 bytes, его SHA256 —
`e6cc3efa48e34e042a61481e29f37cd6c25639f1bbf4be1d550ce1f6a4d1c936`.
B Portable содержит 30 352 210 bytes, SHA256 —
`58d5190eab0e39e6cbe043fba8dc287965737496e5cab6b4b2cbc2362272cf7e`.

A — product `944f51d4fdb05e626276927faf7b96e5b7910b17`, M0 `51824565871`,
attempt `1`, native job `160219048361`, artifact `17865172368`.
Internal sequences A=1/B=2 и все source/producer/Portable поля совпадают с
retained T23. Три fixture pins вычислены из исходного B artifact и сверены с
его независимым readback. Три legacy JSON получены штатной projection;
Handoff C=B. Первый native run `51840375169` на proof
`2bb6ade45573d10037ebc1eb5d47f8bc028cc378` сохранён как FAILURE:
Full и Return отказали в final readback. Handoff и его Windows/Linux/local
readbacks прошли. Исправленный successor требует нового actual native run;
старые два FAIL не переименовываются в PASS.

M0 B3 step 33 и шесть closure jobs сохранены как ожидаемые skipped по точным
исходным условиям. Они не считаются выполненными tests. Все прежние отказы
UNBOUND/source/API/archive/native reader сохраняются.

Это отдельная proof-ветка `verification/retained-owner-c3-b3-20261225`, строго от
финального product B. Её нельзя объединять с девятью файлами retained T23:
разрешённый diff здесь — ровно одиннадцать явно перечисленных файлов.

## Точная цепочка

1. Успешные actual M0 A/B → read-only Actions API с exact attempt, source/tree,
   actual native `verify` job ID, artifact ID/name/size/API SHA.
2. Скачать каждый исходный artifact один раз. Проверить outer bytes, bounded ZIP
   paths/types/CRC, внутренний 15-file Portable и три fixture-файла из B.
3. Независимо проверить source closure и versioned pin projection. Подготовить
   неизменённые A/B ZIP, B fixture resources, исходные API receipts и binding.
4. Три Windows jobs независимо исполняют прежние controllers с прежними
   аргументами, compiled helper cfg и ephemeral internal signing.
5. Для каждого успешного native job отдельный Linux job повторяет исходный
   reader и его negative controls, затем проверяет retained provenance.
   JSON Windows/Linux обязан совпасть побайтно. Linux не исполняет PE.

| Маршрут | Существующий controller | Требуемый результат и границы |
|---|---|---|
| Full | `.github/scripts/rust_full_trial.py` | Consent, первая библиотека, сохранение существующего профиля, восстановление двух trash identities, inactive queue, update, race/failure paths |
| Handoff | `.github/scripts/rust_owner_handoff_trial.py` | Один C=B, same-owner Show, реальный Setup No, обычное завершение Studio/helper; upgrade/Return не засчитываются |
| Return | `.github/scripts/rust_owner_return_trial.py` | A→подготовленный B, явный Return, actual B readiness, rollback A; dirty-close cancellation и page abandonment остаются отдельными маршрутами |

Full компилирует ordinary/internal Setup и исходные четыре selected native
contract tests. Handoff/Return компилируют только Setup helper с
`current_setup`, `current_setup_test`, `current_native_proof`. Приватный
ephemeral key не экспортируется. Ни publisher key, ни внешний канал не меняются.

## Явная область одиннадцати файлов

Новые:

- `.github/workflows/pianino-retained-owner.yml`
- `rust/progress/owner_retained/input.json`
- `rust/progress/owner_retained/retained.py`
- `rust/progress/owner_retained/test_retained.py`
- `rust/progress/owner_retained/README.md`

Изменяемые исключительно как versioned CI inputs:

- `Release3187Package/rust_full_inputs.json`
- `Release3187Package/rust_owner_handoff_inputs.json`
- `Release3187Package/rust_owner_return_inputs.json`

Три source-bound исправления проверяющего кода:

- `.github/scripts/rust_full_music.py` — обязательный точный пустой
  `Music/music.pnlib.lease` в обоих post-save профилях; исходный exact inventory
  сохраняется, отсутствие/непустое содержимое/посторонние пути отвергаются.
- `.github/scripts/test_rust_full_receipt.py` — текущая fixture сохраняет
  тот же lease; отдельные controls проверяют оба профиля и отказы.
- `.github/scripts/rust_owner_return_receipt.py` — точный текущий текст
  prepared page A944, требующий явного Restart; прежний implicit-close текст,
  пустая строка и no-offer сообщение обязательно отвергаются.

Старые readers требуют совпадения полученных pins со своим source-frozen
`PIN_SOURCE`. Поэтому эти три JSON явно публикуются в proof commit; runtime
переназначения module constants или обхода reader guards нет.

Outer source guard проверяет product B ancestor, полное совпадение diff с этими
одиннадцатью путями, чистые index/worktree и отсутствие untracked/ignored import
shadows. Только три `READER_FIX_FILES` входят в `ci_sources`; их полные bytes,
SHA256 и Git blob identity связаны с proof HEAD. Остальные 1 296 исходных
reader/controller/import/application файлов остаются идентичны B. Используется bounded
`git cat-file --batch` через stdin: длинные списки путей не попадают в Windows
command line. В каждом источнике сравниваются Git blob identity, length и SHA256
с реально читаемым checkout.

## Сохранённые исходные отказы и точные исправления

Full job `160269678463`, artifact `17869473564`, 254 657 293 bytes,
SHA256 `a13c6649b78c1b927260550b30452aa7bd631dc32bff860cdd4be4a71fd93378`:
`rust-full-failed.json` 302 270 bytes,
SHA256 `370319b1d0269fc8ccb10325eb7bf989e3c035b748891babec59aab24f730e4e`.
Original profile reader ожидал 18/22 файла, actual post-save профили содержали
19/23. Единственное добавление в каждом — пустой `music.pnlib.lease`, прямо
предусмотренный B3 `Library::publish` и `Scope::Library`; никаких пропавших
файлов или добавленных queue/settings/native migration не обнаружено.
Это coordination inode, сохраняемый после закрытия writer handle.

Return job `160269678477`, artifact `17869408607`, 129 415 546 bytes,
SHA256 `28961d4fd5f8f765cf25632cc78b53d77b4d5cbd970f82c18f1fed04aeb2f841`:
неизменённый `panel_evidence` отказал по exact text control `1014`.
Actual A944 показывает «Обновление проверено. Для установки нажмите
«Перезапустить и обновить».», что совпадает с его `updates.rs`; reader ещё
ожидал старое сообщение об установке после закрытия Studio.

Результаты `passed=false`, logs, raw JSON и исходные ZIP сохранены. Локальная
регрессия исполняет исправленные компоненты на тех же исходных bytes, а не
заменяет поля aggregate receipt. Шесть завершённых Full trials, семь wizard
exit 0 и поздние Return observations сами по себе не являются native PASS.
Агрегатный успех должен появиться только в новом полном CI с теми же A/B.

## Привязка после финального M0

Заполнить `input.json` по независимо прочитанным артефактам:

- `product_commit` / `product_tree` — точный source/tree B.
- `slots.A` и `slots.B` — те же полные source/tree/producer/Portable поля,
  что в retained T23. Source, run, Portable SHA и EXE SHA различаются между A/B.
  Internal sequences положительные и последовательные.
- `producer`: actual run/attempt/workflow/native job, artifact ID/name/size/SHA.
- `portable`: bytes, ZIP SHA, EXE SHA, independently verified inventory SHA.
- `fixture`: bytes/SHA ровно трёх файлов исходного B artifact:
  `full-fixture.json`,
  `resources/current-bundle/current-bundle.json`,
  `resources/current-bundle/current.pianino.zip`.

В resource manifest действует исходный binding из B `build.json`. Ожидаемый
scope — `public-music-only-full-native-fixture-v2`. Личную библиотеку подменять
в этом пакете нельзя.

Три legacy descriptors получить из `retained.legacy_pins(input_document)`.
Это projection известных actual inputs: Full/Return содержат те же A/B,
Handoff содержит C=B. Записать JSON в соответствующие versioned paths,
сменить общий `binding_state` на `bound` и зафиксировать все данные commit.

На чистом proof commit выполнить:

`python -B rust/progress/owner_retained/retained.py preflight --proof-commit ACTUAL_PROOF_SHA`

Затем push только proof-ветки или явный `workflow_dispatch`. Workflow не
запускает soak. Подготовленный вход передаётся через
`retained-owner-inputs-RUN-ATTEMPT`. При новой продуктовой правке нужны новый
M0 и новый descendant proof; прошлые успешные native results не переносятся.

## Выходные артефакты

- `retained-owner-full-RUN-ATTEMPT` содержит исходные native receipts,
  signatures, UI/profile/state evidence и
  `proof/Pianino_Studio_Full_FIXTURE_UNCONFIGURED.zip`.
- `retained-owner-handoff-RUN-ATTEMPT` содержит exact C owner transport proof.
- `retained-owner-return-RUN-ATTEMPT` содержит exact A/B Return/rollback proof.
- `retained-owner-readback-full-RUN-ATTEMPT`,
  `retained-owner-readback-handoff-RUN-ATTEMPT` и
  `retained-owner-readback-return-RUN-ATTEMPT` содержат независимые JSON.

Fixture Full содержит 1 active / 2 trash. Ordinary Setup в нём остаётся
UNCONFIGURED. Его нельзя передавать как готовую персональную установку 65/90.
Кандидат для реальной ручной проверки владельца — отдельно замороженный
проверенный Portable с инструкцией импорта сохранённой библиотеки.

Full/owner results не принимают production installer, publisher release,
физические устройства, полную доступность, T18/T24/T34 или полное ТЗ.
Исходный Return reader сохраняет отдельные open items для dirty-close Cancel
и page abandonment; этот consumer их не скрывает и не объявляет пройденными.

## Локальная проверка подготовки

`python -B rust/progress/owner_retained/test_retained.py -v` проверяет exact
producer/source/artifact bindings, common B, старые pin/provenance schemas,
CRC/paths/link refusals, реальный одиннадцатифайловый Git successor, import drift,
Windows-compatible batch blob reads, закрытый input inventory, неизменность
подготовленных bytes, сохранение отказа старого native reader и независимую
проверку API origin.

Отдельно выполнить существующие:

- `python -B .github/scripts/rust_full_receipt.py --self-test`
- `python -B .github/scripts/rust_owner_handoff_receipt.py --self-test`
- `python -B .github/scripts/rust_owner_return_receipt.py --self-test`
- `python -B -m unittest Release3187Package.test_current_delivery Release3187Package.test_full_distribution Release3187Package.test_personal_full_distribution -v`

В последнем наборе два optional native-semantic tests явно skipped, если не
передан `PIANINO_CURRENT_BUNDLE_COMPANION`. Их нельзя считать PASS.
Фактический Windows Full controller отдельно исполняет проверенный companion
и native routes; до успешного CI текущего B эти результаты не заявлены.
