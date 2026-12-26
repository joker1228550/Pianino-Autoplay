# MIDI-only: owned-process native probe

`assist_native_probe.exe <fresh-absolute-output-directory>` сначала исполняет
прежний набор Assist и сохраняет прежний `assist-native.json`. После его успеха
отдельный модуль `assist_native_probe/midi.rs` запускает настоящий
`midi_only_live::Job` на тех же двух принадлежащих probe дочерних окнах.
Ошибка MIDI-сценария завершает общий executable с ненулевым exit code.

MIDI сохраняет собственный `midi-native.json`, schema
`pianino-midi-native-probe-v1`. Диагностические lease находятся отдельно:
`midi/<case>/active-session.p09`. Одноимённые Assist cases и их квитанции
не заменяются. Запуск требует нового абсолютного каталога.

## Оригинальная синтетическая партия

В исходном MIDI две изолированные ноты: C4 в 0 мс и D4 в 1600 мс. Подготовка
использует Virtual layout, Tempo Keep, Profile Preparation, отключённое
заполнение и ManualTiming: hold 500 мс, modifier lead 2 мс, max notes per burst
128, burst gap 2 мс. Исходный MIDI имеет PPQ 500 и стандартный темп
500000 мкс на долю. Это специально созданные технические ноты.

Production `KeyPlan::prepare_midi_only` обязан дать ровно следующую шкалу
при 44100 кадрах/с; изменение плана требует пересмотра независимого reader.

| Кадр | Scan | Событие |
| ---: | ---: | --- |
| 0 | 20 | Down |
| 22050 | 20 | Up |
| 70560 | 21 | Down |
| 92610 | 21 | Up |

Длительность равна 92611 кадрам, total — 4. Fixture JSON содержит только
`music_scans:[20,21]`, `plan_total:4`, `duration:92611`, `hold_ms:500`.
Разрешённый production budget опоздания — 90 мс; `deadline_failed` обязан
оставаться false, максимальное отставание — не более 3969 кадров.

## Сценарии

| Case | Действие | Требуемый итог |
| --- | --- | --- |
| `pause-seek-complete` | Start, наблюдаемый Down, Pause, ожидание 120 мс, явный SeekBackward в 0, Resume | Completed после фактического FINAL и join |
| `stop-owned-key` | Stop после наблюдаемого Down | Чистый Stopped, completed=false |
| `drop-owned-key` | Drop после наблюдаемого Down | Drop возвращается после coordinator join; чистый Stopped |
| `focus-loss` | Передача foreground второму собственному процессу после Down | Реальная ошибка фокуса сохраняется; очистка подтверждается отдельно |
| `stop-before-start` | Stop в AwaitingStart | Нет Playing, событий и timing; помощник завершён чисто |

Для Pause отдельно снимаются Paused до seek, Paused с фактическим frame=0 после
seek и Playing после Resume. Команда seek должна изменить command ticket;
старый ticket не переигрывается. В течение ожидания на Pause frame и число
событий не изменяются. Seek в паузе также не посылает клавиш. Временная шкала
до seek положительна, после seek точно нулевая.

Нормальный сценарий имеет 3 Down и 3 Up: первая атака и её Pause Up, затем
явно переигранная после seek первая нота и вторая нота. Scheduler counters:
total=4, processed=4, delivered=5, restored=0, skipped=0. Pause Up не входит
в delivered. Эта арифметика проверена отдельным переносимым вызовом реальных
KeyPlan/Ledger/Transport; он не является доказательством Windows ввода.

## Независимые факты завершения

Каждый успешный case требует Closed, `cleanup_confirmed`, реальный
`helper_keys_clean`, успешный `helper_final_ack`, завершённый `worker_joined`,
пустые receiver ledgers и отдельную глобальную проверку all-up.
`completed=true` разрешён только нормальному исполнению после всех барьеров.

Поток сырых событий содержит локальную sequence, physical scan, Down/Up,
`extra` и QPC в единицах 100 нс. Production SendInput использует `extra=0`.
Observer fixture имеет отдельный TAG; он не переносится в production ради
прохождения probe. Down допускается только в выбранном окне. В focus-loss
второе собственное окно может принять исключительно cleanup Up. Объединённый
по QPC поток обязан иметь ровные пары Down→Up без повторного владения и
осиротевших Up; в остальных случаях alternate events пусты.

Сохранённый `result_error` совпадает с ошибкой конечного снимка. Недошедший
ACK, неподтверждённый FINAL, ложная очистка или потерянный worker не разрешают
успех, даже если клавиши уже выглядят отпущенными. Для прерванных активных
сценариев timing обязан содержать хотя бы один действительно принятый Down;
для Stop до Start timing отсутствует.

Независимый reader также требует нулевой кадр и отсутствие timing во всех
Preparing/AwaitingStart. Кадр не может уменьшаться между соседними снимками,
кроме единственного явно подтверждённого SeekBackward между двумя Paused.
В прерванных сценариях принятые Down обязаны совпадать с точным префиксом
исходной партии: первой остаётся scan 20; пропуск или повтор этой ноты
не допускается даже при сбалансированных Down/Up и успешном FINAL.

## Область доказательства

Probe запускает реальный координатор и независимый Windows helper, использует
настоящие окна и SendInput и затем сохраняет сырые наблюдения для отдельного
reader. Он не выбирает игру, не открывает вокальный тракт или аудиоустройство
и не подтверждает физическое музыкальное исполнение. Оба acceptance-поля
`physical_input_acceptance` и `real_game_acceptance` равны false.

MSVC compile/Clippy и переносимые проверки подтверждают код и арифметику.
Нативный PASS требует фактического Windows запуска, свежего artifact,
совпадающего source/invocation receipt и независимого строгого readback.
До такого запуска документация не объявляет Windows native PASS.
