# T34: карта владельцев наблюдаемых HWND

Дата проверки: 2026-12-26. Это read-only анализ исходников, **не результат native HWND capture и не заключение об утечке**.

Проверенный HEAD: `84d8b5072b078e9869a4c93c097dd7559ea63776`. Перечисленные ниже Rust-файлы совпадали с HEAD при проверке; последующий observer запускается и связывает свои исходники отдельно с точным новым commit. Эта карта не заменяет такую привязку.

## Маршрут и обязательные окна

Сценарий `rust/baseline/tools/diagnostic_close_cycles.py::Cycles.cycles()` использует ordinary Home → Controls → поиск «диагностика отчёт» → Diagnostics. Он повторяет открытие и Close 50 раз (два UIA-клиента) либо 1000 раз (один UIA-клиент), сохраняя исходный Studio PID. Пикеры, Preview, Export и ручная диагностическая сессия в этом маршруте не запускаются.

| Класс / группа | Точный создатель и владелец | Ожидаемый жизненный цикл по исходнику |
| --- | --- | --- |
| `Pianino.Neon.Preview.M1` | `rust/crates/neon/src/win.rs::launch()`: регистрация класса и `CreateWindowExW`, owner = 0 | Исходный главный HWND живёт весь Studio message loop; его TID задаёт основной UI-поток. |
| `Pianino.Neon.Diagnostics` | `rust/crates/neon/src/win/shortcuts.rs::C::OpenDiagnostics` → `rust/crates/neon/src/win/diagnostic_export.rs::open()`, `CreateWindowExW`, owner = Studio HWND | Одно модальное окно на посещение; создаётся на основном UI-потоке, выключает owner до закрытия. Повторный `open()` при живом PANEL активирует существующее окно. |
| 29 прямых детей Diagnostics | `diagnostic_export.rs::controls()` и цикл `CreateWindowExW` в `open()`, parent = Diagnostics HWND | **16 `BUTTON`** (включая два флажка), **7 `EDIT`**, **6 `STATIC`**. Все относятся к текущему диалогу и уничтожаются вместе с ним. Строки класса здесь — литералы вызова Win32; observer сохраняет фактическое имя, возвращённое `GetClassNameW`. |

Закрытие: Close 114 → `queue_destroy()` → отложенное `DESTROY_LATER` (`0x80f2`) с serial → `destroy_queued()` → `DestroyWindow`. Проверка serial не позволяет старому сообщению закрыть новое посещение. `WM_DESTROY` останавливает таймер и вызывает `accessibility::release_window_map(hwnd)`. `WM_NCDESTROY` помещает точную identity в `RETIRED`; внешний pump `win.rs::launch()` вызывает `diagnostic_export::drain()` после выхода из callbacks и освобождает Panel. `Panel::drop()` освобождает font и завершает pending worker, если он существовал. При штатном T34 открывается idle panel, без такого worker.

`rust/crates/neon/src/win/recognition.rs::companion()` при открытии Diagnostics только проверяет наличие соседнего `pianino-profile.exe`; эта проверка сама не запускает процесс или HWND.

## Условные долгоживущие окна приложения

| Класс | Создатель и хранение | Граница интерпретации |
| --- | --- | --- |
| `Pianino.Neon.Notifications.Toast` | `rust/crates/neon/src/win/notifications.rs::State::sync()` → `rust/crates/neon/src/win/notifications/native.rs::Window::new()`, owner = Studio | Создаётся лениво при наличии toast deadline. Затем может скрываться и переиспользоваться, оставаясь в `State::toast`; `Window::drop()` уничтожает HWND с проверкой cookie. Само сохранение скрытого HWND ещё не означает утечку. |
| `Pianino.Neon.Notifications.Center`, `Pianino.Neon.Notifications.Settings` | `notifications.rs::Service::open_deferred()` → `State::open()` → `native::Window::new()`, owner = Studio | Ленивые страницы в `State::panels`; закрытие скрывает, service Drop уничтожает. T34 явно эти страницы не открывает. |
| `Pianino.Neon.Hud.M1` | `rust/crates/neon/src/layer.rs::Layer::show()` → `Popup::new()`, owner = Studio | Ленивый popup; `Popup::drop()` уничтожает HWND с проверкой cookie. `win.rs::sync_layer()` на Home и Settings вызывает hide. Данный T34-маршрут HUD не включает. |

## COM и UIA: подтверждённые точки входа

- `win.rs::launch()` **ещё до создания App** вызывает `browser::Apartment::enter().ok()`, даже если пользователь не открывал WebView2. `rust/crates/neon/src/win/browser/runtime.rs::Apartment::enter()` вызывает `CoInitializeEx(..., 2)` на UI-потоке; `Rc<Sta>` удерживается весь message loop, а `Sta::drop()` вызывает `CoUninitialize()`. Это установленная точка инициализации apartment, но не доказательство конкретного скрытого окна или его количества.
- `rust/crates/neon/src/win/accessibility.rs::get_object()` обслуживает `WM_GETOBJECT` и вызывает `UiaReturnRawElementProvider`; `rust/crates/neon/src/win/accessibility/provider.rs::host()` вызывает `UiaHostProviderFromHwnd` для Studio root. UIA-узлы `controls.*` не создаются как отдельные продуктовые HWND.
- `accessibility::release_window_map()` освобождает event map уничтоженного native диалога. `accessibility::flush()` после callbacks отключает отставленные собственные providers; эти счётчики не являются инвентарём всех Win32/COM/UIA ресурсов процесса.
- В рассмотренном продуктовом пути не найден собственный `CreateWindow*` с `HWND_MESSAGE`. Фактически обнаруженные message-only или другие служебные классы следует оставить без приписанного создателя, пока нет дополнительных подтверждений. Совпадения PID/TID/класса сами по себе не дают стека создания или владельца модуля.

## Как сопоставлять с новым observer

`rust/baseline/tools/diagnostic_window_trace.py` делает отдельные read-only снимки после последнего сохранённого resource sample / до следующей команды. Первый ключ 0 содержит живой Diagnostics; последующие снимки после закрытия должны позволить отличить исчезнувшие диалог и детей от других сохраняющихся HWND. В short отдельно фиксируются переходы после цикла 25 между старым UIA PID, отсутствием клиента и новым UIA PID, а также финальный выход клиента.

Observer фильтрует **Studio PID** и фиксирует HWND, TID, класс, видимость, parent и owner, включая наблюдаемые скрытые и message-only окна. HWND отдельного PowerShell UIA-клиента в этот инвентарь не входят. Снимок **не атомарен с resource sample**, не перечисляет все USER objects и не доказывает причину изменения resource counters. Refusal или неполные/изменившиеся метаданные сохраняются как отказ; отсутствующие данные не заменяются нулём.

Оригинальный workload, warmup, thresholds и результат strict T34 остаются отдельными и неизменёнными. Эта карта не повышает FAIL до PASS.
