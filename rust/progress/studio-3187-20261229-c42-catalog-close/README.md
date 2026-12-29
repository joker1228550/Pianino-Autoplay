# C42 · видимый отказ первого закрытия после ошибки очереди

База разработки: `4408668a1547bb922926293d49c708da1eee1ec2` (C41). Исходные M0 C40 `52604173639` и C41 `52606175523` сохраняют **FAIL**: первый `Close-PianinoRun Ready` после ожидаемого отказа повторного импорта очереди получил `Unclean exit after WM_CLOSE.`. C41 повторил тот же check_window.ps1:1132. Проверенные producer logs и статусы сохранены в `evidence/c41-ci-before.json` и `evidence/c41-m0-failure.log`.

## Изменение продукта

`Runner::close_blocker` уже требует показать сохранённую ошибку записи и дождаться повторного явного закрытия. Его условия, одноразовое получение ошибки, отмена отложенного закрытия и ожидание exit0 в течение пяти секунд сохранены. Найден отдельный дефект отображения: при открытом каталоге guard записывал только `app.hud_error`, тогда как canvas и UIA брали статус из `panel.note` либо `material.note`. Адаптер Windows теперь передаёт то же сообщение через существующие `message(..., true)` в открытый каталог и открытую карточку материала.

Новый Windows regression `win::catalog::close_tests::catalog_close_write_failure_is_visible_in_catalog_and_material_without_retrying` создаёт пустые числовые/JSON фикстуры очереди, вызывает настоящую production route и проверяет оба варианта отображения, неизменные очередь/Book/player и разрешение только следующего явного close. Он не включает acquisition и не открывает аудио endpoint. Модуль `win/catalog/close_tests.rs` использует существующие в C38 API, поэтому допускает test-only baseline graft. Boundary: `PN_CATALOG_CLOSE_WARNING_BOUNDARY` ровно один раз перед первой route; завершение: `PN_CATALOG_CLOSE_WARNING_VISIBLE`. Ожидаемый исходный assertion: `an open catalog must display the explicit close refusal`.

## Проверка нативного контракта

Только перед первыми двумя существующими `Close-PianinoRun` добавлены отдельные наблюдения: duplicate-import и stale-write. Третий corrupt-read сценарий остаётся обычным закрытием. Python probe отправляет ровно один синхронный WM_CLOSE и не повторяет его. Существующие Win32 и UIA Client проверяют тот же PID/HWND/executable, родной Win32 class и UIA provider, Ready, полный Book SHA через read-only metrics 48..55, очередь, позицию, audition и dirty до отправки, сразу после неё и после UIA. Отсутствующее/чужое/скрытое сообщение, пустая причина, смена владельца или ранний выход завершают probe с ошибкой. Фактический `screen.status` обязан иметь полный production prefix и suffix, а сырой transcript bind→snapshot→quit связан хешами.

После успешного readback родительский PowerShell сохраняет отдельный warning PNG и выполняет прежний второй явный close с прежним пределом 5 сек и exit0. В основной receipt сохраняются PID и результат именно этого второго закрытия. Reader требует ровно две новые receipts, два разных процесса после restart, оба чистых выхода, все прежние 107 observations / 10 queue/source files и 10 кадров (прежние 8 плюс 2 warning).

CLI scoped readback: `python -B rust/baseline/tools/catalog_receipt.py --receipt <output>/window-check.json --allow-scoped`. Нативный запуск: существующий `check_window.ps1 ... -CatalogOnly`; все новые подпапки `catalog-close-*/**` должны сохраняться вместе с output. Общий M0 сохраняет их без изменения общего корня artifact.

## Проверки и границы

Доступные локальные результаты и хеши проверенных файлов записываются в `evidence/local-validation.json`. Восемь групп Python negative controls проверяют оба warning контракта, ранний выход, другое окно того же процесса, чужой PID, несохранённый документ/очередь, повторный/posted close, неверный UIA status, подмену transcript/source/executable и пропущенное/нечистое второе закрытие. Общий catalog reader проходит свои прежние и новые отрицательные проверки. Независимый static review recognition_lifetime не нашёл конкретных проблем; он не считается Windows execution.

Фактические Windows/UIA кадры нового исправления ещё не получены в этом локальном отчёте. Cross-target MSVC Clippy лишь проверяет компиляцию. C41 state/lifetime 5 jobs SUCCESS (17 + 6 + 3 парных случаев) и C40 current-bundle 2 jobs SUCCESS остаются отдельными результатами; повторный C41 M0 FAIL не заменён этими успехами. T34, физическая Windows/audio/MIDI/VAC/game проверка, полная T18 и final signing не закрыты.
