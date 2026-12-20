# Recognition: передача готового результата и обновление очереди

## Граница результата

Исходный Windows Portable run `50675559941`, job `156369183995`, commit
`e8ff2553f0e67f61fad9674262c27dc403b0f54f` остаётся **FAIL**. Он обнаружил
производственную гонку между передачей готового результата в главное окно
и автоматическим обновлением списка при работе другой задачи. Исправление
не меняет время ожидания проверки и не меняет результат модели.

Повторное нативное исполнение исправления обязательно. GNU compile/Clippy
подтверждает компиляцию Windows-кода, но не заменяет выполнение Windows
окна, настоящего worker и отдельного проигрывателя.

## Сохранённые первичные данные

Артефакт GitHub Actions `17386376657`,
`windows-piano-proof-50675559941-1.zip`: **9 250 244 bytes**,
SHA-256 `a21fd57d11aefae1ee61d7a7ddce9386df84c1f3ef9286888fa6183113caa56f`.
Локальная сохранённая копия:
`/tmp/pianino-recognition-native-c-50675559941/`.

Сохранены исходный ZIP, полный job log, `recognition-options/failure.json`,
три настоящих PNG, UIA transcript, исходный snapshot очереди, job/outcome
manifests, detached export и immutable audition image. Все source bindings
из `failure.json` независимо сопоставлены с `git show` exact `e8ff2553`.

`failure.json`: 66 299 bytes,
SHA-256 `970405a8097d91d17f16f38f006d88fe9a9f7277a71930be2c2e96c9207bc234`.
Прежний настоящий P06 MIDI сохранился без изменений: 559 bytes,
SHA-256 `c9964dce68aa197d49202e4e5d3903f3e013832bdaba298bb87452db3defc424`.
Его job manifest имеет SHA-256
`fd69678e9776738ccfb69ec61ad63f1d43df34da4d96124b53bcbffec86ad9f4`,
result receipt —
`3ea253f3dd7808e91c894671c7ed28ab84c5d7ab6a5a6fee14a85730ffd81a96`.

Фактические наблюдения до отказа:

| Наблюдение | Время от начала proof | Собственный worker | Частный проигрыватель |
|---|---:|---:|---|
| `idle_playing` | 7 015 ms | отсутствует | Playing, frame 609 |
| `queued_blocked` | 7 015 ms | отсутствует | Playing; запуск тяжёлой задачи запрещён |
| `idle_stopped` | 7 265 ms | отсутствует | Stopped, frame 0; общий F4 принят |
| `worker_running` | 7 577 ms | PID 928, жив | Stopped |
| `ready_verified` | 7 780 ms | PID 928, жив | Stopped; другой Ready проверен |
| `ready_exported` | 8 030 ms | PID 928, жив | Stopped; detached export завершён |

Следующий Listen не дошёл до Playing; отображаемый статус остался
«Подготовка проверенного MIDI для прослушивания…». Проверка честно
закончилась ошибкой. Другая задача использует синтетическую запись для
проверки жизненного цикла; она не является эталоном качества модели.

## Причина и исправление

Завершившийся `Task::Open` публикует проверенный `Transfer` и ставит
сообщение `TRANSFER` главному окну. В старом коде этот же `tick` мог
запустить просроченный `Task::List`, потому что параллельный worker ещё
работает. Приёмник правильно требовал `panel.pending.is_none()` и
отказывал уже переданному результату. Завершение другого worker в том же
промежутке также могло сбросить `fresh`. Отказ приёмника оставлял прежний
статус подготовки. Сохранённая последовательность согласуется с этой
гонкой; новая детерминированная регрессия воспроизводит сам нарушенный
порядок внутри настоящего Windows `Panel::tick`.

Публикация transfer и приём владельцем теперь образуют короткую
последовательную операцию UI. Пока именно этот panel/owner имеет
непринятый handoff, очередной list, обработка завершения другого worker
и новые команды ждут его приёма. Выбор строки также временно закрыт.
Следующий timer после приёма возобновляет фоновую обработку.

