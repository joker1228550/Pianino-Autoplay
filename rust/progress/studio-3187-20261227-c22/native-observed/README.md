# C22 · фактическое Windows-исполнение

Исходник: опубликованный commit `e94f64946b3ea17d4744516c16e278d1edbf7620`,
tree `99de1e424f6faf3ed40ce1e706029c8c309c95c7`.
Состояние основного прогона зафиксировано до завершения всех его jobs.
Общий C22 **не объявлен успешным**.

## Наблюдённые результаты

| Проверка | Фактический результат | Граница результата |
| --- | --- | --- |
| C8: отдельный Windows-процесс на каждый случай | **203 PASS / 1 FAIL, 204 выполнены** | `completed=true`, `passed=false`; исходный отказ сохранён |
| K01: точный поиск/возврат и quiet recognition navigation | **12/12 PASS** | 9 shortcuts navigation + 3 recognition navigation; входят в C8 |
| Отдельный recognition lifecycle | **10/10 PASS** | Проверены имена единственных выбранных tests и маркеры принудительных переходов |
| Focused Settings | **PASS, diagnostic only** | 33 наблюдения, 82 UIA-команды, 2 Data-маршрута, 4 назначения, 3 native dialogs, 6 PNG |
| Focused TextPattern | **Сценарий завершён, diagnostic only** | 11 наблюдений, 52 команды, 54 stale-refusals, 4 PNG; `native_passed=false` |
| K01 independent main readback | **SUCCESS по GitHub job API** | Job `161073680097`; исходный native-local артефакт хранится отдельно |

В focused job также прошли 37 shortcuts core tests и один точный SAFEARRAY test;
их исходные libtest summaries находятся в сохранённом ZIP.

Основной run:
[52090916796](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52090916796).
Focused run:
[52090916813](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52090916813).
Данные исходного commit, артефактов, всех 38 jobs в момент снимка и focused job
находятся в `github-observed.json.gz`. Более поздние результаты основного run
не реконструируются из этого снимка.

## Исходный отказ остаётся отказом

Единственный C8 отказ — case 170:
`win::accessibility::source_archive_tests::material_tests::native_archive_sound_returns_only_to_retained_source_view`.
Процесс завершился с кодом **101**; libtest сообщил **0 passed / 1 failed**.
Проверка ожидала focused Sound node у прямого STA fixture, полученного из
`fixture_app()` с `app.focused=false`. Производственный `scene::build`
намеренно связывает UIA focus с фокусом приложения.

Исходные 761 байт журнала сохранены отдельно в `case-170-original.log.gz`
и вместе с остальными C8 журналами. SHA-256 исходного журнала:
`96fcbc48b64e1c5d1107afa98cf88c6702061f203afdfedd4939ad021d41e97d`.

Независимый review исправления
`e13e3c2f8ac9f32f157e84f8c1e2538299ae889d` подтвердил изменение только
Windows fixture: явный начальный фокус, дополнительные проверки
`true → false → true` и возврата к Next. Прежние проверки точного source view,
recovery bytes, отсутствия playback, stale Next, join и отзыва возврата при
замене source сохранены. **Windows-перезапуск этого исправления не входит
в наблюдённый C22** и не меняет его исходный результат.

## Привязка к исходнику и байтам

GitHub Git API связал опубликованный commit с указанным tree. Локальный
staging commit в `summary.json` имеет тот же полный tree; это эквивалентность
содержимого, а не подмена remote SHA. Проверены Git blob, размер и SHA-256
всех **1 281 C8 source records** (17 126 472 байта), **18 recognition records**,
**70 Settings records** и **48 TextPattern records**, включая точный состав
каждого списка.

Все 204 C8 raw logs проверены по размеру и SHA-256; для 203 успешных случаев
повторно прочитаны настоящее имя test и terminal counts. Оставшийся журнал
сохранён с настоящим отказом. Для 10 recognition cases повторно выполнен
неизменённый `check_case` из точного C22, включая forced-transition markers.
Четыре PE-файла проверены потоково внутри исходного ZIP по размеру, заголовку
и SHA-256. **EXE/DLL/PDB в этом каталоге отсутствуют.**

Focused ZIP сохранён целиком в исходных байтах: проверены его GitHub digest,
source closure, файлы, снимки, transcripts и хеши ответов; для Settings
повторно выполнен неизменённый validator последовательности UIA-действий.
Полные результаты readers сохранены в original CI stdout. Focused EXE
не входил в этот артефакт, поэтому локальный полный EXE-bound replay
не заявляется. `diagnostic_only=true`, `main_window_bound=false`,
`native_acceptance=false` сохраняются; TextPattern `native_passed=false`
не заменён общим диагностическим `passed=true` из receipt.

## Состав компактного пакета

- `summary.json` — результаты, точные source/artifact pins, проверенные PE-хеши
  и границы наблюдения.
- `c8-original.tar.gz` — исходный C8 receipt и все 204 raw logs.
- `case-170-original.log.gz` — отдельный оригинальный отказ.
- `recognition-original.tar.gz` — исходные receipts, stdout/stderr и build logs
  отдельного recognition lifecycle.
- `focused-original.zip` — исходный focused артефакт без PE: receipts,
  transcripts, PNG, защищаемые fixture bytes и process logs.
- `github-observed.json.gz` — API-снимок исходника, артефактов и jobs.
- `retained-files.json` — размеры и SHA-256 остальных файлов этого каталога.

Полное ТЗ, физический ввод/звук/игра, ручная проверка Narrator, долгий T24,
ресурсный T34 и приёмка владельцем этим пакетом не закрываются. Локальные
Linux/MSVC проверки и другие Windows-маршруты C22 имеют отдельные доказательства.
