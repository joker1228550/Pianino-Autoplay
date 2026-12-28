# C32 · удерживаемые Thread references

28 декабря 2026, Europe/Moscow. Изолированная основа:
`580668e2529ea6ed813ce27204d2e6a3ae1169cb`.

Статус: диагностический код и локальные controls подготовлены; новая
Windows-квалификация ещё не выполнена. Производственные crates,
неизменённый Rust fixture и исходные strict T34 readers не редактировались.

## Почему нужен этот эксперимент

В настоящем C31 [run 52387935155](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52387935155)
обе квалификации и source-bound readbacks прошли; строгие 50/1000 gates
остались FAIL. Short дал 265→284 handles и USER 14→16, steady — 263→274
и USER 14→15. Последний client exit измерен отдельно.

В steady между baseline cycles 4–6 и final cycles 998–1000 число перечисленных
живых потоков уменьшилось с 12 до 8. При cycle 218→219 и cycle 289→290 число
Thread handles увеличилось без нового живого TID. На других границах TID
исчезали без изменения handle histogram. Для type8 название Thread теперь
квалифицировано в каждом конкретном C31 Windows arm, но численный handle
count не равен числу живых потоков.

Provider instances оставались сбалансированы: registry 13 / retired 0,
disconnect_failed 0. Новые GUI-capable поколения с адресами в combase/ntdll
совпали с некоторыми ресурсными переходами; start PC не является stack
allocation, caller или доказательством дефекта. Следующий полезный вопрос —
на какие конкретные объекты ссылаются удерживаемые Thread handles.

## Capture и границы утверждений

`diagnostic_thread_handles.py` сохраняет точный process handle Studio с
PID/creation FILETIME и проверенной image identity. Из bounded NT
ProcessHandleInformation51 выбираются только entries текущего qualified
Thread type. Другие объектные families, object names и kernel addresses
не читаются.

Для source slot выполняется DuplicateHandle в текущий controller:

- `dwDesiredAccess = QUERY_LIMITED_INFORMATION | SYNCHRONIZE` (0x00100800);
- `bInheritHandle = false`, `dwOptions = 0`, обязательный выходной handle;
- источник не закрывается; SAME_ACCESS/CLOSE_SOURCE не используются;
- каждая собственная копия закрывается внутри того же sample.

Вторая временная копия того же source slot сравнивается с первой через
`KernelBase.CompareObjectHandles`. Максимум две копии живут одновременно.
TRUE подтверждает одинаковый underlying object в двух моментах. Он не
доказывает непрерывное существование source slot. FALSE или ошибка остаются
`changed_or_unavailable`, без ранее считанных identity/GUI данных.

Для собственного thread читаются PID/TID/creation FILETIME, signaled и
exit FILETIME. GetGUIThreadInfo вызывается только для собственного живого
thread. После сравнения object handles повторно проверяется та же retained
identity; при завершении прежние GUI-данные отбрасываются. Для уже exited
объекта GUI по числовому TID не запрашивается. Неопределённое exit-time живого
thread не сохраняется как exit.

Если reference указывает на thread другого процесса, сохраняется только
owner PID. Чужие процессы, TID/creation, GUI, модули или память не исследуются.
Это отдельный `foreign_owner`, а не собственный живой либо stale thread.

Повторная таблица показывает только те же/изменённые численные slot fields
или отсутствие slot в текущей Thread table. Никакой из этих вариантов
не повышается до постоянной identity. Повторное использование исходного
slot и arbitrary concurrency не объявляются нативно квалифицированными.

Новый scope явно содержит `target_handle_duplication=true`. Собственный
reference временно продлевает существование kernel object, что остаётся
ограничением наблюдения. Resource counts до/после, cumulative acquired/closed
copies и maximum simultaneous copies сохраняются. Cleanup failure не может
дать принятый readback. Ошибка закрытия журнала не пропускает обязательную
попытку закрытия собственного process handle; любая такая ошибка запрещает
успешный receipt.

## Настоящая квалификация перед Studio

Тот же controller сначала исполняет неизменённую C31 qualification. Затем
во втором serial процессе запускается тот же самый executable fixture,
с теми же исходниками, SHA-256 и протоколом:
`threads-ready → queue-a → queue-b → exit-a → both-exited → handles-closed`.

