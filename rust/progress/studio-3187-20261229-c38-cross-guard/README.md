# C38 · отказ раннего guard отменяет общий отложенный Close

## Исправление

У history и review publisher есть отдельные намерения отложенного закрытия.
Первый завершившийся publisher повторяет полный `WM_CLOSE`, пока второй ещё
сохраняет своё намерение. Если этот повтор отвергает другой ранний guard,
второй успешный publisher раньше мог снова закрыть окно после исчезновения
причины отказа — без нового Close пользователя.

Общая ветка ранних guards в `win.rs` теперь вызывает
`training::persistence::cancel_close_request()` перед возвратом отказа.
Меняются только два намерения history/review; собственные continuation
Data, Help, P09 и других владельцев остаются у них. Порядок guards,
остановка транспорта, запись сводки и сами издатели не меняются.

Работа выполнена в отдельном worktree `close-guard`, ветка
`session/c38-close-guard`, от объединённого коммита
`77f49957c2d230a3014b7fb0d7808ca0991c0617`. Ранее переданные native-коммиты
остались в прежнем worktree без изменений.

## Узкий native regression

Селектор:

```text
win::persistence_close_guard_tests::native_modal_refusal_revokes_remaining_publisher_close
```

Запуск отдельным процессом:

```text
<pianino-neon-test.exe> win::persistence_close_guard_tests::native_modal_refusal_revokes_remaining_publisher_close --ignored --exact --nocapture --test-threads=1
```

Тест использует реальный `Journal::append` и `Store::save`, удерживая только
момент выполнения на существующих publisher. После первоначального Close
он открывает настоящее окно настройки повтора прослушивания. Завершение
первого publisher доставляет `WM_CLOSE` через Win32 subclass в полный
продуктовый `window_proc`; действующий modal guard оставляет HWND живым.
После закрытия панели и успеха второго publisher тест проверяет, что
второго автоматического Close нет и главное окно остаётся живым. Новый
явный Close по-прежнему закрывает его. На диске после обоих этапов ровно
одна исходная сводка и один сохранённый разбор.

Один тест проверяет оба порядка: сначала history и сначала review.
Используются синтетические данные и существующий локальный fixture App;
аудиовыход, WebView2, сетевые источники и пользовательские профили не нужны.

Тест не использует `Training::prepare_close` или другие новые C38 product
функции. Поэтому совместим с опубликованным C37
`35b5178b4e908fcd1d802886c4d2cef68c667c93` и включается в общий 17-case
before/after proof без второй baseline-сборки.

Дополнительный graft поверх уже существующего общего C37 adapter:

- Скопировать `win/persistence_close_guard_tests.rs` и
  `training/reviews/close_test_support.rs` без изменений.
- В `win.rs` добавить `#[cfg(test)] mod persistence_close_guard_tests;`.
- В `training/reviews.rs` добавить `#[cfg(all(test, windows))]`,
  `#[path = "reviews/close_test_support.rs"]` и
  `pub(crate) mod close_test_support;`.
- Использовать уже перенесённый `win/modal_lifetime_test_support.rs`;
  нового product adapter нет.

Boundary: `PN_PERSISTENCE_MODAL_REFUSAL_BOUNDARY`.
Ожидаемый before panic: `PN_PERSISTENCE_MODAL_REFUSAL_REPLAYED_CLOSE`
из `persistence_close_guard_tests.rs`. Before должен действительно доставить
второй автоматический `WM_CLOSE`, а не просто обнаружить сохранённый bool.
Успешный after: `PN_PERSISTENCE_MODAL_REFUSAL_AFTER`.

## Локальная проверка и границы доказательства

До product-исправления новый test-only код прошёл strict Clippy для
`x86_64-pc-windows-msvc`, `--all-targets`, `-D warnings`.
Итоговые `fmt --check` и тот же Clippy также завершились с кодом 0.
В `evidence/` сохранены полные логи и SHA-256 четырёх файлов до и после
запуска; исходники не менялись во время проверок.

После независимого review callback удержания history сделан одноразовым:
только первое уведомление Preview использует тестовые каналы, последующие
уведомления ничего не делают. Это исключает обращение к receiver, уже
освобождённому после `HeldHistory::new`. Product-исправление не менялось.
Повторные проверки `one-shot-fmt` и `one-shot-msvc-clippy` прошли с кодом 0;
их логи и новые hashes сохранены рядом с исходными проверками.

Это Linux cross-target проверка типов и lint. Она не подтверждает выполнение
native-теста. Фактический Windows before/after выполняется общим root-runner;
его результат нельзя заменять ожидаемым marker или диагностическим успехом.
Пороговые условия T34 и другие ресурсные критерии не изменены.
