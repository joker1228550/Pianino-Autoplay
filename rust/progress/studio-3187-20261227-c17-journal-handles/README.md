# C17 — завершённый journal smoke с отказом resource gate

**Это сохранённый FAIL, не подтверждение утечки и не принятие T24/T34.**
Оба минутных сценария дошли до конца и завершили процесс штатно. Прежний
отказ возврата из поиска больше не препятствует измерению. Теперь ordinary
и отдельный diagnostic session отвергнуты именно неизменённым сравнением
медиан количества handles.

## Точная привязка

- Source: `57dda82f88dccc1190346533fec8fadd6c4e4a83`.
- [Run 52072259480](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52072259480),
  native-portable job `161010592317`.
- Artifact `17961441880`, 102 780 973 bytes,
  SHA-256 `104a1841421f7f5b772a56ca385dcb23cd2ced62d699f44b4a41f6220ff2bc85`.
- Внутренний `Pianino_Studio_3.18.7_R2_Portable.zip`:
  SHA-256 `7ee9d345ef44c80186abe8e2fc5ff9dd2bb7dde92e5880890d066868da3acf8c`.

`evidence.json` сохраняет размер и SHA-256 каждого исходного и gzip-файла.
JSON, JSONL, journal/resource bytes сохранены без преобразования. Файл
`native-portable-decoded.log.gz` содержит точный UTF-8 текст ответа GitHub
job-logs API, включая переводы строк; это декодированный ответ, а не исходный
HTTP ZIP. Полные ZIP сохранены отдельно в рабочей evidence-копии.

## Фактический результат

| Измерение | Ordinary smoke | Diagnostic session |
| --- | ---: | ---: |
| Циклы / время | 12 / 60 000 ms | 12 / 60 016 ms |
| Clean exits | 1 | 1 |
| Private bytes: baseline → final | 52 641 792 → 52 596 736 | 52 666 368 → 52 625 408 |
| Handles: baseline → final | **265 → 266** | **269 → 273** |
| GDI: baseline → final | 78 → 78 | 78 → 78 |
| USER: baseline → final | 15 → 15 | 15 → 15 |
| Gate | **FAIL** | **FAIL** |

Точный отказ обоих сценариев:
`ValueError: Short resource screen exceeded limits; retain raw evidence`.
Warmup остаётся равным трём циклам. Ни нагрузка, ни задержки, ни пороги
не изменялись. Ordinary handles по 12 циклам:
`[266,265,265,265,265,266,266,266,266,266,266,266]`.
Diagnostic handles:
`[268,267,266,266,273,269,266,273,273,273,266,273]`.

## Что действительно показали типы объектов

В diagnostic сохранены 84 фазовых снимка. В 59 из них количество
`GetProcessHandleCount` до и после снимка совпало с суммой типов; остальные
25 остаются явно неразрешёнными. Все 12 `before-start` и все 12 `stopped`
содержат **267** handles и один и тот же набор типов.

Из 84 снимков типов 76 имеют сумму 267, восемь — 266. Единственное различие
между этими histogram — **Timer (type index 22): 4 → 3**. Оно появляется
в cycle 1 / playing, cycle 1 / hud-cancelled и в hud-cancelled циклов
5, 6, 8, 9, 10, 12. Event остаётся равным 55, Thread — 10, File — 15.
Type indices установлены калибровкой этого запуска и не считаются
универсальными Windows constants.

Пиковые 273 handles из итоговых resource samples не попали в одновременный
снимок типов. На границах HUD Cancel показания количества до и после часто
различаются. Это позволяет выбрать следующую точку наблюдения, но не
доказывает ни причинность UIA, ни потерянный Timer, ни утечку. Более низкий
Timer count также нельзя превращать в объяснение более высокой медианы.

## Независимое чтение

`portable_journal_handles_receipt.py` запущен на Linux из отдельного exact
checkout `57dda82`, с исходным Portable и сохранённым diagnostic evidence.
Результат `journal-handles-readback-linux.json.gz` после распаковки
**побайтно совпадает** с native readback: 13 428 bytes,
SHA-256 `39b3f3478f601fe5e99bcc1b8730f7621ff8d342bb6d668d69d68996bc218612`.

Reader подтвердил `measurement_verified=true`, сохранив
`instrumented_resource_screen_passed=false` и исходный отказ. Он независимо
прочёл 60 journal records, один segment и 14 resource samples. Он не
заменяет обычный ресурсный gate. Новый диагностический reader v2 не
применялся задним числом к этому артефакту v1.

## Следующий проверяемый диагностический шаг

Новый CI-only observer v2 снимает существующие lifetime counters UIA и два
новых скалярных размера очередей: pending Invoke (`1009`) и pending events
(`1010`). Перед и после прежнего resource/type bracket сохраняются created,
dropped, disconnected, registered, retired, flush/deferred/listener counters
и размеры очередей. Чтения последовательные; они не объявлены атомарным
снимком и могут влиять на время диагностического запуска. Поэтому этот
запуск остаётся отдельным от ordinary smoke.

Reader требует полную схему, неотрицательные размеры, монотонные lifetime
counters и сохраняет обе границы. Он отмечает pending work и нестабильные
границы, но ни один такой признак не используется как ресурсный PASS.
Никаких дополнительных ожиданий, принудительного flush, изменения
workload, принятия hardware/physical audio или полного ТЗ не добавлено.

Новый isolated native case открывает настоящий HUD scene, ставит его
текущий Cancel в очередь Invoke и проверяет, что повторные чтения новых
метрик не закрывают HUD и не освобождают события. Он также проверяет
отсутствие метрик после shutdown и вне `--ci`. Реальное выполнение этого
case и owner trace требует следующего Windows run; локальная MSVC
компиляция не объявляется его native PASS.

Локальная проверка диагностического патча: 13 Python reader controls и
5 native-inventory controls — PASS; MSVC `cargo check --tests` и
`cargo clippy --tests --no-deps -- -D warnings` — PASS. Rustfmt и проверка
diff не выявили ошибок. Это проверка будущего observer, а не изменение
результата сохранённого C17 resource gate.
