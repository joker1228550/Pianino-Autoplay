# Повторное использование финального M0: 100 стартов/остановок и T23

## Состояние подготовки

Оба descriptors имеют `binding_state: "bound"` и содержат проверенные исходные
идентичности A/B. Product B — `31200a25d22203023a32f539ea68419c6e5d81ca`,
tree `8bb83dbea3c6a5fe9ece1523e028b48d42d44fab`. Привязка выполнена после
успешного M0 B3 и независимого чтения исходных ZIP, Portable, native/stock
receipts и полных Actions API. Два retained workflow ещё должны получить
собственные actual native результаты на новом proof commit; их успех здесь
не заявлен.

| Вход | A, internal sequence 1 | B, internal sequence 2 |
|---|---|---|
| Product source | `944f51d4fdb05e626276927faf7b96e5b7910b17` | `31200a25d22203023a32f539ea68419c6e5d81ca` |
| M0 run / attempt | `51824565871` / `1` | `51835570954` / `1` |
| Native verify job | `160219048361` | `160254135036` |
| Original artifact ID | `17865172368` | `17869646791` |
| Original artifact bytes | `85070818` | `85256197` |
| Portable bytes | `30322439` | `30352210` |

B Portable SHA256 —
`58d5190eab0e39e6cbe043fba8dc287965737496e5cab6b4b2cbc2362272cf7e`;
Studio EXE SHA256 —
`d3ab85764c1ac9c88fea542668ac1ea4c2274e7e17776146c619014bc4b750df`.
Полные outer ZIP / inventory SHA и четыре детерминированных package pins
записаны в versioned descriptors. Приложение при упаковке не пересобиралось.
В M0 B3 step 33 и шесть closure jobs были ожидаемо skipped по исходным
условиям ветки/`closure=false`; они не записываются как выполненные tests.

Источники переноса:

- 100 стартов/остановок: `1fd9b831237d701647808b6e73ddc881663e1d22`,
  исходный успешный run `51769096705`.
- T23: `fb6607c18674e1bbe8c3e3641589d4082f574349`, исходный native run
  `51772484318`. Его wrapper отказал из-за ошибочного требования `ignored=0`.
- Исправленный независимый readback:
  `51253f24711e2eabcbc48f5e337a3236f2ed661c`, run `51774970374`.
  Сохранено точное требование: 59 PASS, 1 IGNORED, 0 FAIL; единственный IGNORED —
  `selector::tests::child`, а
  `selector::tests::interrupted_pointer_and_rollback_recover_from_the_ledger`
  обязательно PASS. IGNORED не засчитывается как PASS.

Схема v2 переносит опубликованные идентичности из прежних констант в versioned
descriptors, добавляет явное состояние привязки, exact native job ID для lessons
и поддержку точного номера attempt. Исторические pins внутри офлайн тестов —
только test fixtures; workflow никогда не читает их как рабочие входы.

## Подготовка фактических входов

Сначала закончить продуктовые изменения, дождаться успешного финального M0 с
`closure=false` и независимо прочитать его исходный артефакт. Не добавлять эти
девять файлов в производящий M0 заранее. Proof-ветка должна быть отдельным
потомком точного product commit B; разрешённый diff от B — ровно девять файлов в
`portable_lessons_retained.CI_FILES`. Дополнительный продуктовый diff,
изменение старого helper, dirty index, untracked или ignored import shadow
отказываются. После следующей продуктовой правки нужны новый M0, новые pins и
новый proof-потомок.

Заполнить:

1. `rust/baseline/portable-lessons-retained.json` — текущий B.
2. `rust/progress/t23_retained/input.json` — прежний реально проверенный A,
   тот же текущий B и manifest локально собранных пакетов.

