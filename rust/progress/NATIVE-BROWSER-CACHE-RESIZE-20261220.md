# Очистка кэша: исправление реальной геометрии окна — 20.12.2026

## Наблюдение и граница предыдущего результата

Native run `50673335470`, head
`858aab586cfe8289d66f923c3eb155ff7a664ac9`: Windows job `156362175021`
и независимый Linux job `156364051705` завершились успешно.
24 Windows unit/lease tests, реальный `DISK_CACHE` completion, повторный HTTP
запрос только очищенного ресурса, сохранность cookies/localStorage/CacheStorage/
service worker, 10 защищённых файлов и два штатных выхода подтверждены.
В actual preview наблюдалось «Профиль WebView2: профиль по умолчанию».

Это не закрывает визуальную приёмку. Проверенный parent-agent артефакт
`17385287011` (30 012 149 bytes,
SHA256 `802e9ffff6fc17cd3d8e6fbec035fb084a893d5a00e57463843455959cb41ed5`)
содержал `cache-before-minimum.png` 850×520: адресная строка сохранила прежнюю
ширину, а «Кэш…» и «Перейти» были обрезаны справа. Прежний reader проверял
наличие PNG/Chromium pixels, но не геометрию native controls. Его функциональный
PASS сохраняется как ограниченное свидетельство; visual gate этой ревизии FAIL.

## Причина и исправление

`win/browser_window.rs` обрабатывал `WM_WINDOWPOSCHANGED` (0x47) вместе с
`WM_MOVE` и возвращал 0, не передавая уведомление `DefWindowProcW`.
По официальной документации Microsoft именно стандартный обработчик посылает
`WM_SIZE`/`WM_MOVE`; при поглощении уведомления сообщения не приходят:

https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-windowposchanged

Теперь 0x47 освобождает mutable borrow `Window` перед вызовом `DefWindowProcW`,
так что синхронный повторный вход `WM_SIZE` выполняет существующий DPI-aware
`layout()` и меняет размеры native controls и WebView. `WM_MOVE` отдельно
уведомляет browser controller. Изменения ширины, ограничений очистки или
сохранённых профилей не подменяются тестовыми сообщениями.

## Усиленный focused proof

`browser_cache.native.v2` требует три actual frames:

- `cache-before-minimum.png`: client 850×520;
- `cache-completed.png`: client 1080×720;
- `cache-completed-minimum.png`: повторный client 850×520.

Producer после обычного `SetWindowPos` считывает `GetClientRect`,
`ClientToScreen`, `GetWindowRect`, native class/text/visibility/enabled и PID
для десяти actual HWND controls. Он не посылает искусственный `WM_SIZE`.
Независимый reader проверяет владельца, точный client размер и DPI 96,
полное наличие контролов, отступы, непересечение, пригодную высоту/ширину,
одну адресную строку, её расширение вместе с правыми кнопками и возврат к
исходной геометрии. PNG/HTTP/API/сохранность/отмена/busy/close/restart проверки
сохраняются. Неуспешная геометрия тоже сохраняется с реальным PNG для разбора.

Старый v1 reader следует брать из прежней ревизии для старых свидетельств;
v2 намеренно не признаёт прежние артефакты доказательством нового resize gate.

## Локальная проверка

- `python -B rust/baseline/tools/browser_cache_tests.py`: **10/10 PASS**.
  Negative controls включают точную форму прежнего отказа — layout шириной
  1030 внутри client 850, скрытые/чужие/слишком маленькие/перекрывающиеся
  controls, отсутствие расширения и обратного уменьшения, неправильный DPI.
- `python -B rust/baseline/tools/browser_cache_window.py --self-test`: **PASS**
  для loopback fixture plumbing; это не native UI evidence.
- `rustfmt --edition 2024 --check .../win/browser_window.rs`: **PASS**.

Требуется новый Windows/WebView2 прогон workflow `pianino-browser-cache.yml`
по точной опубликованной ревизии, независимый Linux readback и просмотр всех
трёх PNG. До этого визуальная приёмка исправления остаётся **OPEN**. Никакого
подтверждения physical Windows input, настоящих MIDI-сайтов или monitor-DPI
матрицы этот focused gate не даёт.
