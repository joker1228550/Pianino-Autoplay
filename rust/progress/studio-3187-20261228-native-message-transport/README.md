# C30: ограниченный диагностический транспорт собственного окна

## Исходные фактические отказы

На `fe7b0b744180a971f2faf53d315f03aec8a47d56`:

- [Learning 52369172758](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52369172758),
  job `161980606375`: первый запрос `metric(695)` при ожидании исходного
  документа завершился нулевым результатом `SendMessageTimeoutW(0x8152)`.
  Обычный Learning-маршрут ещё не выполнялся.
- [M0 52369173481](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52369173481),
  job `161980608772`: capture `primary_preview_snapshot_0` остановился на
  `SendMessageTimeoutW(0x815a)`; диагностическое чтение отказа тоже вернуло
  ошибку. `child_exit_code=null`. Portable и финальная приёмка этого
  состава не подтверждены.

Исходные фрагменты native-журнала:

```text
Learning: learning_entry_window.py:115 -> desktop_settings_window.py:116
 -> wait(initial document, 20) -> metric(695)
 -> browser_window.py:255 SendMessageTimeoutW(flags=0x2, timeout=1500)
ValueError: owned window message timed out: 0x8152

M0: draft_transfer_window.py:259 -> frame -> desktop_settings_window.py:145
PIANINO_DRAFT_TRANSFER_FAILURE:
  step=primary_preview_snapshot_0
  expected={850:1,851:1,852:0,853:1,854:0,855:0}
  error=ValueError: owned window message timed out: 0x815a
  child_exit_code=null
  readback_error=owned window message timed out: 0x8152
```

Старый wrapper называл любое нулевое возвращаемое значение «timed out» и
не сохранял `GetLastError`. Поэтому эти логи доказывают отказ транспорта,
но не различают `ERROR_TIMEOUT`, уничтожение окна и общий отказ API.
[Контракт Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendmessagetimeoutw)
требует сначала очистить LastError: при нулевом результате API может
не записать новый код ошибки. Отсутствующий код нельзя считать timeout.

## Изменения

`Win32.message` очищает LastError перед единственным native send и сохраняет
точные HWND/message/параметры, лимит и код Win32 в `WindowMessageError`.
Повторно отправляется только явно подтверждённое чтение с `ERROR_TIMEOUT`
1460. Обычные action-команды остаются одиночными.
`user32` уже загружается через `ctypes.WinDLL(..., use_last_error=True)`;
проверяется именно сохранённый ctypes код последнего вызова.

Внутри существующего `Proof.wait` допускаются максимум три отправки одного
диагностического чтения `0x8152`/`0x8153` с нулевым selector. Исходный
deadline ожидания не начинается заново: каждый send ограничен оставшимся
временем и прежними 1500 мс. Проверяется исходный живой PID/TID/HWND и класс
главного окна до и после ответа; смена владельца, другой Win32-код и
исчерпание бюджета завершают проверку отказом. Успех после deadline также
не принимается. Предикат ожидания при transport-retry не выполняется
заново. Ограниченный журнал сохраняет каждый отказ и факт новой отправки.

Чтения вне wait сохраняют прежнюю единственную отправку. Вызовы с ненулевым
selector исключены: в частности, `metric(690, 1)` действительно освобождает
loader hold и не является чтением.

Просмотрены все ветви обоих диагностических сообщений в `win.rs` и
`win/document/loading.rs`, включая вызываемые read-only metric handlers.
`0x8152` читает загрузку, транспорт, разбор, HUD, библиотеку, перенос,
редактор и счётчики UIA. При `part=0` ветка освобождения loader отсутствует.
`0x8153` читает MIDI-rehearsal (`key<80`), Sound (`80..99`), Game и P09
(`key>=100`): обработчики принимают `&self`/`&App`, не выдают клавиши,
не запускают звук и не выполняют UI actions. Фикстурный MIDI action имеет
другой номер `0x8154`, а capture — `0x815a`; оба исключены из read-retry.

Capture `0x815a` создаёт файлы через `create_new` внутри владельца. Его
нельзя повторять после timeout: первая команда уже могла выполниться.
Теперь одна команда имеет отдельный ограниченный transport budget 8000 мс
для завершения owner-thread raster/file work. Требуются исходный native
ответ `1`, тот же владелец, новые полные и побайтно равные direct/submitted
кадры. Наличие файлов после timeout или native отказа не превращается в
успешный capture. Журнал сохраняет одну команду, её actual result, Win32
ошибку и длительность. Музыкальные deadlines и функциональные пороги
продукта не изменены.
Восемь секунд соответствуют уже действующему общему readiness budget
`Proof.wait(seconds=8)` и дают один конечный интервал диагностической
операции; это не измеренный «достаточный для всех машин» срок, не ускорение
продукта и не прохождение latency/resource критерия T34.

## Локальная проверка

- `test_native_message_transport.py`: **20 PASS**. Проверены достоверный
  код ошибки, три попытки, неизменность deadline, чужое/погибшее окно,
  смена TID, поздний успех, action/hold без повторов и отказ принять
  capture-файлы без исходного native completion.
- `test_owner_snapshot.py`: **5 PASS**, прежние строгие UIA-контроли.
- `test_studio_tab_focus.py`: **4 PASS**, прежняя нативная навигация.
- `catalog_transfer_tests.py`: **59 PASS**, соседние сценарии переноса и
  ожидания фактических результатов.
- `draft_transfer_receipt.py --self-test`: **2 положительных проекта,
  8 отрицательных и 14 bootstrap-контролей**, native acceptance false.
- `git diff --check`: PASS.

Это локальные controls с подставленными API-ответами. Фактический Windows
прогон исправленного состава и устранение двух исходных отказов ещё
требуют подтверждения. Отказы старого состава сохранены; финальный M0,
T34, физическое исполнение и всё ТЗ не объявлены завершёнными.
