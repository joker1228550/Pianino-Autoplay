# Pianino Studio 3.18.7 · готовность списка после сохранения разбора

Дата: 20 декабря 2026. Область: Windows-проверка сохранённого PNREVIEW1 и граница завершения асинхронного Save.

**Основной native run `50618692786`, attempt 1, на `2de13d0` завершился FAIL:**
на шаге 41 UI Automation отклонил нажатие «Сохранённые разборы» как
`ElementNotEnabled`. Файл выбранного разбора уже был записан. Перед этим
нажатием controller не прочитал актуальную готовность кнопки.
Исправлены только controller и независимый reader. **Новый native результат
после исправления пока отсутствует; Portable D и A/B pin из этого run не созданы.**

Исторический успешный результат `69d6383` не изменён:
[REVIEW-NEXT-RESULT](Studio-3187-20261220-REVIEW-NEXT-RESULT.md) сохраняет
свои 30 наблюдений, 66 фактических команд, девять PNG и отдельную проверку
геометрии. Эти числа не приписываются следующему прогону.

## Фактический отказ и источник

| Поле | Значение |
| --- | --- |
| Коммит приложения и сценария | `2de13d0edc3c20beffd75c981e30698bd74fbaa2` |
| Actions | [run 50618692786](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50618692786), attempt 1, completed/failure |
| Windows job | `156191164903`, `verify`, failure |
| Отказавший шаг | 41, `Check saved attempt details after restart and preserve existing scores` |
| Артефакт | `windows-piano-proof-50618692786-1`, ID `17362829978` |
| Размер ZIP | 43 486 272 байта |
| SHA-256 ZIP | `6e58a5e4fba98cc50a013a672f8a3705ccc667c28754640b52ddaf2a744cc311` |
| Число членов ZIP | 2075 |
| Fixed Portable в этом артефакте | Отсутствует |

Финальный статус прочитан через attempt-specific GitHub API; он не получен
из ранее закэшированного ответа `in_progress`. Один скачанный ZIP проверен
по размеру и SHA-256 API и выборочно прочитан в памяти. Наружный ZIP,
приложение и полная копия исходников в этот компактный каталог не входят.
Сохранены [API run](studio-3187-20261220-review-readiness/api-run.json),
[API jobs](studio-3187-20261220-review-readiness/api-jobs.json),
[API artifact](studio-3187-20261220-review-readiness/api-artifacts.json) и
[результат проверки ZIP](studio-3187-20261220-review-readiness/artifact-verification.json).

Все **680** исходных привязок из фактического `check.json` совпали с байтами
`git cat-file` именно `2de13d0`. Изменённые файлы текущего рабочего дерева
не подменяли источник диагностики. Это зафиксировано в
[source-binding-result.json](studio-3187-20261220-review-readiness/source-binding-result.json).

В журнале сохранён точный стек отказа:

```text
attempt_review_window.py:233
  self.invoke("record_saved", "review.saved")
System.Windows.Automation.ElementNotEnabledException
hresult: -2147220992
```

Полный доступный API job log удержан во внешнем evidence. Его размер и
SHA-256, а также номера и байты извлечённых строк указаны в
[job-log-binding.json](studio-3187-20261220-review-readiness/job-log-binding.json).
В репозитории находятся
[job-failure-excerpt.log](studio-3187-20261220-review-readiness/job-failure-excerpt.log)
и неизменённый
[attempt-review.stderr.log](studio-3187-20261220-review-readiness/native/attempt-review.stderr.log).
Этот API log был получен после отказа шага 41 и не включает финальный хвост
загрузки артефакта; финальный статус подтверждает отдельный API ответ.

## Что действительно произошло в приложении

| Наблюдение | Факт из удержанной квитанции и transcript |
| --- | --- |
| Процесс | Один `record`, PID 3608, HWND 6161062 |
| Последнее состояние партии | Finished, шесть попаданий, два пропуска, 600 очков, восемь оценённых событий |
| UIA команда № 6 | Успешный `live_review_snapshot_0` до сохранения |
| UIA команда № 7 | Единственный `save_details → review.save`, ответ OK, 5,4823 мс |
| UIA команда № 8 | Единственный `record_saved → review.saved`, `ElementNotEnabled`, 14,4866 мс |
| Чтение UIA между № 7 и № 8 | Отсутствует |
| Удержанные наблюдения / PNG | Три наблюдения, один PNG |
| Подтверждённые штатные завершения | Ноль; сценарий оборван до трёх запланированных процессов |
| Имя PNREVIEW1 | `000000000000000018f2f39d82c36238.pnreview` |
| Размер и SHA-256 PNREVIEW1 | 948 байт; `2f54339d527fe306f474ee74d1bc08f04372a82284289cfb596ea5799735a1fd` |

Исходные [check.json](studio-3187-20261220-review-readiness/native/check.json)
и [UIA transcript](studio-3187-20261220-review-readiness/native/accessibility-client-transcript.jsonl)
сохранены без исправления результата: `passed=false`, `clean_exits=0`.
Также удержаны исходный MIDI, записанный разбор, сводка, рекорд и backup.
Завершение сценария, повторное открытие, упражнение и удаление этим
неполным артефактом не подтверждаются.

Последний PNG [review-live.png](studio-3187-20261220-review-readiness/native/review-live.png)
просмотрен непосредственно. На нём читаются результат 6/8, два пропуска и
кнопки сохранения и списка. Блокирующего перекрытия этих действий не видно.
**Это кадр до Save, а не снимок интерфейса в момент отказа № 8.**
Он не доказывает готовность кнопки после завершения фоновой записи.

