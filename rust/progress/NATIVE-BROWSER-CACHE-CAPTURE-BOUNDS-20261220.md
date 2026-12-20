# Browser cache: actual capture bounds — 20.12.2026

## Реальный результат b88f2012

Run `50674771303`, Windows job `156366680232`, exact head
`b88f2012bc0f0de0ef0fcd14584b1c46bb802d61`: **24/24** Windows boundary/completion
tests PASS. Actual `cache-before-minimum.png` client 850×520 показывает все
десять native controls в пределах окна. Исходное обрезание исправлено.

После реального `DISK_CACHE` completion размер большого снимка не совпал с
окном: PNG/request 1080×720, `GetClientRect` = **1028×720**.
Actual rectangles: address `[12,48,830,76]`, cache `[842,48,926,76]`,
go `[932,48,1016,76]`. Значит layout пересчитался под фактическую ширину;
строгий geometry reader правильно отказал чужому размеру PNG.

Parent скачал единственный artifact `17385369976`, 30 036 363 bytes,
SHA256 `04f856d0cd1106d3a53e6f5aeeb5609a37c34a06dfa5a448f421dbcee6cbe283`.
Его исходные raw/PNG не изменены. В нём ещё нет outer/work area/max-track,
поэтому причину ограничения Windows нельзя выдавать за прямо измеренную.
Native gate этой ревизии остаётся **FAIL**.

## Исправление только producer/reader

Rust resize и очистка не меняются. Focused producer теперь перед созданием
bitmap читает родной client и outer, `MonitorFromWindow`/`GetMonitorInfoW`
для рабочей области и `GetSystemMetrics(SM_CXMAXTRACK/SM_CYMAXTRACK)`.
Фиксированные presets: **850×520 → 1000×640 → 850×520**. Размер 1000 меньше
наблюдавшегося client limit 1028; возможность поместить его вместе с настоящей
рамкой проверяется по live Windows данным на каждом запуске.

Окно центрируется в этой рабочей области. Если preset не помещается,
проверка завершается с actual bounds, не принимает меньший случайный viewport.
После обычного SetWindowPos exact client проверяется ещё раз **до** allocation
PNG; затем geometry и independent reader требуют то же точное соответствие.
Каждый frame сохраняет outer/work area/max-track и прежние десять HWND
controls. Внешняя рамка должна помещаться целиком, включая пределы tracking.
Первое открытие/restart тоже используют фиксированный минимальный preset.
Искусственный WM_SIZE, подстановка bitmap или произвольное crop не применяются.

API docs:

- https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getsystemmetrics
- https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getmonitorinfow
- https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-monitorfromwindow

## Проверка

- `python -B rust/baseline/tools/browser_cache_tests.py`: **11/11 PASS**;
  включая actual shape старого отказа, неверный outer/work area/max-track,
  отсутствие расширения и возвращения в minimum, hidden/foreign controls.
- `python -B rust/baseline/tools/browser_cache_window.py --self-test`: **PASS**
  loopback plumbing only.
- Python AST всех трёх файлов и scoped `git diff --check`: **PASS**.

Reader имеет **22** negative controls для нового реального артефакта.
Нужны свежий exact-head Windows run, независимое Linux чтение и визуальная
проверка всех трёх actual PNG. Это остаётся **OPEN**, не physical input/audio
или live-provider acceptance.
