# C31 · точные потоки и GUI-состояние в T34

28 декабря 2026, Europe/Moscow. Основа продукта:
`a99f22cc8a9f564f4229f5d0d4263c61ecf56e72`.

Статус этого блока: реализация диагностики, локальные отрицательные контроли
и проверка Windows ABI компилятором готовы. Новый наблюдатель ещё требует
реального исполнения на Windows. Производственный код и строгий ресурсный
критерий не меняются; причина роста ресурсов не установлена.

## Что действительно показывают свежие сохранённые данные

Получены оба native ZIP и оба независимых readback ZIP
[run 52296315634](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52296315634),
commit `47fd68f1ad75e512aee2a7c7acfc02b4cec8e724`. Проверены опубликованные
Actions размеры, SHA-256 и CRC каждого ZIP. Неизменённый
`diagnostic_window_ownership.py` повторно прочитал обе серии; полученные
JSON полностью равны опубликованным readback. Исходные `strict_screen_passed`
в обоих случаях остаются `false`.

| Строгое сравнение медиан после исходных трёх warmup-циклов | Циклы | Handles до → после | USER до → после | GDI |
|---|---:|---:|---:|---:|
| short | 50 | 263 → 275 | 14 → 15 | 50 → 50 |
| steady | 1000 | 263 → 268 | 14 → 14 | 50 → 50 |

Это отдельные результаты: новый steady сохранил рост handles на 5, но его
конечная медиана USER вернулась к 14. Историческое измерение `+12 / +1`
не следует переносить на оба режима этого запуска.

**Последующее завершение клиента — другая граница.** В short оно изменило
275 → 271 handles при неизменном USER 15. В steady — 268 → 274 handles
и USER 14 → 15. Эти значения не подставляются вместо строгих медиан.
Первый технический sample `262 handles / 48 USER` ещё содержит открытую
панель диагностики и также не является baseline строгого сравнения.

В short при первой замене клиента `before_exit → after_exit` наблюдались
264 → 271 handles и USER 14 → 15, без изменения providers и шести окон.
После подготовки следующего клиента USER вернулся к 14 при тех же kernel
type counts; после его первого цикла вырос до 15 без нового изменения
численного type 8. Значит, даже связь каждого `USER +1` с новым kernel
handle type 8 пока не следует из этих данных.

В steady наблюдались следующие различающие переходы:

| Граница циклов | Handles | USER | Численный type 8 |
|---|---:|---:|---:|
| 24 → 25 | +7 | +1 | +1 |
| 198 → 199 | +2 | 0 | +1 |
| 214 → 215 | −6 | −1 | −1 |
| 268 → 269 | +2 | 0 | +1 |
| 377 → 378 | +6 | +1 | +1 |
| 409 → 410 | −2 | 0 | −1 |
| 837 → 838 | −2 | 0 | −1 |
| 994 → 995 | −6 | −1 | −1 |

Называть старый численный type 8 типом Thread без квалификации в той же
среде нельзя. Все 1526 window events short содержат TID 4012; все 30976
events steady — TID 2284. Перечисленные HWND принадлежат тем же UI-потокам.
Это наблюдение окон, а не список всех потоков. Полные TID, время создания,
адреса запуска и GUI-состояние остальных потоков в этих артефактах отсутствуют.

Отдельно проверены native и readback ZIP
[C29 run 52309729640](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52309729640),
commit `036005d7263c97deeee3e95e9c37dfca805ebd2e`. Квалифицированы 12
сериализованных вызовов четырёх API меню/акселераторов, пять объектов и их
освобождение. В настоящем fixture после освобождения объектов USER равен 3,
после join двух owner threads — 1. До исходного ready оба потока вызывали
`PeekMessageW`. Это обосновывает новый контроль состояния потока, но не
доказывает, какой объект или вызов увеличивает USER Studio. C29 не
квалифицировал произвольный параллельный поток вызовов, kernel allocator
или повторное использование численных handles.

Метаданные шести ZIP, точные пересчитанные readbacks и извлечённые
переходы сохранены рядом. Полные исходные ZIP не перепакованы; во время
разработки они находятся во внешнем `t34-evidence-20261228` scratch.

## Новый различающий эксперимент

`diagnostic_threads.py` перечисляет потоки Toolhelp и фильтрует owner PID
до `OpenThread`. Для выбранного TID он открывает собственный handle с
QUERY_INFORMATION и SYNCHRONIZE, проверяет реальный PID/TID, creation
FILETIME и состояние `WaitForSingleObject(handle, 0)`. Только после этого
читает start PC и `GetGUIThreadInfo` с точным ненулевым TID. После запросов
он снова проверяет идентичность и liveness того же retained handle.

Thread handle закрывается в том же sample. Между samples сохраняются
только значения `(TID, creation FILETIME)`. Наблюдатель не продлевает
существование объектов завершившихся потоков на весь T34 сценарий.
Исчезновение между снимками называется `disappeared`, а не доказанным exit.
Если поток завершился внутри sample, предыдущие GUI/start сведения не
используются как сведения о живом потоке. Exit FILETIME читается повторно
только после signaled; неопределённое значение живого потока не используется.