Первый probe получает две копии настоящего source A и копию source B,
удерживая одновременно максимум две. A/A должны сравниваться TRUE,
A/B — FALSE; PID/TID/birth каждого объекта сверяются с независимым native
stdout. Счётчики target до/после probe должны совпадать.

Все пять paused phases содержат оба точных native source handles. Во время
exit-a и both-exited они ещё удерживаются самим fixture: новый наблюдатель
должен увидеть actual exited objects, хотя Toolhelp может их не перечислять.
После terminal handles-closed живой процесс не предполагается. Нормальное
закрытие handles, exit0 и отсутствие cleanup errors обязательны.

Qualified Thread type перепроверяется по первому реальному source handle
именно второго fixture. Process generation этого процесса должна отличаться
от первого fixture, а controller PID/birth/nonce должны совпадать. Собственные
source copies между samples не удерживаются.

## Studio и независимое чтение

`ThreadHandleWindowCycles` наследует прежний `ThreadWindowCycles`. Новый hook
добавляется после прежних window и live-thread observations. Все 50/1000
циклов, 56/1003 phase records, warmup 3, client replacement, deadlines,
owner guards и критерии остаются исходными. Дополнительное наблюдение
не получает права менять strict failure.

`diagnostic_thread_handle_ownership.py` сначала читает C31 proof и обе
qualification receipts, затем проверяет новые bytes/source/session/process
и каждый исходный phase/resource sample. Summary разделяет own live,
own exited, retired during capture, foreign owner и unknown. Он сохраняет
исходные strict median source cycles и все изменившиеся observations.
Стабильные счётчики — подтверждённые brackets, не утверждение атомарности.

Следующее причинное заключение зависит от настоящих Windows результатов.
Обнаруженный retained exited reference будет фактом владения; происхождение
его allocation и ответственность конкретного call-site всё равно потребуют
дополнительного доказательства. Этот блок не закрывает T34 или полное ТЗ.

## Локальные проверки

- 20 новых controls: native argument contract, bounded table ABI, source-slot
  replacement, чужой owner, retirement в GUI и object-comparison границах,
  failure второго duplicate, cleanup обоих частичных references, source
  lifetime/GUI/native-oracle mismatch, изменённые права, scope overclaim,
  raw tampering, duplicate JSON, неправильный фазовый порядок и закрытие
  process handle при ошибке flush/close журнала.
- Прежние 17 thread, 10 window, 4 strict-cycle и 3 search controls проходят.
- AST пяти новых Python-модулей, YAML, точные Actions SHA, verification branch
  и отсутствие изменений tracked/product/strict sources проверены.
- Fixture SHA-256 остаётся
  `02b34718f7c87fcb7b41f5fbf15dfcff57d6d89e030acddfa2eea6ef70511b80`.
  Это тот же источник, который C31 уже собирал и запускал на Windows.
  Новые DuplicateHandle/CompareObjectHandles вызовы ещё требуют native run.

Workflow `.github/workflows/pianino-t34-thread-references.yml` выбирает
`verification/c32-thread-handles-20261228`, имеет собственную concurrency
group без отмены предыдущих jobs и сохраняет raw evidence при отказе.
Linux отдельно выполняет обе qualification readbacks, source reference
readback и прежний строгий resource gate.

## Первичные контракты

- [DuplicateHandle](https://learn.microsoft.com/en-us/windows/win32/api/handleapi/nf-handleapi-duplicatehandle)
- [CompareObjectHandles](https://learn.microsoft.com/en-us/windows/win32/api/handleapi/nf-handleapi-compareobjecthandles)
- [GetThreadId](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getthreadid)
- [GetThreadTimes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getthreadtimes)
- [Thread Security and Access Rights](https://learn.microsoft.com/en-us/windows/win32/procthread/thread-security-and-access-rights)

CompareObjectHandles поддерживается Windows10/Server2016+ и не требует
дополнительных object-specific прав. Новый capture не заменяет недоступный
результат другим API, guessed identity или повышенными разрешениями.
