# Block I — независимый review native proof / reader

Дата: 19.12.2026. Reviewer: timing_ui. Основа: замороженные локальные файлы перед публикацией блока I; исходный Git HEAD 9416b40. Проверка чтением кода, без запуска EXE, CI, коммитов и изменения исходников.

**Результат: PASS после двух исправлений proof. Открытых подтверждённых блокеров не осталось. Это не native acceptance и не визуальная приёмка.**

## Найдено и перепроверено после исправления

1. MIDI action 44 проходит общий распознаватель команд, возвращающий 1, но `activate` отсекает отсутствующий в layout MaterialTransfer. Он не устанавливает material.error. Старые ожидания metric 23 = 1 гарантировали timeout. Теперь script/reader требуют 23 = 0, отсутствие редактора/доступного переноса/нового окна и сохранность источника. Это соответствует production route; специальная CI-мутация в приложение не добавлена.
2. `accessibility_client.cs::Ours` первоначально отбрасывал все catalog.* из Snapshot. Отрицательное утверждение об отсутствии кнопки в MIDI тогда подтверждалось самим фильтром. Теперь catalog. включён в whitelist, а reader требует доступные, видимые, вызываемые `catalog.material.back` и `catalog.material.preview` до проверки отсутствия transfer. Прочитаны новые отрицательные controls: пустой/обрезанный/чужой tree, отсутствующий или выключенный anchor, ошибочно присутствующий transfer. Проверяется и фактический inventory HWND.

## Сверенный контракт

- UIA: `source.text.catalog`, `catalog.tab.1`, `catalog.source`, `catalog.search`, `catalog.go`, `catalog.prepare`, `catalog.material.transfer`, обе кнопки возврата. Строка результата: `catalog.row.1.{index}.{sha256(canonical_url)}`. SelectionItem маршрутизируется в тот же production activate.
- Native: `Pianino.Neon.Catalog.Transfer`, правильный caption, owner HWND/PID, client 720×620 при 96 DPI; IDs 1301–1308, radio 1301/1302, readonly Edit 1303/1304, Apply 1305, Cancel 1306. Прямоугольники reader совпадают с controls(). Modeless preview сохраняет enabled owner; существующая timing-панель временно отключает owner и затем возвращает его.
- CRLF нормализуется только при сравнении native Edit/UIA value. Сохранённые candidate bytes и PNPROJ07 проверяются точно, без нормализации. Metric 11 означает исходные UTF-8 bytes.
- Ключи main legacy 760–775, catalog 0x8165 и preview 0x8180 соответствуют фактическим обработчикам. Проверены исходные 55/95, ручная ;55, автоматическая :0, удалённая comma, рекомендации 500/250 и 875/1500, сохранение space20/@77, hold25. Prepared durations 2750/550 ms согласуются с fixture; активный источник остаётся 295000 us до явного Apply и становится 1055000 us после него.
- Последовательность Cancel → Append → Undo → Replace → Undo/Redo → no-timing → stale → явный Apply → два рестарта логична. Append проверяется до Replace на отличающихся прежних правилах. Stale использует тот же preview HWND после закрытия каталога и обычной правки Normal; reader честно не заявляет изолированную rules-only native проверку.

## Независимость доказательства

Наблюдения записываются из actual HWND metrics, UIA replies, оконного inventory и файлов, а не копируются из expected dictionaries. Общие expected_* используются для ожидания и сверки. Reader отдельно декодирует PNPROJ07/LRT1/PNTR, проверяет точные text/rules/manual bits, неизменность source/profile, точное равенство Cancel, совместное Undo/Redo, сохранённый last-good и абсолютные ноты. Он связывает transcript bytes, последовательность UIA-команд, owners, source closure и EXE/commit hashes; одного passed=true недостаточно. Synthetic reader controls не объявляются native acceptance. Полученный от QA результат 40 controls PASS подтверждён чтением локального лога; reviewer не дублировал этот запуск.

## Осталось для CI / визуального peer review

Нужен настоящий Windows запуск и отдельный просмотр шести PNG. Особая точка: RULES Edit 680×116 — проверить перенос длинной первой строки, доступность footer и отсутствие обрезки ручных/current пояснений. Геометрия без подтверждённого дефекта не менялась. Native runtime, фактический UIA event timing и PNG этим статическим review не подменяются.

## SHA-256 проверенного состояния

| Файл | SHA-256 |
| --- | --- |
| `rust/baseline/tools/catalog_transfer_window.py` | `bc9763794b84388ca2d13aea8d86b8d5abc79e7b90802850898d98488a8acedc` |
| `rust/baseline/tools/catalog_transfer_receipt.py` | `df9878e1a2d68ee2b29414f396d5fe2c75f1b9d3544776edf7fde471d174b5fc` |
| `rust/baseline/tools/catalog_transfer_tests.py` | `68e60295fa57a2d912d2973c835ba5a3a59a99a9bc1360c1d0320c178eb556e5` |
| `rust/baseline/tools/accessibility_client.cs` | `21421b3320e619054ebe718196c00686285177c6e448f18096b777ea448fc107` |
| `rust/crates/neon/src/win/catalog/transfer.rs` | `d21278baa52e0633f2711e060f48158e58fd72123f29942b38ba13389001b236` |
| `rust/crates/neon/src/win/catalog.rs` | `6c6575709cd6ad7144dc52c300595a2576cb9c3d495315441648b99dafb1cd19` |
| `rust/crates/neon/src/win/accessibility/catalog.rs` | `53014ed81e2b98539797e1bedf42c933762dc65f6aa7a044b4b7b79c5a43a900` |
