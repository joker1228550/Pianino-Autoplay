# Assist: явная отмена, подтверждения и сохранение ошибок

26 декабря 2026, Europe/Moscow. Ремонт начат по фактическому отказу
`drop-owned-key` в [R2 run 51917573754](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51917573754),
source `2f480a95709a9d1f9f8efd24a66db80912836675`. Этот старый run остаётся
неуспешным. Его обычный UI, четыре предыдущих игровых сценария и нативные
ACK-тесты имеют собственные успешные результаты.

## Воспроизведённая причина

`BrokerInput::target_current` включал доступность helper. `Job::Drop` отзывал
её через Stop token между двумя проверками команды, хотя retained HWND и
foreground не менялись. Coordinator возвращал ошибку фокуса уже после
фактического освобождения клавиш и успешного FINAL.

Дословная исходная command-функция воспроизведена в отдельном portable RED:
отмена внутри чтения observer при неизменном foreground выдаёт тот же отказ.
Дополнительное review подтвердило аналогичные границы в prepare, Start,
Ledger, dispatch, Pause/Resume. Исправление одного bool-условия не покрывало
эти границы.

## Что изменено

`OperationError::{Cancelled, Fault}` проходит через внутренние операции
Assist. Только проверка explicit Stop перед новой операцией даёт Cancelled;
ошибки уже выполненного чтения observer, часов, физического конфликта,
канала и подтверждения остаются Fault. Прежние строковые API других режимов
сохранены как wrappers. Проверка реального окна отделена от helper eligibility.

Положительный Down записывается во владение до post-admission проверки.
Даже если она обнаружила Stop или потерю фокуса, принятая клавиша остаётся
известна очистке. Up доступен после отмены и не считается подтверждённым
по одному локальному флагу.

Helper различает ещё один подтверждённый race: уже поставленный в pipe Down
может поступить после cancel event. Отдельный `ACK_CANCELLED=2` разрешён
только для валидного, не отправленного Down, с нулевыми QPC/value и точными
session/sequence/key. Сохраняются первая причина остановки и набор held на
момент отмены. Invalid request, ранее удерживаемый тот же ключ, focus loss,
STALLED и send/release fault не получают нормальную cancellation-классификацию.

Client принимает этот код только при собственном explicit Stop и отсутствии
latched failure/STALLED/exit. Ответ не засчитывает Down, не завершает Up и
не подменяет FINISH/FINAL. Уже отправленный запрос ожидает точный ACK;
KEYS_CLEAN не позволяет перейти к следующему pending раньше времени.

## Дефекты, дополнительно закрытые при review

- Неудачный Up сохраняет held и снимает право на чистую отмену. Даже если
  следующий retry освободил клавишу, прежняя ошибка не стирается.
- Полученный STALLED мог скрыться за более поздним Stop и успешным FINAL.
  `final_supervision` проверяет latched watchdog после FINAL/shutdown observer,
  до передачи completed attempt. Cleanup может быть подтверждён, а результат
  исполнения при этом остаётся ошибочным. Уже существующий Err сохраняется.
- Положительный Down ACK мог предшествовать post-guard Cancelled, поэтому
  Driver ещё не увеличивал свой счётчик. Этот RED воспроизведён отдельно.
  Дополнительный счёт ведётся только внутри scheduled emit, для Err Down
  с переходом Ledger ownership `false → true`. Прямые cleanup/Pause Up,
  missing/rejected ACK и уже занятый ключ не прибавляются. Проверено значение
  счётчика и после finalization. Строгий native reader не менялся.

## Проверки компонентного исходника

Локальный компонентный commit — `19a6d78e15a108c761cca598143ceb12a76fe30b`,
база `9e61647cb04f165f7fc1873e1b80edd3f5eef924`. Он объединён с read-cancel
блоком; общая проверка и публикация относятся к следующему точному дереву.

| Проверка | Фактический результат |
|---|---|
| Переносимые acapella tests | 369 passed, 0 failed, 5 предусмотренных ignored |
| Production protocol на Linux через test-only include | 12 passed, входят в 369 |
| Exact Client/Shared/Frame и command harness | 13 passed; Win32 event заменён заглушкой |
| Linux strict Clippy, lib/tests | PASS |
| Windows/MSVC strict cross-Clippy, lib/tests/native probe | PASS; EXE не исполнялся локально |
| Форматирование, whitespace | PASS |
| Независимый полный review и follow-up scheduled counter | Без оставшихся блокеров |

[Индекс исходных логов с размерами/SHA256](evidence/drop-cancel/verification.json)
сохраняет RED command, RED counter, GREEN и ограничения harness. Эти результаты
не являются новым фактическим Windows прогоном.

Новый R2 workflow перед упаковкой исполняет полный
`acapella::input::supervisor::` и `acapella::assist_live::tests::` на Windows.
Включены реальные дочерние процессы без SendInput: отмена перед первым Down,
отмена с уже принятой клавишей, STALLED → поздний Cancel, обязательные FINAL
и clean exit. Затем отдельный native probe проверяет фактические события
на собственных target-процессах. Приёмка игры, физической клавиатуры/звука/VAC,
всего M0 и полного ТЗ этим блоком не объявляется.

## Фактическое Windows подтверждение объединённого исходника

Точный `4095bfac6c267e15bb57b992f5b920e7e35ed05b`, tree
`2b5f7a321fcb539fc85372296c127a91f9dae90e`, прошёл
[R2 run 51920851689](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51920851689).
В native job `160527486682` успешно исполнены **39 supervisor + 9 Assist live**
регрессий и все пять сценариев probe. Исправленный `drop-owned-key` имеет
`result_ok=true`, `error=null`, одну принятую scheduled edge, фактические
Down/Up, подтверждённые FINAL/cleanup/shutdown observer, нулевые held и
отпущенные глобальные клавиши. Drop не объявлен Completed. Настоящий focus
loss остался отказом; cleanup не стирает причину.

Обычный UI завершил 233 UIA-команды, 34 PNG и три штатных выхода.
Независимый Linux job `160529485777` прочитал тот же артефакт; его итог и
native readback совпали побайтно. Сохранены API metadata, raw native log,
точные имена исполненных тестов, первоначальный probe, visual review и
[индекс хешей](evidence/4095bf-ci/summary.json). Portable SHA256:
`895b203046a636b6d7736ba43db616d8f6752e346c8c70915896c0915ad27788`.

Это приёмка ограниченного R2 на собственных окнах Windows, без физической
клавиатуры, звука, кабеля или игровой среды. Общая Rust-матрица точного
4095bfa также завершилась **6/6 SUCCESS**. Её Windows job `160527486793`
исполнил те же 39 supervisor + 9 Assist live tests в debug и release,
а DIB-тест 96/120/144/192 DPI прошёл в обоих профилях.
[Исходные имена/времена и привязка raw log](evidence/4095bf-ci/windows-validation-summary.json)
сохранены отдельно. Последующие изменения библиотеки и обычного P09 этим
старшим исходником не проверены.
