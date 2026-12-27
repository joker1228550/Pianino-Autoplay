# C24: окончательные факты C22 T34

[C22 strict run 52090916774](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52090916774)
завершён с **failure** на точном commit
`e94f64946b3ea17d4744516c16e278d1edbf7620`, attempt 1.
Ни исправление reader, ни успешное диагностическое чтение не преобразовали
ресурсный результат в PASS. Ранее сохранённые C21/C22 свидетельства не изменены.

## Завершённые проверки

| Job | Фактический итог | Что установлено |
| --- | --- | --- |
| controls | SUCCESS | Контроли формата, исходного reader и отдельного observer |
| native (short) | FAILURE | Все 50 циклов завершены; strict resource predicate не выполнен |
| native (steady) | FAILURE | Все 1000 циклов завершены; strict resource predicate не выполнен |
| readback (short) | FAILURE | Диагностическое чтение SUCCESS; прежний strict predicate FAILURE |
| readback (steady) | FAILURE | Диагностическое чтение SUCCESS; прежний strict predicate FAILURE |
| owned-window-trace | FAILURE | Ресурсный FAIL сохранён; чтение отдельного sidecar SUCCESS |
| owned-window-readback | SUCCESS | Только bounded HWND metadata; `full_t34=false` |

В `authority.json` сохранены окончательные job/step статусы, source commit,
artifact IDs, размеры и SHA-256 из GitHub API. Три `*-readback.json` — результаты,
напечатанные завершёнными независимыми readers в jobs 161073794430,
161073794437 и 161074199712. Это компактные evidence reports, не новые прогоны.

## Strict resource результат

| Нагрузка | Циклы / фактическое время | Private growth | Median handles | Median USER | Median GDI |
| --- | --- | --- | --- | --- | --- |
| Original short | 50 / 17.016 s | +0.79604% | 264 → 276 | 14 → 15 | 51 → 51 |
| Original steady | 1000 / 284.657 s | +17.21793% | 262 → 253 | 14 → 13 | 51 → 51 |

В steady выход последнего UIA клиента уменьшил private bytes с **62,128,128**
до **60,166,144**, то есть на **1,961,984 bytes**. Это отдельное наблюдение после
нагрузки; оно не меняет прежнюю baseline или предел роста. Конечные counters
custom providers: created 59, dropped 38, disconnected 38, registry 21,
retired 0, disconnect failures 0. Эти числа сами по себе не называют владельца
оставшейся памяти.

## Что показал owned-window observer

Получены **54/54** снимка, `refused=[]`, исходный resource predicate всё ещё
`false`. В массиве `window_deltas` ровно одна запись: после первого Close
удалены 30 HWND, новых HWND не добавлено, у IME изменился owner. В следующих
наблюдаемых переходах, включая смену UIA клиента и его финальный выход,
изменения retained HWND не зарегистрированы.

Observer прямо сообщает `atomic_with_resources=false` и не является перечнем
всех USER objects. Нельзя объявлять причинный USER leak или конкретный
allocating owner из отсутствия HWND delta. Ни heap allocation events, ни
allocation stacks в этих ресурсных снимках не записаны; получить их задним
числом из private-byte counters невозможно.

**Доказанной причины остаточного private growth нет.** Product fix утечки
не заявлен. Full T34 остаётся не принят. Отдельный C24 PID-only heap collector
должен сначала пройти native calibration и может дать лишь новое диагностическое
свидетельство; его instrumentation не заменяет исходный strict run.

`pins.json` фиксирует bytes/SHA-256 этого компактного набора и точные reader
исходники C22. Для этой записи не скачивались большие artifact ZIP, Studio
binary или ETL. Оригинальные артефакты остаются привязаны к указанному CI run.