Start PC получен динамически разрешённым `NtQueryInformationThread`, class 9.
Toolhelp module snapshots до и после связывают его с наблюдаемым диапазоном
и RVA. Для соответствующего файла сохраняется disk SHA-256. Это **отображение
адреса в модуль во время capture**, а не allocation stack, creator callsite
или подтверждение всех загруженных байтов. Изменившийся/неразрешённый
диапазон остаётся `unavailable`; ближайшие export-имена не используются.

`GetGUIThreadInfo` success подтверждает наблюдаемое GUI-состояние.
Failure сохраняет `GetLastError` и состояние `unavailable`: вне контролируемого
fixture оно не объявляется доказательством отсутствия input queue.
Чтение числовых HWND в GUI-структуре не сопровождается чтением чужих окон.
Наблюдатель не приостанавливает потоки, не посылает сообщений Studio,
не внедряет DLL, не дублирует target handles и не создаёт дополнительных
UIA-запросов.

В каждом sample сохранены исходный resource sample и отдельные счётчики
до/после наблюдения. `stable_counter_brackets` требует совпадения всех трёх
наборов. Неатомарность перечисления, unavailable observations и возможность
пропустить краткоживущий поток остаются явными ограничениями. Новый
`perf_counter_ns` используется только внутри собственного clock domain;
он не сравнивается напрямую с WinEvent timestamps.

## Квалификация в том же запуске

`t34_thread_fixture.rs` создаёт два настоящих потока через разные
`CreateThread` entry points. Он удерживает их собственные handles и
контексты до join. Main заранее имеет очередь; worker threads вызывают
`PeekMessageW` только по явным serial-командам. Native stdout сообщает
фактические TID, creation FILETIME, адреса entry functions, worker lane/TID,
результаты Peek, queue/exit состояния и USER count.

Пять команд `next` образуют фиксированную последовательность:
`threads-ready → queue-a → queue-b → exit-a → both-exited → handles-closed`.
Первые пять фаз имеют настоящий внешний sample. Последняя — native
подтверждение close и нормальный process exit; после неё живой процесс
не предполагается. Перед каждым шагом проверяется наблюдаемая identity,
PC сравнивается с настоящим указателем, а GUI transition — с выполненным
worker действием. Повторное чтение само по себе не должно менять USER
count; все объекты fixture возвращаются к исходному USER baseline.

Тот же Python controller сначала квалифицируется, затем запускает Studio.
Его PID, creation FILETIME и nonce связывают обе части. Существующий
`calibrate_known_types()` измеряет типы собственных известных handles;
отдельный read-only процессный снимок проверяет Thread type по реальному
`CreateThread` handle fixture. Старые численные type indexes не переносятся
в новый запуск.

`ThreadWindowCycles` наследует исходный `WindowCycles/Cycles`. Добавляется
только наблюдение после существующих resource hooks. Сохраняются все
56/1003 фаз, 50/1000 циклов, первый UIA-клиент и его исходная замена,
settle/warmup/deadlines, owner guards, чистый выход и прежний strict reader.
Обработка исходного strict FAIL не перехватывает его как успешный результат.

## Проверка и публикация

- 17 новых capture/reader controls проверяют чужой PID до metadata,
  смену TID/creation identity, retirement race, неопределённый live exit-time,
  ошибку GUI, изменение module mapping, незакрытый handle, native oracle,
  фазовый порядок, неизменённые counters, повреждённые байты, duplicate JSON,
  чужой type-calibration input и превышение диагностических claims.
- Повторно выполняются неизменённые window, strict cycle и search controls.
- Rust 1.88.0, edition 2024, `x86_64-pc-windows-msvc`, `--emit=metadata -D warnings`
  и `rustfmt --check` для standalone fixture проходят. Это не Windows execution.
- AST пяти Python-модулей и YAML нового workflow проверены. Новый workflow
  выбирает `verification/c31-thread-ownership-20261228`, имеет отдельную
  concurrency group и не отменяет C30. Все Actions остаются закреплены SHA.

`.github/workflows/pianino-t34-thread-ownership.yml` сначала исполняет controls,
затем в каждом Windows arm собирает frozen fixture и текущий неизменённый
продукт. Квалификация выполняется в том же controller до Studio. Raw evidence
загружается и при отказе. Linux отдельно читает qualification и Studio phases,
после чего снова исполняет неизменённый строгий resource gate. Успех чтения
диагностики не переклассифицирует исходный strict FAIL.

Следующий продуктовый вывод требует настоящих новых thread/GUI observations
и установленной границы владения. Этот блок не закрывает T34, полный ТЗ
или аппаратную приёмку и не является производственным выпуском.

## Первичные API-контракты

- [GetGUIThreadInfo](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguithreadinfo)
- [GetThreadTimes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getthreadtimes)
- [CreateThread](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createthread)
- [GetProcessIdOfThread](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocessidofthread)
- [THREADENTRY32](https://learn.microsoft.com/en-us/windows/win32/api/tlhelp32/ns-tlhelp32-threadentry32)
- [NtQueryInformationThread](https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntqueryinformationthread)

Часть NT API является диагностической и может изменяться между версиями
Windows. Поэтому реальная same-run qualification обязательна; недоступность
или несогласованный native результат не заменяются предположением.

## Завершённый нативный цикл

[Фактические обе серии и независимый разбор](native/README.md),
[компактный результат](native/native-summary.json),
[сырые наблюдения](native/retained-observations.zip). Квалификация и readers
прошли, исходные strict gates остались FAIL; исправление причины не заявлено.
