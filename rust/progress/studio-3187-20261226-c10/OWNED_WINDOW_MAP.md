# T34: карта владельцев наблюдаемых HWND

Дата проверки: **26 декабря 2026, Europe/Moscow**. Карта исходников дополнена завершённым native capture: **после первого закрытия во всех последующих снимках сохраняются те же шесть HWND, но строгие T34 50/1000 остаются FAIL**. Владелец роста USER objects или kernel handles этими данными не установлен.

Исходная карта создателей проверена на `84d8b5072b078e9869a4c93c097dd7559ea63776`. Фактическое наблюдение относится к опубликованному `a059fca959a9a61d6ad51449a8a319355d0b9dbf`, tree `b9be178224e7fbfeb927b293f81ed022d074010d`, [T34 run 51996446540](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51996446540). Точные исходники, артефакты, журналы и результаты независимых readers закреплены в [owned-window-t34.json](owned-window-t34.json); карта не заменяет эту привязку.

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

## Фактические HWND в a059

Отдельный диагностический запуск использовал **тот же Portable и EXE из short-артефакта того же run, без повторной сборки**. EXE: 13 701 120 байт, SHA-256 `d51585e4a208496b33f88ae86c5e2a6a00630ab37fee2893f868a0880134960c`. Все 50 циклов завершены; приняты **54 из 54** наблюдений, отказов 0. Native, detached Linux и независимый локальный sidecar readers дали одинаковый результат PASS. Это результат проверки метаданных; исходный ресурсный результат этого запуска остаётся FAIL.

Первый снимок Studio PID **1488** содержал 36 HWND: главный Studio, Diagnostics, его 29 детей и пять служебных окон. После первого закрытия исчезли Diagnostics HWND **131558** и все 29 детей. Единственное другое изменение — owner существующего `IME` HWND сменился с диалога 131558 на Studio 196928.

Во всех **53 последующих снимках** приведённые ниже метаданные совпадают. Это включает переход после цикла 25: старый UIA PID 1044 → отсутствие клиента → новый UIA PID 5544, а также окончательный выход второго клиента. Все шесть HWND принадлежат Studio PID 1488 и UI TID **1364**.

| Фактический класс | HWND | Parent HWND | Owner HWND | Видимость |
| --- | ---: | ---: | ---: | --- |
| `MSCTFIME UI` | 131224 | 65552 | 131576 | Скрыт |
| `IME` | 131576 | 65552 | 196928 | Скрыт |
| `Pianino.Neon.Preview.M1` | 196928 | 65552 | 0 | Видим |
| `SystemUserAdapterWindowClass` | 197052 | 65554 | 0 | Скрыт |
| `CicMarshalWndClass` | 197110 | 65554 | 0 | Скрыт |
| `OleMainThreadWndClass` | 262700 | 65554 | 0 | Скрыт |

Названия служебных классов и общий TID не устанавливают создавший их модуль. Сохранённые поля не содержат стека создания. Условные продуктовые Toast, Center, Settings и HUD из карты выше в этом capture отсутствуют.

## Неизменённый строгий ресурсный результат

Здесь указаны исходные медианы после прежнего warmup из трёх циклов. Количество циклов, thresholds и расчёт ресурсов не изменялись.

| Запуск | Завершено | Handles: baseline → final | GDI | USER objects | Рост private bytes | Strict |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Оригинальный short, два UIA-клиента | 50/50 | 263 → 277 | 53 → 53 | 14 → 15 | +0,9573% | **FAIL** |
| Оригинальный steady, один UIA-клиент | 1000/1000 | 262 → 268 | 51 → 51 | 14 → 14 | +6,8226% | **FAIL** |
| Отдельный owned-window trace | 50/50 | 264 → 277 | 51 → 51 | 14 → 15 | +0,9882% | **FAIL** |

Во всех сохранённых post-close samples оригинальных запусков собственные provider counters сбалансированы: `created − dropped = registry = 17`, `disconnected = dropped`, `retired = 0`, ошибок отключения нет. Этот факт и отсутствие накопления наблюдаемых HWND ограничивают возможные объяснения, но не определяют владельца изменения общих ресурсов. В частности, USER +1 нельзя приписать `IME`, `OleMainThreadWndClass` или другому классу из таблицы.

## Границы сопоставления observer и ресурсов

`rust/baseline/tools/diagnostic_window_trace.py` делает отдельные read-only снимки после последнего сохранённого resource sample / до следующей команды. Первый ключ 0 содержит живой Diagnostics; последующие снимки после закрытия отделяют исчезнувшие диалог и детей от сохраняющихся HWND. В short отдельно зафиксированы переходы после цикла 25 между старым UIA PID, отсутствием клиента и новым UIA PID, а также финальный выход клиента.

Observer фильтрует **Studio PID** и фиксирует HWND, TID, класс, видимость, parent и owner, включая наблюдаемые скрытые и message-only окна. HWND отдельного PowerShell UIA-клиента в этот инвентарь не входят. Снимок **не атомарен с resource sample**, не перечисляет все USER objects и не доказывает причину изменения resource counters. Refusal или неполные/изменившиеся метаданные сохраняются как отказ; отсутствующие данные не заменяются нулём.

Оригинальный workload, warmup, thresholds и результат strict T34 остаются отдельными и неизменёнными. Эта карта не повышает FAIL до PASS.

Смежный основной a059 run и различие между выполненным native маршрутом и строгим readback описаны в [PLAYLIST_ACCESSIBILITY.md](PLAYLIST_ACCESSIBILITY.md) и [playlist-ci.json](playlist-ci.json). Успех этих продуктовых маршрутов не закрывает T34.

Исторический `attribution.source_map` в первоначальном T34-отчёте закреплял версию этой карты до дополнения: 8979 байт, SHA-256 `62f39d883c413e406c75fcf3cc4972c7bf5b3fc206d00f2a6336026b4e1009d9`. Её исходные байты сохранены в `/workspace/scratch/50d4dc963582/c10-validation/owned-window-t34-51996446540/OWNED_WINDOW_MAP-before-final-a059.md`; настоящая редакция добавляет итоговые факты, не заменяя исходные evidence.