## Причина и предел восстановленной последовательности

В exact source `Invoke` ставит собственную команду в очередь WAKE и
возвращает OK до исполнения действия. `Panel::busy()` до исполнения
равен нулю, после создания worker — единице. Worker записывает файл,
затем будит основной поток; снятие busy, сообщение об успехе и новая
ревизия панели появляются при обработке результата в `Panel::poll()`.
UIA provider отклоняет Invoke отключённого узла до постановки следующего
действия в очередь. Соответствующие точные фрагменты, номера строк и SHA-256
исходных файлов находятся в
[diagnostic-excerpts.json](studio-3187-20261220-review-readiness/source/diagnostic-excerpts.json).

Старый controller после `save_details` проверял:

```python
review(1) == 0 and len(list(AttemptReviews.glob("*.pnreview"))) == 1
```

Это два отдельных чтения разных источников. Возможна последовательность:
сначала считывается ещё нулевой busy до выполнения queued Save, затем
worker успевает создать файл, но основной поток ещё не завершил Save и не
опубликовал снова доступную кнопку. Существующее ожидание также само по
себе не является свидетельством опубликованного UIA состояния.

**Точный порядок внутренних переходов исходный transcript не записывает.**
В частности, `failure_state.review[1] == 0` прочитан уже после исключения
и не описывает момент проверки provider. Поэтому вывод ограничен:
обнаружен воспроизводимый по коду пробел критерия готовности controller,
а фактический отказ подтверждает недоступность кнопки при Invoke.
Утверждение о конкретном новом дефекте production UI из этого не следует.

Между успешным `69d6383` и отказавшим `2de13d0` review/controller/provider
исходники побайтно одинаковы. В `rust/crates` изменён только текст
prepared-подсказки Updates; удержан
[точный diff](studio-3187-20261220-review-readiness/source/app-69-to-2de.diff).
Это согласуется с непойманной ранее гонкой controller и не превращает
исторический успех в обещание отсутствия таких гонок.

## Узкая правка проверки

После сохранения файла controller теперь получает обязательное наблюдение
`record_saved_ready` тем же настоящим межпроцессным UIA client. Оно должно
показать кнопку `review.saved` с ролью Button, `enabled=true`,
`offscreen=false` и InvokePattern. Её runtime identity должна отличаться
от прочитанной до Save, а `screen.status` должен содержать точное сообщение
об успешном сохранении: «Разбор сохранён. Он доступен после повторного открытия».

Используется прежний bounded цикл `observe`: до 20 свежих read-only
snapshot, с сохранением каждого ответа. Только уже допустимый
`ElementNotAvailable` при смене поколения позволяет повторить чтение;
прочие ошибки чтения остаются отказом. Сами Save и Saved Invoke исполняются
по одному разу. Временные лимиты, оценка нот, состояние упражнения,
геометрия и требования сохранности данных не изменены.

Независимый reader требует это наблюдение между единственными Save и Saved
действиями, непосредственно перед Saved Invoke. Между Save и последним
readiness snapshot допускаются только относящиеся к нему чтения.
Reader проверяет реальный transcript, владельца процесса, порядок команд,
новое поколение, точный статус и готовность кнопки. Старый snapshot с
доступной кнопкой до Save не может заменить новое наблюдение.

Изменены только
`rust/baseline/tools/attempt_review_window.py` и
`rust/baseline/tools/attempt_review_receipt.py`.
Точный patch и привязки новых файлов:
[readiness.patch](studio-3187-20261220-review-readiness/readiness.patch),
[source-fix.json](studio-3187-20261220-review-readiness/source-fix.json).
Production Rust, управление закрытием, owner protocol, подписи и
подготовка обновлений этой правкой не затронуты.

## Проверки и открытый gate

| Проверка | Результат |
| --- | --- |
| Python AST обоих изменённых файлов | PASS |
| `git diff --check` этих двух файлов | PASS |
| Reader self-test | **65** отрицательных случаев отклонены |
| Новые readiness self-tests | **10**: отсутствующая, отключённая, невидимая кнопка; неверная роль; нет InvokePattern; запись ещё идёт; старое поколение; чтение до Save или после Open; постороннее действие после чтения |
| Определённые actual negative controls | **28**, включая шесть новых искажений readiness |
| Исполнение новых actual controls на новом успешном артефакте | **PENDING** |
| Новый Windows native run | **PENDING** |

Полный локальный результат:
[local-self-test.json](studio-3187-20261220-review-readiness/local-self-test.json).
Новые actual controls отвергают удаление readiness-наблюдения, disabled или
offscreen кнопку, старую identity, промежуточное сообщение сохранения и
отсутствие InvokePattern; изменённые transcript и file hashes пересчитываются.
Они ещё не выдаются за исполненные на Windows.

Следующий сценарий требует **31** наблюдение и прежние **девять** PNG.
Число фактических UIA команд будет взято из нового transcript, включая
реально понадобившиеся read-only retries. Закрыть этот gate и использовать
следующий пакет как Portable D можно только после нового actual SUCCESS
и независимого readback. Failed `2de13d0` для такого pin не используется.

Компактное evidence содержит фактические исходные bytes и отчёт о правке;
перечень, размеры и SHA-256 перечислены в
[manifest.json](studio-3187-20261220-review-readiness/manifest.json).
