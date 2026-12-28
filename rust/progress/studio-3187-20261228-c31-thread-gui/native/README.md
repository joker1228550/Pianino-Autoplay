# C31 — настоящие потоки, GUI-состояние и строгий T34

Проверен [run 52387935155](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52387935155),
commit `580668e2529ea6ed813ce27204d2e6a3ae1169cb`, tree
`1c5d45dc3d1c7ad4b24e307a36c2474bdc4071c8`.

**Обе нативные квалификации и независимое чтение обеих серий прошли.
Строгий T34 не прошёл в обоих режимах.** Первые отказы native находятся
в исходном `diagnostic_close_cycles.py` на прежнем resource gate; отказы
Linux readback — только в отдельном шаге прежнего строгого reader.
Наблюдатель не переклассифицирует эти отказы в приёмку.

Производственные Rust crates и исходная нагрузка относительно `a99f22cc`
не изменены. Этот блок добавляет наблюдение и не объявляет причину роста.

## Проверяемый итог

| Режим | Циклы / samples | Строгие handles | Строгие USER | GDI | Открыто / закрыто observer Thread handles | Максимум Close |
|---|---:|---:|---:|---:|---:|---:|
| short | 50 / 56 | 265 → 284, **+19** | 14 → 16, **+2** | 50 → 50 | 723 / 723 | 94 ms |
| steady | 1000 / 1003 | 263 → 274, **+11** | 14 → 15, **+1** | 50 → 50 | 9543 / 9543 | 110 ms |

Медианы вычислены прежним reader по циклам 4–6 и последним трём циклам.
Первый технический sample с открытой панелью не является этим baseline.
Private memory growth 1.266% / 6.951% остаётся в исходном 10% лимите.
Оба процесса Studio завершились с кодом 0, `cleanup_errors=[]`.
Все исходные owner/stale-close проверки выполнены: 5 / 100.

Завершение последнего UIA-клиента — отдельная граница:

| Режим | Handles перед → после client exit | USER перед → после |
|---|---:|---:|
| short | 284 → 280 | 16 → 16 |
| steady | 274 → 280 | 15 → 16 |

Оба executable Studio имеют SHA-256
`0d44a811ad6748c9a5a32248445b8952709309b829cfa2466389d0de14ee7d07`.
Новые числа не подменяют C28: run52296315634/47fd68f имел другие сохранённые
строгие результаты `+12/+1` short и `+5/+0` steady и другой executable.
Разница между запусками сама по себе не является сравнением исправлений
или производительности.

## Что квалифицировано в каждом Windows arm

Настоящий fixture создаёт два отдельных CreateThread entry points.
Наблюдатель видит их точные PID/TID/creation FILETIME и реальные start PCs,
а затем выполняются два вызова PeekMessageW, два завершения и close handles.
Численный Thread type 8 квалифицирован заново внутри каждого controller.

В обоих fixture наблюдается USER `1 → 2 → 3 → 2 → 1 → 1`.
В short kernel handle counts для первых пяти фаз — `63 → 65 → 67 → 65 → 63`.
Два явных thread handles fixture ещё удержаны в фазе `both-exited` и
закрываются только в терминальной `handles-closed`.
Во всех пяти фазах до/после внешнего observer sample counters совпадают.
Это контролируемое различие между состоянием очереди, завершением потока
и сроком жизни удержанного kernel reference.

Все 56/1003 thread snapshots и все 723/9543 thread rows имеют статус
`observed`. GUI query при отсутствии успешного результата всё равно
сохраняется как `unavailable`, а не доказательство отсутствия очереди.
Исходные resource counters совпали с brackets наблюдателя в 55/56 и
1002/1003 samples; исключение — начальный технический sample с панелью.
Медианное время нового thread sample 11.44 / 11.47 ms; максимум
237.58 / 62.04 ms. Эти числа описывают overhead данного наблюдения.

Все 1526 / 30976 WinEvents содержат только UI TID3032 / TID4580.
После первого закрытия в каждой серии сохраняются ровно шесть одинаковых
HWND; новые GUI-capable потоки не добавляют наблюдаемых HWND.

## Конкретные границы short

| Граница | Ресурсы | Наблюдаемый thread generation |
|---|---|---|
| before_exit25 → after_exit25 | +7 handles / +1 USER | новый TID828, birth134429666187351002, GUI success, ntdll.dll RVA46240 |
| after_exit25 → after_new_client25 | 0 handles / −1 USER | те же TID/birth/GUI строки |
| after_new_client25 → cycle26 | +4 handles / +1 USER | те же TID/birth/GUI строки |
| cycle30 → cycle31 | +7 handles / +1 USER | новый TID2292, birth134429666206047027, GUI success, combase.dll RVA876832 |

На первой границе UIA exit provider counters не меняются:
created849/dropped836/disconnected836, registry13, retired0, error0.
При cycle30→31 происходит обычное +33 created/+33 dropped/+33 disconnected;
registry13 и retired0 сохраняются. Оба новых поколения присутствуют в
последних трёх settled samples.

Падение и повторный рост USER между перезапуском клиента и первым циклом
происходят без изменения наблюдаемых поколений или GUI-структур. Поэтому
объяснение всего USER drift одним количеством GUI-потоков не доказано.

## Конкретные границы steady

