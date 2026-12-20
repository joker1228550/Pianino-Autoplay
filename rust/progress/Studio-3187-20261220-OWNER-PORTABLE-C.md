# Pianino Studio 3.18.7 · фактический Portable C для owner handoff

Дата: 20 декабря 2026.

**Фактический Portable C из основного Windows-прогона `69d6383` проверен
и готов как точный вход отдельного owner-handoff proof.** Strict inventory,
независимый post-ZIP reader и три фактических кадра прошли. Обычный запуск
Portable не доказывает handshake с Setup, ShowManager, возврат управления,
установку подготовленного обновления или rollback.

## Точная привязка C

| Поле | Значение |
| --- | --- |
| Исходник приложения | `69d6383245a256201604f4cf366a566170e8d400` |
| Native workflow | [run 50615684351](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50615684351), attempt **1**, `completed/success` |
| Job | `verify`, ID `156181825891`, success |
| Артефакт | `windows-piano-proof-50615684351-1`, ID `17363400052` |
| Размер артефакта | **72 670 514 байт** |
| SHA-256 артефакта | `3bf666f767f55681cd272b6faf437b21ee1c87dcaf9298857c271dd0c70cb764` |
| Фиксированный член артефакта | `Pianino_Studio_3.18.7_Rust_Portable.zip` |
| Размер Portable | **28 604 645 байт** |
| SHA-256 Portable | `28d7c93d88e0cbb1467ac9c25ed89666dbf848dadf08013bd6564d35c584a474` |
| SHA-256 `Pianino_Studio.exe` | `22b998c06816568b508a369853a51db731e44af245a94ed7d196c1649e964752` |
| Схема / inventory header | `pianino-rust-portable-15-v1` / `PNFILES3` |
| SHA-256 inventory | `3f4e09a922a24b4a871fb038d357ef74bb68a6dc9092fef86e690bdcd14ea3c2` |

Загрузка началась после подтверждения completed/success через API exact
attempt 1 и jobs API. Повторный generic URL run возвращал прежнее
`in_progress`; устаревший ответ не использован как разрешение на загрузку.
Артефакт скачан один раз, его точные размер и digest совпали с API.
Из 2134 членов извлечены только 17: фиксированный Portable, post-ZIP proof
и короткие сопутствующие логи, суммарно 28 978 248 байт.

Исходные API-ответы:
[run attempt](studio-3187-20261220-owner-portable-c/api-run.json),
[artifact](studio-3187-20261220-owner-portable-c/api-artifacts.json),
[jobs](studio-3187-20261220-owner-portable-c/api-jobs.json).
Машинные поля для pin сохранены в
[pin-c.json](studio-3187-20261220-owner-portable-c/pin-c.json).

## Проверка пакета и реального запуска из ZIP

`inspect_portable` из exact `69d6383` подтвердил ровно **15 файлов**, полный
`PNFILES3`, все семь закреплённых font assets, member checksums, build commit
и хеши приложения, companion, loader и банка. `/root` независимо повторил
проверку того же фактического Portable:
[portable-inspection.json](studio-3187-20261220-owner-portable-c/portable-inspection.json),
[second-portable-inspection.json](studio-3187-20261220-owner-portable-c/second-portable-inspection.json).

| Независимый exact-source readback | Результат |
| --- | --- |
| Исходники reader и producer | **680** source bindings, полные списки, размеры и SHA-256 совпали с exact checkpoint |
| Self-test reader | **16** отрицательных случаев отклонены |
| Искажения фактического proof | **9** отрицательных контролей отклонены |
| Сравнение с Windows readback | JSON совпал полностью |
| Запуск из распакованного ZIP | **2** различных Windows-процесса, оба завершились с кодом **0** |
| UIA-команды и transient reads | **22** команды, **0** transient snapshot reads |
| Кадры | **3**, 880 × 520, 96 DPI, масштаб текста приложения **125%** |
| Зависимости | Докопировано **0** файлов; exact inventory до запуска и после выхода совпадает |
| Профиль | Вне bundle; масштаб сохранён явной командой Settings |

Кириллические GDI advances связаны с тем же submitted paint извлечённого
приложения. Reader не запускал PE. Сохранены
[exact reader](studio-3187-20261220-owner-portable-c/exact-reader-result.json),
[self-test](studio-3187-20261220-owner-portable-c/exact-self-test-result.json),
[исходный check](studio-3187-20261220-owner-portable-c/native/check.json) и
[UIA transcript](studio-3187-20261220-owner-portable-c/native/accessibility-client-transcript.jsonl).

Все три PNG просмотрены глазами. Подтверждённого блокирующего перекрытия
основных действий не обнаружено:

| Кадр | Наблюдение |
| --- | --- |
| [home_125.png](studio-3187-20261220-owner-portable-c/native/home_125.png) | Старт без открытой композиции; русские подписи и основные действия читаемы и разделены. |
| [studio_125.png](studio-3187-20261220-owner-portable-c/native/studio_125.png) | Десятинотная fixture, основные команды, HUD, ноты и клавиатура; второстепенная строка формата сокращена многоточием. |
| [source_125.png](studio-3187-20261220-owner-portable-c/native/source_125.png) | Список нот, свойства исходника и нижние действия читаемы при 125%. |

Точные SHA-256 кадров и узкая область визуальной проверки записаны в
[visual-inspection.json](studio-3187-20261220-owner-portable-c/visual-inspection.json).

## Границы и сохранение доказательства

C — фактически собранный Portable с bridge-кодом, используемый как вход
дальнейшего отдельного сценария. Здесь `owner_handshake_proven=false`,
`prepared_return_proven=false`, `full_upgrade_proven=false` и
`production_acceptance=false`. Поля принятия выпуска не повышены;
Portable остаётся unsigned. Физические ввод, звук и игра, чистая установка
Windows, другие DPI, пользовательский плейлист и полная приёмка не заявлены.

Новый каталог содержит только небольшие API/readback records и native proof
с тремя PNG. ZIP, EXE, банк и дерево исходников в репозитории не дублируются.
Исторические доказательства `8e0a05c` и отдельный focused review `69d6383`
не изменены. Итог и полный перечень сохранённых файлов:
[result.json](studio-3187-20261220-owner-portable-c/result.json),
[manifest.json](studio-3187-20261220-owner-portable-c/manifest.json).