Проверки owner, HWND, корня, выбранной попытки, проверенного receipt,
`pending`, `fresh` и epoch сохранены. Они вынесены в `accepts_transfer`
без расширения разрешённых состояний. `STOP_LISTEN` по-прежнему
обрабатывается **до** запрета новых команд и отзывает старый audition epoch.
Никакой отменённый transfer не получает право запустить звук.

Независимое чтение тех же шести фактических наблюдений обнаружило второе
несоответствие: Win32 `GW_OWNER` окна распознавания равнялся `0`, хотя
внутренний `Panel.owner` был главным окном. Строгий reader уже требовал
настоящего владельца, и это требование сохранено. Создание панели теперь
передаёт существующий `owner` в `CreateWindowExW`; отдельный запуск с
`owner = 0` остаётся отдельным окном. Общий короткий конструктор HWND
используется и production, и unit, который проверяет фактический
`GetWindow(GW_OWNER)` для обоих режимов на скрытых настоящих окнах.

Production change ограничен
`rust/crates/neon/src/win/recognition.rs`. D-изменения PNLEARN в этот repair
не входят. Отдельное исправление теста переименования очереди находится в
`rust/crates/neon/src/bin/profile/recognition_options_tests.rs`: оно
освобождает собственные Directory guards до проверки detached offline
результата; запрет Windows rename при живых guards сохранён и проверяется.

## Регрессия и обязательный следующий gate

Новый Windows unit
`win::recognition::tests::ready_handoff_survives_due_refresh_and_other_worker_completion_until_owner_accepts`
создаёт настоящие скрытые controls, использует штатные чтения пути и
выбора и два завершения Listen для Ready другой задачи с живым worker.
Между ними выполняется Stop. Просроченный poll принудительно ставится
до каждого `tick`; отдельно worker завершается в промежутке между
публикацией и приёмом. Проверяются сохранность transfer, отказ чужому
owner/receipt/stale freshness/epoch и возобновление List после приёма.
Worker в unit управляется ограниченным каналом; это тест порядка
событий, а не утверждение о выполненном inference или слышимом звуке.

В отдельной C revision требуются:

1. Обычная Rust Windows matrix, включая этот native unit.
2. Полный существующий `recognition_options_window.py` на настоящих
   application/companion: первый Listen, общий Stop, другой настоящий
   worker, Verify/Export/второй Listen/Pause/Resume/Stop/Open готового
   результата, отмена другой задачи, сохранённые receipts и независимый
   readback.
3. Успех нового run не меняет исходный FAIL и его сохранённые данные.

Проверки перед передачей repair:

- `rustfmt` для точного `recognition.rs` проходит.
- Общий Windows GNU Clippy завершён ресурсным `SIGKILL` на `neon --test`,
  без Rust diagnostics; это **не PASS**. Лог:
  `/tmp/pianino-local-bank-20261220/windows-clippy-final.log`.
- После последнего изменения unit использует исключительно новую
  уникальную временную директорию, созданную через `create_dir`, и
  проверяет `NotFound` для своего `absent-profile.exe`. Чужой существующий
  файл не используется. Cleanup удаляет только пустую свою директорию.
- Последующий общий однопоточный GNU Clippy прошёл за 1 минуту 16 секунд,
  лог `/tmp/pianino-local-bank-20261220/windows-clippy-coherent.log`.
- После уточнения настоящего HWND owner точный GNU Clippy
  `cargo clippy --frozen -p pianino-neon --target x86_64-pc-windows-gnu
  --bin pianino-neon --tests -- -D warnings` прошёл: exit 0, 59.60 s,
  `CARGO_BUILD_JOBS=1`, лог
  `/tmp/pianino-recognition-options-final/c-owner-gnu.log`.
  Windows исполнение принимается отдельно.
- Промежуточный native candidate `827fd513` сохраняется как superseded:
  его код ещё не содержал исправление HWND owner. Он не объявляется PASS.
  Исходный run остаётся FAIL; никакие результаты будущего run не заявлены
  заранее.
