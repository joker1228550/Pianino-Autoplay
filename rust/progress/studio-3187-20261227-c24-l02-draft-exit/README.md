# C24: точная проверка выхода из L02 mode draft

Исходный C23 native-lifetimes на `daad5b5519fcecd2eadcc30958911ca19b3bba42`
остаётся **FAIL: 210 PASS / 1 FAIL / 211 случаев**. В `case-20.log.gz` сохранён
реальный сбой `library_mode_tests.rs:209`: тест требовал отсутствия P09 panel
сразу после Back. Соседние сценарии явного Save и отмены worker прошли.

Это несовпадение нового теста с существующим G02/P09 контрактом. В первом
варианте таблицы сохранён Chords, пользователь выбирает Automatic, поэтому
`profile.mode` становится несохранённым черновиком. `request_draft_exit()`
в `win/game/acapella/draft_exit.rs` при Back сохраняет panel, выставляет
`exit_pending` и выбирает `EXIT_KEEP`. Enter продолжает работу с черновиком.
Только отдельный `EXIT_DISCARD` отбрасывает изменения и разрешает выход.

Изменён только `win/game/library_mode_tests.rs`. Тест дополнительно проверяет:

- dirty profile возникает ровно при отличии выбранного режима от сохранённого;
- Back открывает разрешение черновика с безопасным фокусом Keep;
- Enter сохраняет тот же draft, source/profile bytes и прежний Studio mode;
- повторный Back и явный Discard закрывают подготовку без записи профиля;
- уже сохранённый Continuous при выборе Manual закрывается обычным Back;
- ни один из этих шагов не запускает player, target inventory или performance.

Runtime, save guards, нагрузка и исходный результат C23 не изменены. Структура
свидетельства в `source-evidence.json` связывает три retained log с исходным
C23 readback и SHA-256 точных runtime/test исходников этого commit. Локальная
MSVC cross-compilation фиксируется отдельно; она не является повторным
Windows исполнением исправленного сценария.

Gzip содержит точные исходные bytes, включая пробелы и пустые строки native
runner. Эти logs не отредактированы ради whitespace check.