| Поле | Фактический источник |
|---|---|
| `source_commit`, `source_tree` | Полные SHA actual M0 head commit и его tree |
| `producer.run_id`, `run_attempt` | Точный завершённый attempt успешного M0 |
| `producer.workflow_path` | `.github/workflows/pianino-rust3187-reference.yml` |
| `producer.native_job_id` | Единственный actual job `verify` с SUCCESS |
| `producer.artifact_id`, `artifact_name` | Единственный `windows-piano-proof-RUN-ATTEMPT` |
| `producer.artifact_bytes`, `artifact_sha256` | API metadata и независимо прочитанные исходные ZIP bytes должны совпасть |
| `portable.bytes`, `portable.sha256` | Точный вложенный `Pianino_Studio_3.18.7_Rust_Portable.zip` |
| `portable.exe_sha256` | `Pianino_Studio.exe` внутри этого Portable |
| `portable.inventory_sha256` | Inventory, проверенный существующим `rust_contract.inspect_portable` |
| `proof_base` в T23 | Тот же полный product commit B |
| `slots.A.sequence`, `slots.B.sequence` | Положительные последовательные internal-test-only значения |
| `packages` | Размер и SHA трёх output ZIP и `rust-candidate-receipt.json` после локальной детерминированной сборки |

Проверить repository/head repository, workflow path, status, conclusion,
attempt, head SHA и tree; реальные jobs, единственность `verify`, его ID и
SUCCESS. Сверить ID/имя/размер/API SHA/срок жизни исходного артефакта, скачанные
bytes, ZIP paths/types/CRC и внутренний Portable. Перед привязкой перечитать
actual `portable-zip/check.json` существующим
`rust/baseline/tools/portable_zip_receipt.py`; проверить source/Portable/EXE,
15-file inventory, companion, native receipts и source-bound stock receipt.
Старый PASS или staged-folder hash не заменяет downloadable artifact.

A и B должны иметь разные source commits, producer runs, Portable SHA и EXE SHA.
B в обоих descriptors обязан совпадать во всех полях source/producer/portable.
Internal sequences не меняют production release sequence, publisher key или
внешний update channel.

Для package pins использовать неизменённый builder с аргументами
`python -B Release3187Package/rust_candidate.py build`:

- `--previous-zip`, `--previous-sha`, `--previous-commit`,
  `--previous-sequence` — проверенные A bytes/identity и internal sequence.
- `--candidate-zip`, `--candidate-sha`, `--candidate-commit`,
  `--candidate-sequence` — проверенные B bytes/identity и следующий sequence.
- `--output` — новый отсутствующий каталог.

Зафиксировать SHA/size всех четырёх файлов до CI. Приложение не компилируется.
После полного заполнения сменить оба `binding_state` на `bound`,
закоммитить descriptors и получить полный proof SHA. Source constants в Python
менять больше не требуется.

## Короткие workflow

- `.github/workflows/pianino-portable-lessons-retained.yml`: Windows 2022,
  timeout 30 минут. Исходный `portable_lessons.py` исполняет 100 owned process
  starts → Playing → Stop → clean exit, 5 textures × 4 speeds × 5 levels.
  Проверяются точные synthetic fixture SHA, порядок/полнота cases, logs и
  before/after 15-file inventory. Имя единственного slot `A` в исходном driver
  сохранено; в нём исполняется текущий B, что проверяется по source/ZIP/EXE
  pins, а не прежний Portable A. Это не полное прохождение 100 уроков с
  физическим вводом, звуком, оценкой, адаптацией или saved-review Return.
- `.github/workflows/pianino-t23-retained-update.yml`: bounded prepare,
  Windows native trials, независимый Linux delivery. Существующие builder,
  signing controller, native trial и receipt reader сохраняются. Компилируются
  только исходные роли native supervisor/verifier с Rust 1.88; приложение
  берётся из M0 без пересборки. Ephemeral internal key не экспортируется.

Оба workflow имеют read-only `contents`/`actions`, поддерживают
`workflow_dispatch` и push на `verification/retained-candidate-c3-b3-20261225`.
Не отправлять UNBOUND-подготовку на эту ветку. Сначала выполнить на чистом
committed proof с его полным SHA:

- `python -B .github/scripts/portable_lessons_retained.py preflight --proof-commit ACTUAL_PROOF_SHA`
- `python -B rust/progress/t23_retained/retained.py preflight --proof-commit ACTUAL_PROOF_SHA`

В этих workflow нет soak. M0 `closure=true` и `[tz-closure]` сохраняют прежний
полный режим, включая 21 000 секунд; они здесь не включаются.

T23 требует исходные 13 native trials, 21 UI observation, 37 durable states,
9 profile inventories, 3 interruption boundaries, 3 frames и 10 clean exits.
Проверяются delayed ACK, late foreign frame refusal, rollback, two early exits,
damaged profiles, interrupted-helper recovery, staged-file mutation, read leases
и ordinary helper. Required trials и пороги не исключены.

