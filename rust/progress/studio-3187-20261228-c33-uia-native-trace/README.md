# C33: ограниченная трасса нативных UIA-интервалов

## Статус

Подготовлен диагностический эксперимент на базе `184964f340f5608f86881ef4fb67832cc28d716d`. Этот пакет содержит исходники и локальные проверки Rust; фактическое выполнение нового квалификатора и Studio в Windows ещё не подтверждено. Он не закрывает T34, полное ТЗ или физическую приёмку и не содержит предполагаемого исправления утечки.

Основание эксперимента — фактический C32 run `52393782721`, диагностическая ревизия `b176c45eca574c7c5308d798d01f2def12505da1`. В short 50 исходный строгий экран сравнил handles `264→275`, USER `14→15`, GDI `50→50`; в steady 1000 — `263→275`, `14→15`, `50→50`. Все захваченные C32 Thread references принадлежали наблюдаемому процессу и были живыми в момент захвата: 589 в short и 11653 в steady. Завершённых, чужих или неопределённых references в этих конкретных samples не было. Это не исключает промежуточные, не попавшие в samples объекты.

В short переход `after_new_client(25)→cycle(26)` дал ещё `+4 handles/+1 USER` при тех же захваченных Thread references, поколениях живых потоков и результатах GetGUIThreadInfo. Существующее сопоставление start PC с `combase`/`ntdll` не является стеком выделения или виновным callsite. Поэтому новый эксперимент наблюдает реальные границы вызовов UIA и наших COM callbacks, сохраняя исходный сценарий.

## Включение и жизненный цикл

Требуются одновременно Cargo feature `t34-native-trace`, `PN_T34_UIA_TRACE=1` и абсолютный новый файл `PN_T34_UIA_TRACE_FILE`. В обычной сборке без feature отсутствуют модуль, состояние, поля объектов и вызовы трассы. При feature с выключенным env Session не выделяет буферы, не открывает файл и не снимает native resource snapshots.

После создания обычного окна владельца Session заранее выделяет и заполняет heap-память: ring на 8192 записей, архив на 131072 spans и 16384 записи drain. В существующем внешнем UI pump ring копируется в этот архив порциями до 4096 записей. Во время workload нет записи трассы на диск. Единственный итоговый dump выполняется после `AppOwner::cleanup`; файл создаётся через `create_new`, затем flush и sync. Последующая RAII-очистка внешнего COM apartment и завершение процесса находятся за этой границей трассы.

COM callbacks записывают только значения фиксированного размера через атомики и заранее выделенную очередь. Трасса не создаёт worker, окно, message queue, real process/thread HANDLE, COM apartment или дополнительную owning COM reference. Для identity используются pseudo handles текущего процесса/потока. GetGuiResources вызывается только на уже существующем UI owner TID; фоновый callback получает kernel handle count и явные отсутствующие GUI validity bits.

При закрытии сначала прекращается admission, затем проверяется отсутствие leases. Незавершённые callbacks приводят к ограниченному удержанию состояния и ошибке полноты; их память не освобождается из-под выполняющегося callback. Все контекстные scalar IDs для Release снимаются до `fetch_sub`; после уничтожения последнего Object/Bridge используется только собственный Span.

## Что фиксируется

Каждый span имеет ID, parent ID, actual invoking TID и creation FILETIME, object ID, ticket serial, HWND, owner TID, site, scalar argument/result и before/after snapshots. Для AddRef/Release `ref_before` — действительное старое значение того же атомарного `fetch_add/sub`, а не отдельный load.

| Site | Наблюдаемая граница |
| --- | --- |
| 1 | UiaReturnRawElementProvider при discovery |
| 2 | UiaHostProviderFromHwnd |
| 3 | UiaDisconnectProvider |
| 4 | Очистка window map через UiaReturnRawElementProvider(NULL) |
| 5–7 | UiaRaiseStructureChangedEvent, UiaRaiseAutomationEvent, UiaRaiseAutomationPropertyChangedEvent |
| 8–10 | AddRef, Release, QueryInterface основного собственного provider Object |
| 11 | Существующий deferred flush |
| 12 | UiaClientsAreListening |