| Граница | Ресурсы | Наблюдение |
|---|---|---|
| cycle134 → cycle135 | +6 handles / +1 USER | появился GUI TID3820, birth134429666509962840, combase.dll RVA876832 |
| cycle218 → cycle219 | +2 handles / 0 USER; Thread type +1 | нового живого TID не наблюдается |
| cycle289 → cycle290 | +2 handles / 0 USER; Thread type +1 | нового живого TID не наблюдается |
| cycle469 → cycle470 | −6 handles / −1 USER | TID3820 больше не перечислен |
| cycle828 → cycle829 | +6 handles / +1 USER | появился GUI TID5828, birth134429668475013404, тот же module/RVA |
| final client exit | +6 handles / +1 USER | появился GUI TID5568, birth134429668967485519, ntdll.dll RVA46240 |

Появление и исчезновение combase-mapped поколения сопровождаются
противоположными изменениями Thread +1, Event +3, Timer +1, IoCompletion +1
(названия основаны на текущей same-run calibration). Это совпавший набор
изменений, **не доказательство, что эти handles принадлежат этому thread**.

В baseline cycles4–6 перечислены 12 потоков, в final cycles998–1000 — 8.
При этом число Thread handles процесса выросло. Есть также исчезновения
ntdll-mapped TID без изменения handle histogram и появление TID7672 без
нового Thread handle. Значит, census живых потоков и таблица удержанных
Thread references отвечают на разные вопросы.

В последнем цикле created33024/dropped33011/disconnected33011,
registry13, retired0, disconnect_failed0, last_error0. Эти счётчики относятся
к provider instances, а не к полной статистике всех внешних COM references.

## Следующий согласованный диагностический эксперимент

Нужно сопоставить **конкретные Thread handles в таблице Studio** с объектами,
на которые они ссылаются: PID/TID/creation FILETIME, signaled и exit FILETIME.
Так можно разделить живой собственный поток, удержанный завершённый поток
и reference потока другого PID. Это всё ещё не allocation call-site.

Отдельный C32 observer получает только bounded Thread entries из уже
используемого ProcessHandleInformation51, с новой same-run type qualification.
Для выбранного source handle он вызывает DuplicateHandle в собственный
controller с `QUERY_LIMITED_INFORMATION | SYNCHRONIZE` (0x00100800),
`bInheritHandle=false`, `options=0` и обязательным выходным handle.
Каждая копия закрывается в том же sample. Исходный handle Studio не закрывается,
потоки не приостанавливаются, DLL/сообщения не вводятся.

Флаг C31 `target_handle_duplication=false` нельзя молча сохранить в новом
scope: временный дополнительный reference — явный observer effect C32.
Нужны отдельные resource brackets, счётчики всех acquired/closed copies,
exact retained process generation и отказ при cleanup failure.

Сильная identity принадлежит captured duplicate. Численный source slot
не становится постоянным identity даже при совпавших таблицах до/после:
handle мог закрыться и переиспользоваться. Ошибки DuplicateHandle, смена
типа/владельца и недоступные сведения остаются unknown/unavailable.
Для foreign-owner reference не читаются чужие GUI, модули или память.

Нативная квалификация должна использовать уже имеющиеся fixture phases:
два живых source handles → один/оба thread завершены при удержанных handles
→ exact close. Она сверяет actual native TID/birth/exit со captured objects
и изменение counters до/после наблюдения. Дополнительные tests должны
отвергать переименование source slot в identity, закрытие target handle,
эскалацию прав, неполные/чужие/переиспользованные строки и утечку copies.

Новый Windows run C32 ещё не выполнен. После review и controls этот observer
можно добавить к прежним 50/1000 ресурсным hooks без изменения workload,
таймаутов, warmup или критериев. Product change допустим только после
выявления конкретного дефекта владения.

## Файлы и воспроизводимость

- `native-summary.json`: общий итог, статусы jobs/steps и строгие критерии.
- `short-native-findings.json`, `steady-native-findings.json`: полные
  наблюдаемые границы с providers, успешными native-return actions,
  точными поколениями и исходными strict-median samples.
- `short-readback/`, `steady-readback/`: независимый повторный readback.
  В обоих случаях оба JSON точно совпадают с опубликованным Linux result.
- `artifacts.json` и четыре `*-integrity.json`: опубликованные IDs, размеры,
  SHA-256 и проверка ZIP CRC. Четыре исходных ZIP сохранены без изменений.
- `source-binding.json`: сравнение десяти observer/source/workflow файлов
  с exact commit; `source-and-proof-manifest.json` дополняет freeze.
- native/readback/controls job logs сохранены отдельно.

`c31-evidence-index.zip` содержит компактные JSON/readbacks/logs и этот текст.
`c31-native-artifacts.zip` содержит четыре исходных Actions ZIP и их integrity
receipts. Они не заменяют строгий FAIL или физическую приёмку.

## API-контракты следующего шага

- [DuplicateHandle](https://learn.microsoft.com/en-us/windows/win32/api/handleapi/nf-handleapi-duplicatehandle):
  поддерживает Thread; PROCESS_DUP_HANDLE нужен для source/receiver; копия
  ссылается на тот же объект; CLOSE_SOURCE закрывает исходный handle даже
  при ошибке и поэтому запрещён в observer.
- [GetThreadId](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getthreadid):
  достаточно QUERY_INFORMATION или QUERY_LIMITED_INFORMATION; числовой TID
  гарантированно уникален только до завершения потока.
- [GetThreadTimes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getthreadtimes):
  exit FILETIME живого потока неопределён и читается как exit лишь после
  подтверждённого signaled состояния того же retained object.