Windows и Linux повторно проверяют source closure, independently pinned
packages, неизменённый native receipt и exact helper test names/statuses.
JSON обоих readers должен совпасть побайтно. Linux не исполняет PE.
Артефакты: `retained-practice-RUN-ATTEMPT`,
`retained-t23-binding-RUN-ATTEMPT`, `retained-t23-packages-RUN-ATTEMPT`,
`retained-t23-native-RUN-ATTEMPT`, `retained-t23-delivery-RUN-ATTEMPT`.

## Что ещё нужно для кандидата на ручную проверку

Этот перенос делает доступными короткие software-проверки текущих bytes.
До передачи конкретного кандидата нужно завершить actual-head Rust/Windows CI,
M0 и независимый artifact readback, заморозить доставляемый Portable, получить
свежие результаты изменённых runtime/recognition/practice/native-lifetime
сценариев, заполнить актуальный журнал и приложить воспроизводимые шаги ручной
проверки. Новые изменения после заморозки требуют новой проверенной сборки.

Три internal `*_CANDIDATE.zip` T23 — software Full/Update wrappers. Они не
доказывают готовность обычного native Setup с пользовательской библиотекой.
Для этих software routes подготовлен отдельный восьмифайловый consumer
`verification/retained-owner-c3-b3-20261225` с теми же A/B и исходными
Full/Handoff/Return controllers. Его фактические native результаты должны
проверяться отдельно. Исторические workflow нельзя запускать как доказательство
текущего продукта без актуальной привязки. Full должен сохранять отдельно привязанную
пользовательскую библиотеку; Update её не содержит. Внешние упаковки используют
проверенный Portable. Старые .NET updater manifests не подменяются native ZIP.

Физические Windows 10/11, реальный звук/клавиатура/MIDI/педаль, обрыв устройства,
DPI/мультимонитор/Narrator, разрешённая игра, реальные исторические профили и
наблюдаемая владельцем миграция остаются отдельной ручной проверкой. В передаче
нужны build/Portable SHA, локальный diagnostic journal, инструкция сохранения
старого профиля и список фактически оставшихся дефектов.

Финальная приёмка по §19.2 не возникает из этих двух workflow. T18 quality,
T34 resource limit, непрерывные 21 000 секунд T24 и остальные незакрытые строки
реестра сохраняют свои статусы. По §16.3 критический дефект требует остановки
поставки; серьёзный и невыполненный обязательный тест исправляются до выпуска.
Ручной development candidate не объявляется final release. Публикация,
production signing и final auto-update остаются отдельным решением владельца
по §15 и §19.2.

## Локальные проверки подготовки

- `python -B .github/scripts/test_portable_lessons_retained.py -v`
- `python -B rust/progress/t23_retained/test_retained.py -v`
- `python -B -m unittest discover -s Release3187Package -p "test_rust_candidate*.py" -v`
- `python -B .github/scripts/rust_candidate_receipt.py --self-test`
- `python -B .github/scripts/test_rust_payload_inventory.py -v`
- `python -B .github/scripts/test_portable_consumers.py -v`

Сохранены negative controls для source/index/import drift, missing/duplicate/
wrong-attempt producer, ZIP paths/types/CRC, подмены пакетов, неполных 100 cases
и ошибочного helper coverage. Source-binding control создаёт реальный временный
Git-репозиторий: ровно девять CI-файлов принимает, последующую продуктовую
правку отказывает.

Helper reader отдельно проверен на реальном исходном логе run `51772484318`:
artifact `17843911828`, 5 417 051 bytes,
SHA256 `6e311565d2e4bddbeaa7302d61c468eff58cea15104f77097b637bed51bb21a8`;
`native-tests.log` 6 070 bytes,
SHA256 `e265cfc276fc74ac634af2e03d0ab1287ffca95db0e8bfd3379df86cfd4954c2`.
Прежний reader выдаёт `Empty or incomplete native helper tests`, текущий
подтверждает точные 59/0/1 и required parent. Приложение и trials при этом
не перезапускались; это регрессия reader, не acceptance нового продукта.