QPC до операции снимается перед всеми pre-counter queries; QPC после операции — после всех post-counter queries. Это охватывает recorded callback, который целиком попал внутрь снятия счётчика. То же правило действует для preallocation и drain. GetLastError сохраняется. Потерянные записи, переполнение архива, незавершённые spans, отсутствующие identity/QPC/counters и перекрытия не становятся доказательством причинности.

Трасса охватывает перечисленные границы основного provider; она не заявляет полноту для TextRange AddRef/Release, внутренних объектов UIAutomationCore, системных host providers или асинхронной работы Windows. Даже неперекрывающийся recorded interval с изменением счётчика не доказывает, какой внутренний вызов выделил ресурс. Reader всегда оставляет `root_cause_proven=false` и `strict_t34_accepted=false`.

## Квалификатор и проверки

Точный ignored Windows test:

`win::accessibility::native_trace::tests::native_trace_exact_identity_resource_boundaries_and_cleanup`

Он требует нового абсолютного каталога `PN_T34_UIA_TRACE_QUALIFICATION_DIR`, сохраняет `uia-native-trace.jsonl` и `qualification-oracle.json`, а успешное выполнение печатает `PN_T34_NATIVE_TRACE_QUALIFIED version=1`.

Fixture сначала создаёт собственное STATIC окно и прогревает CreateMenu/DestroyMenu до всех измеряемых spans. Прямые независимые Win32 чтения PID/TID и process/thread FILETIME сверяются с header. Независимые counter reads проверяют фактические CreateEvent/CloseHandle (`+1/−1 handle`) и CreateMenu/DestroyMenu (`+1/−1 USER`); остальные счётчики должны сохраняться. Дополнительно проверяются LastError, env-off no-op, вложенный span и остановка admission при удержанном lease. Узкий ordering control проверяет охват активности внутри обоих counter queries. Новый Windows тест в этом локальном пакете только скомпилирован.

Локально выполнены:

- Пять portable controls точного `trace_queue.rs`: concurrent producers/drain, остановка admission с живыми leases, неполная публикация, явный overflow и повторное использование освобождённого slot.
- MSVC target Clippy Rust 1.88.0 для feature-enabled bin и tests с `-D warnings`, включая окончательные QPC и independent-oracle изменения.
- MSVC target Clippy для обычной сборки без default features с `-D warnings`. После этой проверки менялись только feature-gated `native_trace.rs` и его tests; обычный cfg graph не менялся.
- `cargo fmt --all -- --check` и `git diff --check`.

Исходный `diagnostic_close_cycles.py`, критерии `diagnostic_cycle_receipt.py` и прежние export/search helpers сохранены побайтно относительно base. Новый controller вызывает исходный short 50 с прежними owner guards и пределом 180 секунд. Его исходный строгий отказ сохраняется отдельно от разбора трассы. Ресурсы и производительность instrumented executable нельзя принять за production T34 PASS.

Workflow `.github/workflows/pianino-t34-uia-native-trace.yml` отдельно выполняет обычные native accessibility tests без feature, exact Cargo-built qualification, обе отключённые стороны dual opt-in и один instrumented short50. Независимый Linux readback связывает исходники, бинарники и raw records; оригинальный строгий экран остаётся отдельным шагом.

Время controller phase hook фиксируется **после** прежнего снятия resource sample: оно обозначает место hook в последовательности, а не точные границы предшествовавших counter queries. По одному такому timestamp нельзя приписать sample delta конкретному span. Время UIA command и snapshots самого native span охватывает соответствующие операции непосредственно.

Reader дополнительно проверен 34 Python controls: неизвестная/неполная identity, утраченные spans, вложенность и конкуренция, недоступные QPC/counters, равные clock ticks, повторный ID, actual atomic reference count, четыре независимые primitive boundaries и единственный фактически сохранённый Cargo test artifact. Ни синтетические controls, ни успешная компиляция не заменяют Windows qualification.

`local.json` перечисляет точные Rust source hashes и локальные проверки. `local-rust-evidence.zip` содержит эти исходники, первичные compiler/control logs и данный README; `local-rust-evidence.zip.sha256` фиксирует архив. Native Windows evidence появится отдельным immutable пакетом после фактического CI.
