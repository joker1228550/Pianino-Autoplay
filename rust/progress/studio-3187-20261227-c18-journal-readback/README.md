# C18 — ordinary journal PASS, diagnostic resource FAIL

**Обычный минутный smoke C18 прошёл; отдельный диагностический запуск
сохранил отказ ресурсного gate.** Исторические отказы C17 не изменены.
Причина прироста Event ещё не установлена. Нагрузка, warmup, ожидания и
пороги обоих сценариев остаются прежними.

Источник `7d3c58768120ac1e500627b89defa6282e3319e2`,
[run 52073868078](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52073868078).
Native-portable job `161015951372`; artifact `17962292911`, 103 028 762
bytes, SHA-256
`b38ca0fa38254008e532676ab9d6ab85058ead31d057347b4f0c69b2aa8ca5f0`.
Внутренний Portable: 31 162 772 bytes, SHA-256
`170e2367571308252161710148e28df680c4bc5a139cbd8bd934ff405d984790`.

## Наблюдения C18

| Измерение | Ordinary smoke | Diagnostic session |
| --- | ---: | ---: |
| Циклы / время | 12 / 60 015 ms | 12 / 60 016 ms |
| Clean exits | 1 | 1 |
| Private bytes: baseline → final | 52 645 888 → 52 584 448 | 52 645 888 → 52 584 448 |
| Handles: baseline → final | **268 → 268** | **264 → 266** |
| GDI: baseline → final | 78 → 78 | 78 → 78 |
| USER: baseline → final | 15 → 15 | 15 → 15 |
| Gate | **PASS** | **FAIL** |

Ordinary handles по 12 циклам:
`[266,268,268,268,268,268,268,268,268,268,268,270]`.
Diagnostic handles:
`[264,265,264,264,264,271,266,266,265,272,265,266]`.
Прежний exact failure diagnostic:
`ValueError: Short resource screen exceeded limits; retain raw evidence`.
Успех ordinary не скрывает этот отказ и не превращает native-portable job
в успешный.

## Типы: новый устойчивый Event

Diagnostic снова содержит 84 фазовых снимка, из них 59 с одинаковым
количеством до/type sum/после и 25 с неразрешённой временной границей.
Калибровка относится только к данному запуску Windows.

- В циклах 1–6 все `before-start` и `stopped` имеют 265 handles.
- С cycle 7 до конца все эти фазы имеют 266 handles. Разница —
  **Event (type 18): 53 → 54**. Такой же Event +1 виден в playing,
  paused и resumed циклов 7–12.
- Thread остаётся равным 10, File — 15.
- Timer (type 22) временно меняется 4 → 3: cycle 1 / playing и hud-open,
  cycle 6 / hud-cancelled, cycle 10 / hud-open и hud-cancelled.
- Неидентифицированный type 46 временно меняется 12 → 13 на HUD Cancel
  циклов 1, 2, 4, 7, 9, 11. Его имя не выводится из номера type index.

Это отличается от C17, где все `before-start`/`stopped` были одинаковы,
а разница типов ограничивалась временным Timer −1. В C18 дополнительный
Event наблюдается устойчиво во второй половине сценария, но raw snapshot
ещё не связывает его с конкретным runtime/UIA owner. Он не доказывает
утечку. Пиковые GetProcessHandleCount 271/272 тоже нельзя приписать только
этому одному Event. `evidence.json` сохраняет все 84 границы и type delta
от первого снимка для дальнейшего сопоставления.

## Независимое чтение исходных байтов

Оба reader запущены на Linux из отдельного чистого checkout **exact C18**.
Проверены исходный Portable, source closure, raw journal, resource samples,
процессы и retained UIA. Native и Linux результаты побайтно совпадают:

| Readback | Размер | SHA-256 | Результат |
| --- | ---: | --- | --- |
| Ordinary | 1 820 | `5d115a23361f0da699e3f282a46f9e0ba052c427f60a7bd38699b0933ef457ae` | `passed=true` |
| Diagnostic | 13 693 | `42784544b7da147e49e01d30679e103f072b2e4c251d7d1998aab0d0d312dbc0` | `measurement_verified=true`, resource screen `false` |

Ordinary reader прочёл 61 journal records, один segment и точную
последовательность Start → Stop. Новый observer v2 из последующего кода
не применялся задним числом: эти результаты сохранены в исходной схеме
v1. Наличие успешного Linux reader диагностических bytes не означает
успех ресурсного gate.

## Реальные Windows workspace tests

Job `161014627622` завершился SUCCESS. Из точного декодированного job log
получены отдельные итоги:

| Профиль | Passed | Failed | Ignored | Группы |
| --- | ---: | ---: | ---: | ---: |
| Windows debug | 4 132 | 0 | 172 | 54 |
| Windows release | 4 132 | 0 | 172 | 54 |

Все 33 Python suites завершились `OK`: **490 tests**. Ignored native cases
не считаются выполненными; отдельный C18 lifetime runner сохраняет свой
результат 153/155 с двумя отказами отсутствующего STA в D02 UIA fixtures.
Он разобран отдельно и не переименован на основании workspace PASS.

Итоговый main run имеет 35 jobs: 30 SUCCESS / 5 FAILURE. Ошибки —
native-lifetimes и его readback, native-local и D02 local-readback,
native-portable из-за diagnostic resource gate. Job portable-readback
`161020042408` прошёл; это совместимо с ordinary PASS и diagnostic FAIL.

## Сохранность и следующий шаг

В каталоге находятся exact gzip-копии native reports, raw observations,
UIA transcript, journal/resource bytes, обеих Linux проверок и полных
декодированных job logs. `evidence.json` содержит исходные и gzip
размеры/SHA-256; workspace summary также связан с точным полным log.
Исходные полные ZIP сохранены отдельно в рабочей evidence-копии.

Следующий source-bound Windows run должен сопоставить Event +1 с новыми
CI-only счётчиками UIA registration/retirement, pending Invoke/events и
flush boundaries. Это наблюдение не добавляет принудительный drain,
дополнительный warmup или ожидание ради PASS. Full T24/T34, физический
ввод/звук и production acceptance не заявлены.
